//! Mirror health, ordering, pacing and stickiness for AudiobookBay.
//!
//! Health is keyed by **base URL**, not host, because the scheme is part of the
//! fact: `https://audiobookbay.lu` verifies while `https://audiobookbay.is`
//! has an expired certificate and only works over `http://`. A single host
//! therefore has two possible candidates with different truth about TLS.
//!
//! Ordering is: cooling hosts last (never dropped), then a base whose HTTPS is
//! proven, then success EWMA, then latency EWMA, then the compiled order. The
//! last successful base is tried first while it is healthy, so a normal search
//! does not walk the list.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::super::MirrorHealth;

/// The minimum gap between requests to one base. The live site tolerates
/// roughly one request a second; 1.2 s leaves a margin without making a
/// six-row search wait a minute.
pub(super) const MIN_PAUSE: Duration = Duration::from_millis(1_200);
/// A 429, or a 503 that asked us to slow down.
const THROTTLE_PAUSE: Duration = Duration::from_secs(6);
/// Two 5xx answers in a row are load, not a dead domain.
const SERVER_ERROR_PAUSE: Duration = Duration::from_secs(30);
const INITIAL_COOLDOWN: Duration = Duration::from_secs(15);
const MAX_COOLDOWN: Duration = Duration::from_secs(300);
const EWMA_ALPHA: f64 = 0.4;

/// What one request to one base produced. The four cases are deliberately
/// apart: a zero-result page is an answer, a 429 is not a dead host, and a
/// 500 under load is neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// A real search page with at least one row.
    Answer,
    /// A real search page that honestly listed nothing.
    Empty,
    /// HTTP 429, or a 503 that asked us to slow down.
    Throttled,
    /// A network/TLS error, a challenge, an unreadable page, or a real error.
    Failed,
}

/// Why an [`Outcome::Failed`] happened. Only `Server` earns the longer pause;
/// `Tls` is what teaches `tls_ok` false and adds the HTTP fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Network,
    Server,
    Tls,
}

#[derive(Debug, Clone, Default)]
struct BaseHealth {
    failures: u32,
    server_errors: u32,
    cooldown_until: Option<Instant>,
    success: Option<f64>,
    latency_ms: Option<f64>,
    tls_ok: Option<bool>,
    last_success: bool,
}

impl BaseHealth {
    fn success_score(&self) -> f64 {
        self.success.unwrap_or(0.5)
    }

    fn latency_score(&self) -> f64 {
        self.latency_ms.unwrap_or(1_000.0)
    }

    fn cooling(&self, now: Instant) -> bool {
        self.cooldown_until.is_some_and(|until| until > now)
    }
}

/// One global pacer, keyed per base. A slot is reserved before the sleep, so
/// two concurrent callers cannot claim the same instant.
#[derive(Debug, Default)]
struct Pacer {
    next: HashMap<String, Instant>,
    paused: bool,
}

impl Pacer {
    fn reserve(&mut self, base: &str) -> Duration {
        if self.paused {
            return Duration::ZERO;
        }
        let now = Instant::now();
        let slot = self.next.entry(base.to_owned()).or_insert(now);
        let at = (*slot).max(now);
        *slot = at + MIN_PAUSE;
        at.saturating_duration_since(now)
    }

    fn hold(&mut self, base: &str, delay: Duration) {
        if self.paused {
            return;
        }
        let now = Instant::now();
        let slot = self.next.entry(base.to_owned()).or_insert(now);
        *slot = (*slot).max(now + delay);
    }
}

/// Health, ordering, stickiness and pacing for one set of bases.
#[derive(Debug)]
pub struct MirrorSelector {
    bases: Vec<String>,
    health: HashMap<String, BaseHealth>,
    pacer: Pacer,
    sticky: Option<String>,
}

impl MirrorSelector {
    pub fn new(bases: Vec<String>) -> Self {
        Self {
            bases,
            health: HashMap::new(),
            pacer: Pacer::default(),
            sticky: None,
        }
    }

    /// Tests and callers that promise not to hammer the site. Cooldowns are
    /// still recorded: they are health, not pacing.
    pub fn unpaced(bases: Vec<String>) -> Self {
        let mut selector = Self::new(bases);
        selector.pacer.paused = true;
        selector
    }

