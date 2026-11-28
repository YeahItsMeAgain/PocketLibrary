//! Live-domain discovery from SLUM's public snapshot.
//!
//! SLUM (Open SLUM, `https://open-slum.org`) is a FlatMonitor deployment that
//! checks each shadow-library domain once a minute and publishes a JSON
//! snapshot at `/status.json`. The snapshot is the only machine-readable feed
//! it exposes: the HTML pages are server-rendered views of the same data and
//! add nothing for us.
//!
//! Discovery is deliberately *additive*. The compiled [`BOOTSTRAP_MIRRORS`]
//! list is the fallback that must work when SLUM is unreachable, blocked, or
//! changes shape. A snapshot can add Libgen domains that the build has never
//! heard of; it can never remove a compiled mirror and it can never promote a
//! `PROTECTED` (challenge) or `DOWN` domain into the candidate list.
//!
//! One honest limit: SLUM checks homepages from one vantage point. A domain
//! admitted here is a *candidate*, not a promise. The download path still
//! probes the per-file CDN shard before it commits to a transfer.
//!
//! [`BOOTSTRAP_MIRRORS`]: super::mirror::BOOTSTRAP_MIRRORS

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::diagnostics::{Level, log_event};

/// The public JSON snapshot. See `docs` in the source comment above.
pub const SLUM_STATUS_URL: &str = "https://open-slum.org/status.json";

/// How long a fetched snapshot is trusted. SLUM's own data is ~1–4 minutes
/// stale and the upstream rebuilds every ~3 minutes, so anything below an hour
/// is just extra traffic. Six hours keeps a domain change visible the same day
/// without turning discovery into a poller.
pub const DISCOVERY_TTL: Duration = Duration::from_secs(6 * 60 * 60);

/// At most this many extra Libgen hosts are admitted from one snapshot.
pub const MAX_ADOPTED_LIBGEN: usize = 8;

/// At most this many domains are kept from one snapshot, across all groups.
/// The current feed has ~32; the cap only protects the parser from a runaway
/// or hostile document.
pub const MAX_SNAPSHOT_DOMAINS: usize = 128;

const CACHE_SCHEMA: u32 = 1;

/// A domain's aggregate state, normalised from SLUM's display values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceState {
    Up,
    Degraded,
    Protected,
    Down,
    #[default]
    Unknown,
}

impl SourceState {
    fn parse(value: Option<&str>) -> Self {
        match value
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase()
            .as_str()
        {
            "UP" => Self::Up,
            "DEGRADED" => Self::Degraded,
            "PROTECTED" => Self::Protected,
            "DOWN" | "TIMEOUT" => Self::Down,
            _ => Self::Unknown,
        }
    }

    /// Only these states may enter the candidate list. `Protected` means a
    /// JavaScript/captcha challenge — automation cannot pass it honestly.
    pub fn is_adoptable(self) -> bool {
        matches!(self, Self::Up | Self::Degraded)
    }

    /// Lower is preferred when sorting. Unknown domains are not ranked.
    fn tier(self, body_verified: bool, protected: bool) -> Option<u8> {
        match self {
            Self::Up if body_verified && !protected => Some(0),
            Self::Up | Self::Protected => Some(1),
            Self::Degraded => Some(2),
            Self::Down => Some(3),
            Self::Unknown => None,
        }
    }
}

/// One domain as published by SLUM, after validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredDomain {
    pub host: String,
    pub base: String,
    /// SLUM's site id: `libgen`, `annas`, `zlibrary`, `scihub`, `randombook`,
    /// `other`.
    pub group: String,
    pub state: SourceState,
    pub protection: Option<String>,
    pub last_checked: Option<String>,
    pub latency_ms: Option<u64>,
    pub body_verified: bool,
    /// `core` or `supplementary`; kept for sorting and diagnostics.
    pub role: Option<String>,
}

impl DiscoveredDomain {
    fn is_libgen(&self) -> bool {
        self.group == "libgen"
    }
}

/// A parsed, validated snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlumSnapshot {
    pub generated_at: Option<String>,
    pub domains: Vec<DiscoveredDomain>,
}

impl SlumSnapshot {
    /// Host -> tier for ordering *known* mirrors. This intentionally accepts
    /// hosts that are not adopted (including a local test host): a hint can
    /// only reorder candidates that already exist.
    pub fn ranks(&self) -> HashMap<String, u8> {
        let mut ranks = HashMap::new();
        for domain in &self.domains {
            let Some(tier) = domain
                .state
                .tier(domain.body_verified, domain.protection.is_some())
            else {
                continue;
            };
            ranks
                .entry(domain.host.clone())
                .and_modify(|current: &mut u8| *current = (*current).min(tier))
                .or_insert(tier);
        }
        ranks
    }

    /// Libgen base URLs that may be added to the candidate list, best first.
    pub fn adopted_libgen(&self) -> Vec<String> {
        let mut candidates: Vec<(u8, u8, usize, &DiscoveredDomain)> = self
            .domains
            .iter()
            .enumerate()
            .filter(|(_, domain)| domain.is_libgen())
            .filter(|(_, domain)| domain.state.is_adoptable())
            .filter(|(_, domain)| domain.body_verified && domain.protection.is_none())
            .filter(|(_, domain)| domain.base.starts_with("https://"))
            .filter(|(_, domain)| valid_host(&domain.host))
            .map(|(index, domain)| {
                let core = u8::from(domain.role.as_deref() != Some("core"));
                let status = if domain.state == SourceState::Up {
                    0
                } else {
                    1
                };
                (status, core, index, domain)
            })
            .collect();
        candidates.sort_by_key(|(status, core, index, _)| (*status, *core, *index));
        candidates
            .into_iter()
            .take(MAX_ADOPTED_LIBGEN)
            .map(|(_, _, _, domain)| domain.base.clone())
            .collect()
    }

    fn is_empty(&self) -> bool {
        self.domains.is_empty()
    }
}

/// The read-only view the command API exposes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    /// SLUM's own `generated_at`, if the snapshot carried one.
    pub generated_at: Option<String>,
    /// When this device last accepted a snapshot, as Unix seconds.
    pub refreshed_at: Option<u64>,
    /// True when there is no snapshot or it is older than [`DISCOVERY_TTL`].
    pub stale: bool,
    /// The last fetch/parse failure. A failure never discards a cached
    /// snapshot; this is shown beside the stale list.
    pub last_error: Option<String>,
    /// Libgen base URLs adopted from the snapshot; some may already be in the
    /// compiled list.
    pub active: Vec<String>,
    /// Every parsed group/domain, including ones that were not adopted.
    pub groups: Vec<SourceGroup>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceGroup {
    pub id: String,
    pub domains: Vec<SourceDomainView>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDomainView {
    pub host: String,
    pub base: String,
    pub state: SourceState,
    pub protection: Option<String>,
    pub last_checked: Option<String>,
    pub latency_ms: Option<u64>,
    /// True when this domain is a Libgen candidate for search.
    pub adopted: bool,
}

impl From<&DiscoveredDomain> for SourceDomainView {
    fn from(domain: &DiscoveredDomain) -> Self {
        Self {
            host: domain.host.clone(),
            base: domain.base.clone(),
            state: domain.state,
            protection: domain.protection.clone(),
            last_checked: domain.last_checked.clone(),
            latency_ms: domain.latency_ms,
            adopted: false,
        }
    }
}

/// The diagnostics cross-check for one snapshot, logged once per refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdoptionSummary {
    pub total: usize,
    pub adopted: usize,
    pub protected: usize,
    pub down: usize,
    pub added: usize,
    pub updated: usize,
}

/// The parsed state and its on-disk cache. Cheap to clone via a mutex.
#[derive(Debug, Default)]
pub struct SourceDiscovery {
    snapshot: Option<SlumSnapshot>,
    fetched_at: Option<u64>,
    etag: Option<String>,
    last_error: Option<String>,
    cache_path: Option<PathBuf>,
}

impl SourceDiscovery {
    pub fn with_cache_path(path: impl Into<PathBuf>) -> Self {
        let mut discovery = Self {
            cache_path: Some(path.into()),
            ..Self::default()
        };
        discovery.load_cache();
        discovery
    }