    pub fn bases(&self) -> &[String] {
        &self.bases
    }

    /// Add candidates without disturbing compiled health. Used by the registry
    /// hint; a host already present in either scheme is ignored.
    pub fn add_bases(&mut self, bases: impl IntoIterator<Item = String>) -> usize {
        let mut added = 0;
        for base in bases {
            let Some(base) = normalise_base(&base) else {
                continue;
            };
            let Some(host) = host_of(&base) else {
                continue;
            };
            if self
                .bases
                .iter()
                .any(|existing| host_of(existing).as_deref() == Some(host.as_str()))
            {
                continue;
            }
            self.bases.push(base);
            added += 1;
        }
        added
    }

    /// The HTTP twin of an HTTPS base, added only after a TLS failure. Returns
    /// the new base when it was not already a candidate.
    pub fn add_http_fallback(&mut self, https_base: &str) -> Option<String> {
        let host = https_base.strip_prefix("https://")?;
        let http = format!("http://{host}");
        if self.bases.iter().any(|base| base == &http) {
            return None;
        }
        self.bases.push(http.clone());
        Some(http)
    }

    /// The wait this caller must observe. The slot is reserved now.
    pub fn wait(&mut self, base: &str) -> Duration {
        self.pacer.reserve(base)
    }

    /// The delay currently held for a base, for diagnostics and tests.
    pub fn held_for(&self, base: &str) -> Duration {
        self.pacer
            .next
            .get(base)
            .map(|at| at.saturating_duration_since(Instant::now()))
            .unwrap_or_default()
    }

    pub fn note(&mut self, base: &str, outcome: Outcome) {
        self.note_with_latency(base, outcome, Duration::ZERO);
    }

    /// Record one attempt. `latency` is the request's own elapsed time, not the
    /// pacer's wait.
    pub fn note_with_latency(&mut self, base: &str, outcome: Outcome, latency: Duration) {
        match outcome {
            Outcome::Answer | Outcome::Empty => self.note_success(base, latency),
            Outcome::Throttled => self.note_throttled(base),
            Outcome::Failed => self.note_failure(base, FailureKind::Network, latency),
        }
    }

    pub fn note_failure(&mut self, base: &str, kind: FailureKind, latency: Duration) {
        let now = Instant::now();
        let entry = self.health.entry(base.to_owned()).or_default();
        entry.failures = entry.failures.saturating_add(1);
        entry.server_errors = if kind == FailureKind::Server {
            entry.server_errors.saturating_add(1)
        } else {
            0
        };
        entry.success = Some(ewma(entry.success_score(), 0.0));
        if kind == FailureKind::Server {
            entry.latency_ms = Some(ewma(entry.latency_score(), latency_ms(latency)));
        }
        if base.starts_with("https://") && kind == FailureKind::Tls {
            entry.tls_ok = Some(false);
        }
        let repeated_server = entry.server_errors >= 2;
        let cooldown = if repeated_server {
            SERVER_ERROR_PAUSE
        } else if entry.failures >= 2 {
            let exponent = (entry.failures - 2).min(5);
            INITIAL_COOLDOWN
                .checked_mul(1u32 << exponent)
                .unwrap_or(MAX_COOLDOWN)
                .min(MAX_COOLDOWN)
        } else {
            Duration::ZERO
        };
        if !cooldown.is_zero() {
            // Deterministic per-base jitter keeps retries from synchronising
            // without a random-number dependency.
            let jitter = (base.bytes().map(u32::from).sum::<u32>() % 20) as f64 / 100.0;
            entry.cooldown_until = Some(now + cooldown.mul_f64(1.0 + jitter));
            self.pacer.hold(base, cooldown);
        }
        if self.sticky.as_deref() == Some(base) {
            self.sticky = None;
        }
    }

    pub(super) fn note_success(&mut self, base: &str, latency: Duration) {
        let entry = self.health.entry(base.to_owned()).or_default();
        entry.failures = 0;
        entry.server_errors = 0;
        entry.cooldown_until = None;
        entry.success = Some(ewma(entry.success_score(), 1.0));
        entry.latency_ms = Some(ewma(entry.latency_score(), latency_ms(latency)));
        if base.starts_with("https://") {
            entry.tls_ok = Some(true);
        }
        entry.last_success = true;
        self.sticky = Some(base.to_owned());
    }