    /// Load the last good snapshot. A corrupt or older-schema file is ignored;
    /// discovery then behaves exactly as on a cold start.
    fn load_cache(&mut self) {
        let Some(path) = self.cache_path.as_deref() else {
            return;
        };
        let Ok(bytes) = fs::read(path) else {
            return;
        };
        let Ok(cache) = serde_json::from_slice::<PersistedSnapshot>(&bytes) else {
            log_event(
                Level::Warn,
                "sources",
                "ignored an unreadable source-discovery cache; using the compiled list",
            );
            return;
        };
        if cache.schema != CACHE_SCHEMA || cache.snapshot.is_empty() {
            return;
        }
        self.snapshot = Some(cache.snapshot);
        self.fetched_at = Some(cache.fetched_at);
        self.etag = cache.etag;
        log_event(
            Level::Info,
            "sources",
            &format!(
                "loaded cached SLUM snapshot from {} ({} domains)",
                humantime_utc(cache.fetched_at),
                self.snapshot
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.domains.len())
            ),
        );
    }

    fn persist(&self) {
        let (Some(path), Some(snapshot), Some(fetched_at)) = (
            self.cache_path.as_deref(),
            self.snapshot.as_ref(),
            self.fetched_at,
        ) else {
            return;
        };
        let cache = PersistedSnapshot {
            schema: CACHE_SCHEMA,
            fetched_at,
            etag: self.etag.clone(),
            snapshot: snapshot.clone(),
        };
        let Ok(bytes) = serde_json::to_vec(&cache) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let temporary = path.with_extension("json.tmp");
        if fs::write(&temporary, bytes).is_ok() {
            let _ = fs::rename(&temporary, path);
        }
    }

    #[cfg(test)]
    pub fn snapshot(&self) -> Option<&SlumSnapshot> {
        self.snapshot.as_ref()
    }

    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    #[cfg(test)]
    pub fn fetched_at(&self) -> Option<u64> {
        self.fetched_at
    }

    #[cfg(test)]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn is_fresh(&self, now: u64) -> bool {
        self.fetched_at
            .is_some_and(|fetched| now.saturating_sub(fetched) < DISCOVERY_TTL.as_secs())
    }

    pub fn adopted_libgen(&self) -> Vec<String> {
        self.snapshot
            .as_ref()
            .map(SlumSnapshot::adopted_libgen)
            .unwrap_or_default()
    }

    pub fn ranks(&self) -> HashMap<String, u8> {
        self.snapshot
            .as_ref()
            .map(SlumSnapshot::ranks)
            .unwrap_or_default()
    }

    /// Replace the snapshot with a successfully parsed one. `etag` may be
    /// absent; the previous validator is then dropped to avoid a stale 304.
    pub fn store(
        &mut self,
        snapshot: SlumSnapshot,
        etag: Option<String>,
        now: u64,
    ) -> AdoptionSummary {
        let before: HashSet<String> = self
            .snapshot
            .as_ref()
            .map(|old| {
                old.domains
                    .iter()
                    .map(|domain| domain.host.clone())
                    .collect()
            })
            .unwrap_or_default();
        let previous_adopted: HashSet<String> = self.adopted_libgen().into_iter().collect();
        let summary = adoption_summary(&snapshot, &previous_adopted, &before);
        let snapshot_is_empty = snapshot.is_empty();
        if !snapshot_is_empty {
            self.snapshot = Some(snapshot);
            self.fetched_at = Some(now);
            self.etag = etag;
            self.last_error = None;
            self.persist();
        }
        summary
    }

    /// A 304 means the cached body is still current. Extend the TTL and keep
    /// the same snapshot; a successful refresh also clears the last error.
    pub fn touch(&mut self, now: u64) {
        if self.snapshot.is_some() {
            self.fetched_at = Some(now);
            self.last_error = None;
            self.persist();
        }
    }

    pub fn record_error(&mut self, message: impl Into<String>) {
        self.last_error = Some(message.into());
    }

    pub fn status(&self, now: u64) -> SourceStatus {
        let stale = !self.is_fresh(now);
        let adopted: Vec<String> = self.adopted_libgen();
        let adopted_hosts: HashSet<String> =
            adopted.iter().filter_map(|base| host_of(base)).collect();
        let groups = self
            .snapshot
            .as_ref()
            .map(|snapshot| {
                let mut groups: Vec<SourceGroup> = Vec::new();
                for domain in &snapshot.domains {
                    let index = match groups.iter().position(|group| group.id == domain.group) {
                        Some(index) => index,
                        None => {
                            groups.push(SourceGroup {
                                id: domain.group.clone(),
                                domains: Vec::new(),
                            });
                            groups.len() - 1
                        }
                    };
                    let mut view = SourceDomainView::from(domain);
                    view.adopted = domain.is_libgen() && adopted_hosts.contains(&domain.host);
                    groups[index].domains.push(view);
                }
                groups
            })
            .unwrap_or_default();
        SourceStatus {
            generated_at: self
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.generated_at.clone()),
            refreshed_at: self.fetched_at,
            stale,
            last_error: self.last_error.clone(),
            active: adopted,
            groups,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedSnapshot {
    schema: u32,
    fetched_at: u64,
    etag: Option<String>,
    snapshot: SlumSnapshot,
}

fn adoption_summary(
    snapshot: &SlumSnapshot,
    previous_adopted: &HashSet<String>,
    previous_hosts: &HashSet<String>,
) -> AdoptionSummary {
    let libgen: Vec<&DiscoveredDomain> = snapshot
        .domains
        .iter()
        .filter(|domain| domain.is_libgen())
        .collect();
    let adopted = snapshot.adopted_libgen();
    let added = adopted
        .iter()
        .filter(|base| host_of(base).is_some_and(|host| !previous_adopted.contains(&host)))
        .count();
    let updated = snapshot
        .domains
        .iter()
        .filter(|domain| previous_hosts.contains(&domain.host))
        .count();
    AdoptionSummary {
        total: libgen.len(),
        adopted: adopted.len(),
        protected: libgen
            .iter()
            .filter(|domain| domain.state == SourceState::Protected)
            .count(),
        down: libgen
            .iter()
            .filter(|domain| domain.state == SourceState::Down)
            .count(),
        added,
        updated,
    }
}

/// Parse the SLUM `status.json` snapshot defensively.
///
/// Unknown fields are ignored, a missing `last_check` is tolerated, and a
/// changed top-level shape is an error rather than a panic. Callers keep the
/// previous snapshot on error.
pub fn parse_slum(body: &str) -> Result<SlumSnapshot, String> {
    let raw: RawStatus = serde_json::from_str(body)
        .map_err(|error| format!("SLUM snapshot is not the expected JSON: {error}"))?;
    let mut domains: Vec<DiscoveredDomain> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for site in &raw.sites {
        let group = site.id.trim().to_ascii_lowercase();
        if group.is_empty() {
            continue;
        }
        for raw_domain in &site.domains {
            if raw_domain.collecting {
                continue;
            }
            let Some(url) = raw_domain.url.as_deref().and_then(parse_domain_url) else {
                continue;
            };
            let state = SourceState::parse(
                raw_domain
                    .display_status
                    .as_deref()
                    .or(raw_domain.status.as_deref()),
            );
            let check = raw_domain.last_check.as_ref();
            let protection = check
                .and_then(|check| check.protection_type.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let domain = DiscoveredDomain {
                host: url.host.clone(),
                base: url.base,
                group: group.clone(),
                state,
                protection,
                last_checked: check.and_then(|check| check.timestamp.clone()),
                latency_ms: check.and_then(|check| check.latency_ms),
                body_verified: check
                    .and_then(|check| check.body_contains_pass)
                    .unwrap_or(false),
                role: raw_domain
                    .role
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(|value| value.to_ascii_lowercase()),
            };
            // Prefer the best state when the same host appears twice.
            if let Some(existing) = domains
                .iter_mut()
                .find(|existing| existing.host == domain.host)
            {
                if state_rank(domain.state) < state_rank(existing.state) {
                    *existing = domain;
                }
                continue;
            }
            if seen.insert(domain.host.clone()) {
                domains.push(domain);
            }
            if domains.len() >= MAX_SNAPSHOT_DOMAINS {
                break;
            }
        }
        if domains.len() >= MAX_SNAPSHOT_DOMAINS {
            break;
        }
    }
    if domains.is_empty() {
        return Err("SLUM snapshot contained no usable domains".to_owned());
    }
    Ok(SlumSnapshot {
        generated_at: raw.generated_at,
        domains,
    })
}

fn state_rank(state: SourceState) -> u8 {
    match state {
        SourceState::Up => 0,
        SourceState::Degraded => 1,
        SourceState::Protected => 2,
        SourceState::Down => 3,
        SourceState::Unknown => 4,
    }
}

struct ParsedUrl {
    host: String,
    base: String,
}

fn parse_domain_url(value: &str) -> Option<ParsedUrl> {
    let url = url::Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    if url.path() != "/" && !url.path().is_empty() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let mut host_with_port = host.clone();
    if let Some(port) = url.port() {
        host_with_port = format!("{host_with_port}:{port}");
    }
    let base = url.origin().ascii_serialization();
    Some(ParsedUrl {
        host: host_with_port,
        base,
    })
}

fn host_of(base: &str) -> Option<String> {
    let url = url::Url::parse(base).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    match url.port() {
        Some(port) => Some(format!("{host}:{port}")),
        None => Some(host),
    }
}

/// A conservative public-host check. Discovered domains must be ASCII DNS
/// names with at least one dot and an alphabetic TLD. Ports are handled by the
/// caller; this sees only the hostname.
pub fn valid_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
        return false;
    }
    if !host.is_ascii() || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let tld = labels[labels.len() - 1];
    if tld.len() < 2 || !tld.chars().all(|character| character.is_ascii_alphabetic()) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
    })
}

/// Epoch seconds. Discovery compares wall-clock times because its cache is
/// persisted; monotonic time would not survive a restart.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

/// Small UTC formatter for diagnostics only; avoids a date dependency.
fn humantime_utc(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let seconds = unix % 86_400;
    // Howard Hinnant's civil_from_days, valid for the range we care about.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    )
}

/// Read the cache path (tests use it to prove persistence).
#[cfg(test)]
pub fn cache_path_is_file(path: &std::path::Path) -> bool {
    path.is_file()
}

#[derive(Debug, Deserialize)]
struct RawStatus {
    #[serde(default)]
    generated_at: Option<String>,
    #[serde(default)]
    sites: Vec<RawSite>,
}

#[derive(Debug, Deserialize)]
struct RawSite {
    #[serde(default)]
    id: String,
    #[serde(default)]
    domains: Vec<RawDomain>,
}

#[derive(Debug, Deserialize)]
struct RawDomain {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    display_status: Option<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    collecting: bool,
    #[serde(default)]
    last_check: Option<RawCheck>,
}

#[derive(Debug, Deserialize)]
struct RawCheck {
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    latency_ms: Option<u64>,
    #[serde(default)]
    body_contains_pass: Option<bool>,
    #[serde(default)]
    protection_type: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const SNAPSHOT: &str = include_str!("../../tests/fixtures/slum-status.json");
    const SNAPSHOT_WITH_DOWN: &str =
        include_str!("../../tests/fixtures/slum-status-2026-11-28.json");
    const CHANGED: &str = include_str!("../../tests/fixtures/slum-status-changed.json");