    fn note_throttled(&mut self, base: &str) {
        let now = Instant::now();
        let entry = self.health.entry(base.to_owned()).or_default();
        entry.failures = entry.failures.saturating_add(1);
        entry.server_errors = 0;
        entry.success = Some(ewma(entry.success_score(), 0.0));
        entry.cooldown_until = Some(now + THROTTLE_PAUSE);
        self.pacer.hold(base, THROTTLE_PAUSE);
        if self.sticky.as_deref() == Some(base) {
            self.sticky = None;
        }
    }

    /// Every base, in the order this device should try them.
    pub fn order(&self) -> Vec<String> {
        let now = Instant::now();
        let mut ranked: Vec<(u8, u8, f64, f64, usize, String)> = self
            .bases
            .iter()
            .enumerate()
            .map(|(index, base)| {
                let health = self.health.get(base);
                let tier = u8::from(health.is_some_and(|health| health.cooling(now)));
                let https = u8::from(
                    !(base.starts_with("https://")
                        && health.and_then(|health| health.tls_ok) == Some(true)),
                );
                let success = -health.map(BaseHealth::success_score).unwrap_or(0.5);
                let latency = health.map(BaseHealth::latency_score).unwrap_or(1_000.0);
                (tier, https, success, latency, index, base.clone())
            })
            .collect();
        ranked.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then(left.1.cmp(&right.1))
                .then(
                    left.2
                        .partial_cmp(&right.2)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
                .then(
                    left.3
                        .partial_cmp(&right.3)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
                .then(left.4.cmp(&right.4))
        });
        if let Some(sticky) = &self.sticky
            && let Some(position) = ranked
                .iter()
                .position(|(tier, _, _, _, _, base)| *tier == 0 && base == sticky)
        {
            let active = ranked.remove(position);
            ranked.insert(0, active);
        }
        ranked
            .into_iter()
            .map(|(_, _, _, _, _, base)| base)
            .collect()
    }

    /// The per-base view the search page carries for diagnostics. `host`
    /// carries the full base URL for this provider, because the scheme is part
    /// of the health key.
    pub fn snapshot(&self) -> Vec<MirrorHealth> {
        let now = Instant::now();
        self.bases
            .iter()
            .map(|base| {
                let health = self.health.get(base).cloned().unwrap_or_default();
                MirrorHealth {
                    host: base.clone(),
                    failures: health.failures,
                    cooling_down: health.cooling(now),
                    last_success: health.last_success,
                }
            })
            .collect()
    }

    /// Clear cooldowns after a network change. This crate has no connectivity
    /// signal without a new dependency, so this is a named hook the Android
    /// shell can call from its connectivity callback when that seam is wired;
    /// learning (`success`, `latency_ms`, `tls_ok`) survives, only the timers
    /// reset.
    pub fn network_changed(&mut self) {
        for health in self.health.values_mut() {
            health.cooldown_until = None;
            health.server_errors = 0;
        }
        self.pacer.next.clear();
    }
}

fn ewma(previous: f64, sample: f64) -> f64 {
    EWMA_ALPHA * sample + (1.0 - EWMA_ALPHA) * previous
}

fn latency_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