    #[test]
    fn parses_the_real_snapshot_and_keeps_every_group() {
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        assert!(snapshot.generated_at.is_some());
        let groups: HashSet<&str> = snapshot
            .domains
            .iter()
            .map(|domain| domain.group.as_str())
            .collect();
        for group in [
            "annas",
            "libgen",
            "zlibrary",
            "scihub",
            "randombook",
            "other",
        ] {
            assert!(groups.contains(group), "group {group}");
        }
        let libgen: Vec<&DiscoveredDomain> = snapshot
            .domains
            .iter()
            .filter(|domain| domain.group == "libgen")
            .collect();
        assert!(libgen.iter().any(|domain| domain.state == SourceState::Up));
        assert!(
            libgen
                .iter()
                .any(|domain| domain.state == SourceState::Protected)
        );
    }

    #[test]
    fn parses_the_current_snapshot_with_a_down_libgen_domain() {
        let snapshot = parse_slum(SNAPSHOT_WITH_DOWN).expect("snapshot");
        let down = snapshot
            .domains
            .iter()
            .find(|domain| domain.host == "libgen.li")
            .expect("libgen.li");
        assert_eq!(down.state, SourceState::Down);
        // A DOWN domain is never adopted, but it still ranks last.
        assert!(!down.state.is_adoptable());
        assert_eq!(snapshot.ranks().get("libgen.li"), Some(&3));
    }

    #[test]
    fn only_up_and_degraded_libgen_domains_are_adopted() {
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        let adopted = snapshot.adopted_libgen();
        assert_eq!(
            adopted,
            vec![
                "https://libgen.bz".to_owned(),
                "https://libgen.vg".to_owned(),
                "https://libgen.li".to_owned()
            ],
            "core first, then UP in feed order; protected domains are excluded"
        );
        assert!(!adopted.iter().any(|base| base.contains("libgen.gl")));
        assert!(!adopted.iter().any(|base| base.contains("libgen.la")));
    }

    #[test]
    fn down_and_protected_never_enter_the_candidate_list() {
        let snapshot = parse_slum(SNAPSHOT_WITH_DOWN).expect("snapshot");
        let adopted = snapshot.adopted_libgen();
        assert_eq!(
            adopted,
            vec![
                "https://libgen.bz".to_owned(),
                "https://libgen.vg".to_owned()
            ]
        );
    }

    #[test]
    fn merge_dedupes_hosts_and_prefers_a_better_state() {
        let body = r#"{
          "generated_at": "2026-11-28T00:00:00Z",
          "sites": [
            {"id": "libgen", "domains": [
              {"url": "https://libgen.bz", "status": "DOWN", "last_check": {"timestamp": "t", "body_contains_pass": true}},
              {"url": "https://libgen.bz/", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}}
            ]},
            {"id": "libgen", "domains": [
              {"url": "HTTPS://LIBGEN.BZ", "status": "DEGRADED", "last_check": {"timestamp": "t", "body_contains_pass": true}}
            ]}
          ]
        }"#;
        let snapshot = parse_slum(body).expect("snapshot");
        assert_eq!(snapshot.domains.len(), 1);
        assert_eq!(snapshot.domains[0].host, "libgen.bz");
        assert_eq!(snapshot.domains[0].state, SourceState::Up);
        assert_eq!(snapshot.adopted_libgen(), vec!["https://libgen.bz"]);
    }

    #[test]
    fn rejects_non_https_and_malformed_hosts_from_adoption() {
        let body = r#"{
          "generated_at": "2026-11-28T00:00:00Z",
          "sites": [{"id": "libgen", "domains": [
            {"url": "http://libgen.example", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://127.0.0.1", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://-bad.example", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://good.example", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}}
          ]}]
        }"#;
        let snapshot = parse_slum(body).expect("snapshot");
        assert_eq!(snapshot.adopted_libgen(), vec!["https://good.example"]);
    }

    #[test]
    fn collecting_and_unverified_domains_are_not_adopted() {
        let body = r#"{
          "generated_at": "2026-11-28T00:00:00Z",
          "sites": [{"id": "libgen", "domains": [
            {"url": "https://collecting.example", "status": "UP", "collecting": true, "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://challenge.example", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": false}},
            {"url": "https://real.example", "status": "DEGRADED", "last_check": {"timestamp": "t", "body_contains_pass": true}}
          ]}]
        }"#;
        let snapshot = parse_slum(body).expect("snapshot");
        assert_eq!(snapshot.adopted_libgen(), vec!["https://real.example"]);
    }

    #[test]
    fn a_changed_snapshot_is_a_typed_error_not_a_panic() {
        let error = parse_slum(CHANGED).expect_err("changed markup");
        assert!(
            error.contains("expected JSON") || error.contains("no usable domains"),
            "{error}"
        );
        assert!(parse_slum("<html>maintenance</html>").is_err());
        assert!(parse_slum("{}").is_err());
        assert!(parse_slum(r#"{"sites": []}"#).is_err());
    }

    #[test]
    fn ranks_follow_status_and_body_verification() {
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        let ranks = snapshot.ranks();
        assert_eq!(ranks.get("libgen.bz"), Some(&0));
        assert_eq!(ranks.get("libgen.vg"), Some(&0));
        assert_eq!(ranks.get("libgen.gl"), Some(&1));
        assert_eq!(ranks.get("libgen.la"), Some(&1));
    }

    #[test]
    fn a_failed_parse_keeps_the_last_good_snapshot() {
        let mut discovery = SourceDiscovery::default();
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        discovery.store(snapshot, Some("\"v1\"".to_owned()), 1_000);
        assert_eq!(discovery.adopted_libgen().len(), 3);
        discovery.record_error("SLUM answered 503");
        assert_eq!(discovery.adopted_libgen().len(), 3);
        assert_eq!(discovery.last_error(), Some("SLUM answered 503"));
        assert!(!discovery.status(1_000).stale);
        assert!(discovery.status(1_000 + DISCOVERY_TTL.as_secs()).stale);
    }

    #[test]
    fn a_good_snapshot_replaces_the_cache_and_persists() {
        let dir = tempfile::TempDir::new().expect("temp");
        let path = dir.path().join("source-discovery.json");
        let mut discovery = SourceDiscovery::with_cache_path(&path);
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        let summary = discovery.store(snapshot, Some("etag-1".to_owned()), 42);
        assert_eq!(summary.adopted, 3);
        assert!(cache_path_is_file(&path));

        let restored = SourceDiscovery::with_cache_path(&path);
        assert_eq!(restored.fetched_at(), Some(42));
        assert_eq!(restored.etag(), Some("etag-1"));
        assert_eq!(restored.adopted_libgen().len(), 3);
        assert!(restored.status(42).last_error.is_none());
    }

    #[test]
    fn a_corrupt_cache_is_ignored_without_panicking() {
        let dir = tempfile::TempDir::new().expect("temp");
        let path = dir.path().join("source-discovery.json");
        let mut file = fs::File::create(&path).expect("create");
        file.write_all(b"{not json").expect("write");
        let discovery = SourceDiscovery::with_cache_path(&path);
        assert!(discovery.snapshot().is_none());
        assert!(discovery.adopted_libgen().is_empty());
    }

    #[test]
    fn a_304_extends_the_ttl_without_touching_the_domains() {
        let mut discovery = SourceDiscovery::default();
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        discovery.store(snapshot, Some("etag".to_owned()), 1_000);
        discovery.record_error("SLUM is unreachable");
        discovery.touch(2_000);
        assert_eq!(discovery.fetched_at(), Some(2_000));
        assert_eq!(discovery.adopted_libgen().len(), 3);
        assert!(discovery.last_error().is_none(), "a 304 clears the error");
        assert!(!discovery.status(2_000).stale);
    }

    #[test]
    fn status_exposes_groups_and_marks_only_libgen_as_adopted() {
        let mut discovery = SourceDiscovery::default();
        let snapshot = parse_slum(SNAPSHOT).expect("snapshot");
        discovery.store(snapshot, None, 100);
        let status = discovery.status(100);
        assert_eq!(status.active.len(), 3);
        let libgen = status
            .groups
            .iter()
            .find(|group| group.id == "libgen")
            .expect("libgen group");
        assert!(libgen.domains.iter().any(|domain| domain.adopted));
        let annas = status
            .groups
            .iter()
            .find(|group| group.id == "annas")
            .expect("annas group");
        assert!(annas.domains.iter().all(|domain| !domain.adopted));
    }

    #[test]
    fn the_hostname_validator_is_conservative() {
        assert!(valid_host("libgen.bz"));
        assert!(valid_host("a-b.example.co.uk"));
        assert!(!valid_host("localhost"));
        assert!(!valid_host("127.0.0.1"));
        assert!(!valid_host("-leading.example"));
        assert!(!valid_host("trailing-.example"));
        assert!(!valid_host("double..example"));
        assert!(!valid_host("only-one-label"));
        assert!(!valid_host("bad_host.example"));
        assert!(valid_host("xn--bcher-kva.example"));
    }
}