/// Trim, validate and canonicalise a base URL. A path, query, fragment or
/// credentials disqualify it: every request is built from the origin.
pub(super) fn normalise_base(base: &str) -> Option<String> {
    let base = base.trim().trim_end_matches('/');
    let url = url::Url::parse(base).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    url.host_str()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if !url.path().is_empty() && url.path() != "/" {
        return None;
    }
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

/// The host, with a port when the base carries one (the test stub does).
pub(super) fn host_of(base: &str) -> Option<String> {
    let url = url::Url::parse(base).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bases() -> Vec<String> {
        vec![
            "https://audiobookbay.lu".to_owned(),
            "http://audiobookbay.is".to_owned(),
            "http://audiobookbay.fi".to_owned(),
        ]
    }

    #[test]
    fn a_proven_https_base_outranks_a_faster_http_one() {
        let mut selector = MirrorSelector::unpaced(bases());
        selector.note_with_latency(
            "http://audiobookbay.fi",
            Outcome::Answer,
            Duration::from_millis(10),
        );
        selector.note_with_latency(
            "https://audiobookbay.lu",
            Outcome::Answer,
            Duration::from_millis(500),
        );
        assert_eq!(selector.order()[0], "https://audiobookbay.lu");
    }

    #[test]
    fn success_then_latency_then_compiled_order_break_ties() {
        let mut selector = MirrorSelector::unpaced(bases());
        selector.note_with_latency(
            "http://audiobookbay.is",
            Outcome::Answer,
            Duration::from_millis(400),
        );
        selector.note_with_latency(
            "http://audiobookbay.fi",
            Outcome::Answer,
            Duration::from_millis(100),
        );
        // Both HTTP, both success 1.0: the lower latency wins.
        assert_eq!(selector.order()[0], "http://audiobookbay.fi");
        // A third untried base keeps the compiled order behind them.
        assert_eq!(
            selector.order(),
            vec![
                "http://audiobookbay.fi",
                "http://audiobookbay.is",
                "https://audiobookbay.lu",
            ]
        );
    }

    #[test]
    fn a_cooling_base_is_last_but_never_dropped() {
        let mut selector = MirrorSelector::unpaced(bases());
        selector.note("https://audiobookbay.lu", Outcome::Failed);
        selector.note("https://audiobookbay.lu", Outcome::Failed);
        let ordered = selector.order();
        assert_eq!(ordered.len(), 3);
        assert_eq!(
            ordered.last().map(String::as_str),
            Some("https://audiobookbay.lu")
        );
        assert!(selector.snapshot()[0].cooling_down);
    }

    #[test]
    fn a_throttle_holds_the_base_but_not_the_whole_list() {
        let mut selector = MirrorSelector::unpaced(bases());
        selector.note("http://audiobookbay.is", Outcome::Throttled);
        assert!(selector.snapshot()[1].cooling_down);
        assert_eq!(
            selector.order().last().map(String::as_str),
            Some("http://audiobookbay.is")
        );
        assert!(selector.held_for("http://audiobookbay.is") <= THROTTLE_PAUSE);
    }

    #[test]
    fn two_server_errors_hold_a_base_for_thirty_seconds() {
        let mut selector = MirrorSelector::unpaced(bases());
        selector.note_failure(
            "http://audiobookbay.fi",
            FailureKind::Server,
            Duration::ZERO,
        );
        selector.note_failure(
            "http://audiobookbay.fi",
            FailureKind::Server,
            Duration::ZERO,
        );
        assert!(selector.snapshot()[2].cooling_down);
    }

    #[test]
    fn a_network_change_clears_cooldowns_but_keeps_learning() {
        let mut selector = MirrorSelector::unpaced(bases());
        selector.note_with_latency(
            "https://audiobookbay.lu",
            Outcome::Answer,
            Duration::from_millis(200),
        );
        selector.note("http://audiobookbay.is", Outcome::Failed);
        selector.note("http://audiobookbay.is", Outcome::Failed);
        selector.network_changed();
        assert!(
            selector
                .snapshot()
                .iter()
                .all(|health| !health.cooling_down)
        );
        assert_eq!(selector.order()[0], "https://audiobookbay.lu");
    }

    #[test]
    fn an_http_fallback_is_added_once_after_a_tls_failure() {
        let mut selector = MirrorSelector::new(vec!["https://audiobookbay.lu".to_owned()]);
        assert_eq!(
            selector
                .add_http_fallback("https://audiobookbay.lu")
                .as_deref(),
            Some("http://audiobookbay.lu")
        );
        assert_eq!(selector.add_http_fallback("https://audiobookbay.lu"), None);
        assert_eq!(selector.bases().len(), 2);
    }

    #[test]
    fn a_base_with_a_path_or_credentials_is_refused() {
        assert_eq!(
            normalise_base("https://audiobookbay.lu/"),
            Some("https://audiobookbay.lu".to_owned())
        );
        assert!(normalise_base("https://audiobookbay.lu/abss/x").is_none());
        assert!(normalise_base("https://user:pass@audiobookbay.lu").is_none());
        assert!(normalise_base("ftp://audiobookbay.lu").is_none());
    }
}
