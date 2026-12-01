//! AudiobookBay as a torrent source.
//!
//! The site is a WordPress catalogue whose search is **case-sensitive in the
//! worst way**: a query with one capital letter is silently discarded and the
//! front page is returned with `200`. The only honest signal is the `<title>`:
//! a real answer's title names the query, a dropped one is the front page's
//! title. This module sends a lowercased, punctuation-folded term and checks
//! that title before it trusts a single row.
//!
//! The detail page prints the info hash and every tracker but no magnet, and
//! the `.torrent` link is behind a login. This ticket's scope is public pages
//! only: no account, no cookies, no login. The page is enough. A magnet is
//! built here from a hash that was read from a detail page, with the page's
//! trackers first; a row is only ever offered when its hash came from a page.
//!
//! The search page does not carry the hash, so the best [`DETAIL_LIMIT`] rows
//! are resolved with one detail request each, paced. Seeders and leechers are
//! not published anywhere on the site; no field here invents a zero for them.
//!
//! Domains move and the TLS situation differs per host (`.lu` verifies,
//! `.is/.fi/.se/.ws` only answer over HTTP), so health is keyed by **base URL**
//! and `tls_ok` is learned from real answers, never assumed. The compiled list
//! is the cold-start truth; the only remote hint is an additive JSON registry,
//! fetched in the background and never trusted over local health. The evidence
//! for that decision is `.scratch/audiobooks/abb-domains.md`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use url::Url;
use wreq::header::{ACCEPT, RETRY_AFTER};
use wreq_util::Emulation;

use crate::error::{Error, Result};

use super::parse::{LibgenResult, MediaKind, SearchQuery};
use super::torrent::TORRENT_BASE;
use super::{CoverSize, MirrorLink, ResultCover, SearchPage, audio_cover, rank_results};

mod mirror;
mod page;

pub use mirror::{FailureKind, MirrorSelector, Outcome};
pub use page::{
    Detail, SearchParse, SearchRow, magnet, parse_detail_page, parse_detail_page_at,
    parse_search_page, search_term,
};

use mirror::{host_of, normalise_base};

/// Stable provider id for source reports and settings.
pub const PROVIDER_ID: &str = "audiobookbay";
/// Human label for attribution.
pub const PROVIDER_LABEL: &str = "AudiobookBay";

/// The compiled cold-start list, with the scheme measured to work on
/// 2026-11-29. `.lu` is the only base whose certificate verifies; the others
/// answer over plain HTTP. `.li` and `.nl` are deliberately absent: `.li` now
/// returns an ad-redirect shell and `.nl` only redirects to `.lu`.
pub const MIRRORS: [&str; 6] = [
    "https://audiobookbay.lu",
    "http://audiobookbay.is",
    "http://audiobookbay.fi",
    "http://audiobookbay.se",
    "http://audiobookbay.ws",
    "http://theaudiobookbay.se",
];

/// The third-party registry that is the only machine-readable ABB list found.
/// It is stale today (it still lists `.li`), so it is an additive hint only.
/// Deleting this constant and its call leaves the compiled list as the whole
/// story; see `.scratch/audiobooks/abb-domains.md` §3.
pub const DISCOVERY_URL: &str =
    "https://raw.githubusercontent.com/JeremiahM37/librarr-sources/main/sources.json";

/// AudiobookBay prints nine posts on a search page.
pub const PAGE_SIZE: u32 = 9;

/// How many rows get their detail page read on one page of results. A detail
/// request is one paced round trip; the best-ranked hits are the ones worth
/// it, exactly as the ipaudio provider limits its part probes.
pub const DETAIL_LIMIT: usize = 6;

/// Trackers added after the page's own list when building a magnet. The page
/// normally prints ten or more; these cover the case where it prints none.
pub const FALLBACK_TRACKERS: [&str; 4] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://tracker.tiny-vps.com:6969/announce",
];

const FRONT_PAGE_TITLE: &str = "Unabridged Audiobooks Free Download";
const DISCOVERY_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const DISCOVERY_RETRY: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_DISCOVERED: usize = 4;
const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Default)]
struct DiscoveryState {
    fetched_at: Option<Instant>,
    refreshing: bool,
    last_error: Option<String>,
}

#[derive(Debug)]
struct Discovery {
    url: Option<String>,
    state: Mutex<DiscoveryState>,
}

/// The live provider. One is installed for the process by the production
/// acquisition client; the audio fan-out reports `Skipped` when none is.
pub struct AudiobookBayProvider {
    client: wreq::Client,
    selector: Arc<Mutex<MirrorSelector>>,
    discovery: Arc<Discovery>,
    /// Jacket URLs the parser produced, keyed by result key. The WebView hands
    /// an image URL back to `result_cover`; only the exact URL a search parsed
    /// is fetched, so the command cannot be used as a general image proxy.
    cover_urls: Mutex<HashMap<String, String>>,
    covers: audio_cover::AudioCoverCache,
}

impl AudiobookBayProvider {
    /// Production provider: the compiled six and the additive registry hint.
    pub fn new() -> Result<Self> {
        Self::build(
            MIRRORS.iter().map(|base| (*base).to_owned()).collect(),
            false,
            Some(DISCOVERY_URL.to_owned()),
        )
    }

    /// Explicit bases, pacing on, no discovery. Diagnostics and tests use this.
    pub fn with_bases(bases: Vec<String>) -> Result<Self> {
        Self::build(bases, false, None)
    }

    /// The fake-server form: no sleeps, so a test does not pay 1.2 s per row.
    pub fn with_bases_unpaced(bases: Vec<String>) -> Result<Self> {
        Self::build(bases, true, None)
    }

    fn build(bases: Vec<String>, unpaced: bool, discovery_url: Option<String>) -> Result<Self> {
        let mut normalised = Vec::new();
        for base in bases {
            let Some(base) = normalise_base(&base) else {
                continue;
            };
            if !normalised.iter().any(|existing| existing == &base) {
                normalised.push(base);
            }
        }
        if normalised.is_empty() {
            return Err(Error::AudioSourceUnavailable {
                message: "no AudiobookBay base is configured".to_owned(),
            });
        }
        let client = wreq::Client::builder()
            .emulation(Emulation::Chrome136)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (audiobookbay_client): {error}");
                Error::Offline
            })?;
        let selector = if unpaced {
            MirrorSelector::unpaced(normalised)
        } else {
            MirrorSelector::new(normalised)
        };
        Ok(Self {
            client,
            selector: Arc::new(Mutex::new(selector)),
            discovery: Arc::new(Discovery {
                url: discovery_url,
                state: Mutex::new(DiscoveryState::default()),
            }),
            cover_urls: Mutex::new(HashMap::new()),
            covers: audio_cover::AudioCoverCache::default(),
        })
    }

    /// Search one page with the bases this provider has.
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        let (result, _) = self.search_with_trace(query).await;
        result
    }

    /// True for a row this provider produced. A torrent key is the only shape
    /// AudiobookBay uses; other torrent rows carry no jacket and answer `none`.
    pub fn is_result_key(key: &str) -> bool {
        key.trim().to_ascii_lowercase().starts_with("torrent:")
    }

    /// Remember the exact jacket URL a parsed row printed.
    fn remember_cover(&self, result: &LibgenResult) {
        let Some(url) = result.cover_url.as_deref() else {
            return;
        };
        let Ok(mut map) = self.cover_urls.lock() else {
            return;
        };
        // Search pages are short-lived; a cap keeps a long session's maps from
        // growing without bound. Clearing is enough: the next search repopulates.
        if map.len() >= 1_024 {
            map.clear();
        }
        map.insert(result.md5.to_ascii_lowercase(), url.to_owned());
    }

    /// Resolve the jacket a search parsed for `key`.
    ///
    /// `cover_url` comes back from the WebView, so it must equal the URL this
    /// provider remembered for this row; anything else answers `none`.
    pub async fn cover(&self, key: &str, cover_url: Option<&str>, size: CoverSize) -> ResultCover {
        if !Self::is_result_key(key) {
            return ResultCover::None;
        }
        let key = key.trim().to_ascii_lowercase();
        let expected = self
            .cover_urls
            .lock()
            .ok()
            .and_then(|map| map.get(&key).cloned());
        let Some(expected) = expected else {
            return ResultCover::None;
        };
        if cover_url.map(str::trim) != Some(expected.as_str()) {
            return ResultCover::None;
        }
        let cache_key = audio_cover::cache_key(&key, size);
        if let Some(cached) = self.covers.get(&cache_key) {
            return cached;
        }
        let source = Url::parse(&expected)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| PROVIDER_LABEL.to_owned());
        let answer = audio_cover::fetch(&self.client, &expected, &source).await;
        self.covers.put(cache_key, &answer);
        answer
    }

    /// Tell the provider the network changed. Cooldowns and pacer holds reset;
    /// what was learned about success, latency and TLS survives. There is no
    /// connectivity signal in this crate without a new dependency, so the
    /// shell calls this from its own callback when that seam is wired.
    pub fn network_changed(&self) {
        if let Ok(mut selector) = self.selector.lock() {
            selector.network_changed();
        }
    }

    /// The same search, plus the base/outcome trace in the order tried. The
    /// trace is what diagnostics and the offline tests read.
    pub async fn search_with_trace(
        &self,
        query: &SearchQuery,
    ) -> (Result<SearchPage>, Vec<(String, Outcome)>) {
        if let Err(error) = query.validate() {
            return (Err(error), Vec::new());
        }
        self.maybe_refresh_discovery();
        let Some(term) = search_term(query) else {
            return (Ok(empty_page(query, String::new())), Vec::new());
        };

        let Ok(ordered) = self.selector.lock().map(|selector| selector.order()) else {
            return (Err(Error::LockPoisoned), Vec::new());
        };
        let mut pending: VecDeque<String> = ordered.into();
        let mut seen: HashSet<String> = pending.iter().cloned().collect();
        let mut trace = Vec::new();
        let mut last_error = None;

        while let Some(base) = pending.pop_front() {
            let wait = match self.selector.lock() {
                Ok(mut selector) => selector.wait(&base),
                Err(_) => return (Err(Error::LockPoisoned), trace),
            };
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            let started = Instant::now();
            let fetched = self.fetch_search(&base, &term, query.page.max(1)).await;
            let elapsed = started.elapsed();
            match fetched {
                Ok(SearchParse::Rows { mut rows, .. }) => {
                    self.note(&base, Outcome::Answer, elapsed);
                    trace.push((base.clone(), Outcome::Answer));
                    page::rank_rows(&mut rows, &term);
                    match self.resolve_rows(&base, rows, query, &mut trace).await {
                        (Some(page), _) => return (Ok(page), trace),
                        (None, reason) => {
                            last_error = Some(reason.unwrap_or_else(|| {
                                "AudiobookBay listed rows but none could be resolved".to_owned()
                            }));
                        }
                    }
                }
                Ok(SearchParse::Empty { .. }) => {
                    self.note(&base, Outcome::Empty, elapsed);
                    trace.push((base.clone(), Outcome::Empty));
                    let mut page = empty_page(query, base);
                    page.health = self
                        .selector
                        .lock()
                        .map(|selector| selector.snapshot())
                        .unwrap_or_default();
                    return (Ok(page), trace);
                }
                Ok(SearchParse::Dropped { title }) => {
                    // Do not treat the front page as "no results": that hides a
                    // real regression. Try the next base, then fail loudly.
                    self.note_failure(&base, FailureKind::Network, elapsed);
                    trace.push((base.clone(), Outcome::Failed));
                    last_error = Some(format!(
                        "{base} discarded the search (the page title was {title:?})"
                    ));
                }
                Ok(SearchParse::Challenge) => {
                    self.note_failure(&base, FailureKind::Network, elapsed);
                    trace.push((base.clone(), Outcome::Failed));
                    last_error = Some(format!("{base} served a bot challenge"));
                }
                Ok(SearchParse::Unrecognised) => {
                    self.note_failure(&base, FailureKind::Network, elapsed);
                    trace.push((base.clone(), Outcome::Failed));
                    last_error = Some(format!("{base} served a page that is not a search"));
                }
                Err(FetchError::Throttled) => {
                    self.note(&base, Outcome::Throttled, elapsed);
                    trace.push((base.clone(), Outcome::Throttled));
                    last_error = Some(format!("{base} asked us to slow down"));
                }
                Err(FetchError::Failed(kind)) => {
                    self.note_failure(&base, kind, elapsed);
                    trace.push((base.clone(), Outcome::Failed));
                    last_error = Some(match kind {
                        FailureKind::Tls => format!("{base} failed its TLS check"),
                        FailureKind::Server => format!("{base} answered a server error"),
                        FailureKind::Network => format!("{base} did not answer"),
                    });
                    if kind == FailureKind::Tls
                        && let Ok(mut selector) = self.selector.lock()
                        && let Some(http) = selector.add_http_fallback(&base)
                        && seen.insert(http.clone())
                    {
                        pending.push_back(http);
                    }
                }
            }
        }

        (
            Err(Error::AudioSourceUnavailable {
                message: last_error
                    .unwrap_or_else(|| "every AudiobookBay base refused or timed out".to_owned()),
            }),
            trace,
        )
    }

    /// Fetch and resolve the detail pages of the best rows. Returns `None`
    /// with the reason when the page listed rows but none became a result.
    async fn resolve_rows(
        &self,
        base: &str,
        rows: Vec<SearchRow>,
        query: &SearchQuery,
        trace: &mut Vec<(String, Outcome)>,
    ) -> (Option<SearchPage>, Option<String>) {
        let mut results = Vec::new();
        let mut resolved = 0;
        let before = rows.len();
        for row in rows.iter().take(DETAIL_LIMIT) {
            let wait = match self.selector.lock() {
                Ok(mut selector) => selector.wait(base),
                Err(_) => return (None, Some("the mirror state is poisoned".to_owned())),
            };
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            let started = Instant::now();
            match self.fetch_detail(base, &row.url).await {
                Ok(body) => match parse_detail_page_at(&body, &row.url) {
                    Ok(detail) => {
                        if let Ok(mut selector) = self.selector.lock() {
                            selector.note_success(base, started.elapsed());
                        }
                        if let Some(result) = result_from(row, &detail, base) {
                            resolved += 1;
                            if query.matches_filters(&result) {
                                self.remember_cover(&result);
                                results.push(result);
                            }
                        }
                    }
                    Err(_error) => {
                        // Keep the rows already resolved; a broken later post
                        // must not throw away a good earlier one.
                        self.note_failure(base, FailureKind::Network, started.elapsed());
                        trace.push((base.to_owned(), Outcome::Failed));
                        break;
                    }
                },
                Err(FetchError::Throttled) => {
                    self.note(base, Outcome::Throttled, started.elapsed());
                    trace.push((base.to_owned(), Outcome::Throttled));
                    break;
                }
                Err(FetchError::Failed(kind)) => {
                    self.note_failure(base, kind, started.elapsed());
                    trace.push((base.to_owned(), Outcome::Failed));
                    break;
                }
            }
        }

        if results.is_empty() {
            if resolved > 0 {
                // Every resolved row was removed by a client filter; that is
                // an honest empty page, not a broken mirror. The page still
                // reports how many rows the catalogue listed.
                let mut page = empty_page(query, base.to_owned());
                page.total = before as u64;
                page.total_is_exact = false;
                page.on_page_before_filters = before;
                page.rows_returned = before;
                page.filters_applied = true;
                page.health = self
                    .selector
                    .lock()
                    .map(|selector| selector.snapshot())
                    .unwrap_or_default();
                return (Some(page), None);
            }
            return (
                None,
                Some(format!(
                    "{base} listed {before} post(s) but none produced a torrent"
                )),
            );
        }
        rank_results(&mut results, query);
        let filters_applied = results.len() != before;
        let page = SearchPage {
            results,
            page: query.page.max(1),
            per_page: PAGE_SIZE,
            total: before as u64,
            total_is_exact: false,
            on_page_before_filters: before,
            rows_returned: before,
            unsupported_rows: 0,
            filters_applied,
            source_mirror: host_of(base).unwrap_or_else(|| base.to_owned()),
            health: self
                .selector
                .lock()
                .map(|selector| selector.snapshot())
                .unwrap_or_default(),
            sources: Vec::new(),
        };
        (Some(page), None)
    }

    fn note(&self, base: &str, outcome: Outcome, elapsed: Duration) {
        if let Ok(mut selector) = self.selector.lock() {
            selector.note_with_latency(base, outcome, elapsed);
        }
    }

    fn note_failure(&self, base: &str, kind: FailureKind, elapsed: Duration) {
        if let Ok(mut selector) = self.selector.lock() {
            selector.note_failure(base, kind, elapsed);
        }
    }

    async fn fetch_search(
        &self,
        base: &str,
        term: &str,
        page: u32,
    ) -> std::result::Result<SearchParse, FetchError> {
        let url = search_url(base, term, page);
        let body = self.get_text(&url, base).await?;
        Ok(parse_search_page(&body, base, term))
    }

    async fn fetch_detail(&self, base: &str, url: &str) -> std::result::Result<String, FetchError> {
        let base = Url::parse(base).map_err(|_| FetchError::Failed(FailureKind::Network))?;
        let parsed = Url::parse(url).map_err(|_| FetchError::Failed(FailureKind::Network))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.origin() != base.origin() {
            return Err(FetchError::Failed(FailureKind::Network));
        }
        self.get_text(url, base.as_str()).await
    }

    async fn get_text(&self, url: &str, base: &str) -> std::result::Result<String, FetchError> {
        let response = self
            .client
            .get(url)
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .send()
            .await
            .map_err(|error| {
                let message = error.to_string().to_ascii_lowercase();
                if base.starts_with("https://") && looks_like_tls(&message) {
                    FetchError::Failed(FailureKind::Tls)
                } else {
                    FetchError::Failed(FailureKind::Network)
                }
            })?;
        let status = response.status();
        if status.as_u16() == 429 {
            return Err(FetchError::Throttled);
        }
        if status.as_u16() == 503 {
            let asked = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .is_some();
            return Err(if asked {
                FetchError::Throttled
            } else {
                FetchError::Failed(FailureKind::Server)
            });
        }
        if !status.is_success() {
            return Err(if status.is_server_error() {
                FetchError::Failed(FailureKind::Server)
            } else {
                FetchError::Failed(FailureKind::Network)
            });
        }
        if response
            .content_length()
            .is_some_and(|length| length as usize > MAX_PAGE_BYTES)
        {
            return Err(FetchError::Failed(FailureKind::Network));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| FetchError::Failed(FailureKind::Network))?;
        if bytes.len() > MAX_PAGE_BYTES {
            return Err(FetchError::Failed(FailureKind::Network));
        }
        String::from_utf8(bytes.to_vec()).map_err(|_| FetchError::Failed(FailureKind::Network))
    }

    /// Fetch the additive registry in the background. It can only add bases;
    /// a failure is recorded for diagnostics and never reaches a search.
    fn maybe_refresh_discovery(&self) {
        let Some(url) = self.discovery.url.clone() else {
            return;
        };
        {
            let Ok(mut state) = self.discovery.state.lock() else {
                return;
            };
            if state.refreshing {
                return;
            }
            if let Some(fetched_at) = state.fetched_at {
                let ttl = if state.last_error.is_some() {
                    DISCOVERY_RETRY
                } else {
                    DISCOVERY_TTL
                };
                if Instant::now().duration_since(fetched_at) < ttl {
                    return;
                }
            }
            state.refreshing = true;
        }
        let client = self.client.clone();
        let selector = Arc::clone(&self.selector);
        let discovery = Arc::clone(&self.discovery);
        tokio::spawn(async move {
            let result = fetch_registry(&client, &url).await;
            if let Ok(bases) = &result
                && let Ok(mut selector) = selector.lock()
            {
                selector.add_bases(bases.clone());
            }
            if let Ok(mut state) = discovery.state.lock() {
                state.fetched_at = Some(Instant::now());
                state.refreshing = false;
                state.last_error = result.err();
            }
        });
    }
}

#[derive(Debug, Clone, Copy)]
enum FetchError {
    Throttled,
    Failed(FailureKind),
}

/// A resolved, queueable row, or `None` when the detail page cannot become a
/// torrent the queue understands.
fn result_from(row: &SearchRow, detail: &Detail, base: &str) -> Option<LibgenResult> {
    // The queue's torrent path accepts a 40-hex v1 hash. A v2-only page is
    // parsed and kept in `Detail`, but never offered as a row that would fail
    // at the queue.
    let hash = detail.info_hash.clone();
    if hash.len() != 40 {
        return None;
    }
    let lower = hash.to_ascii_lowercase();
    let trackers = detail.trackers.clone();
    let built = magnet(&hash, &row.title, &trackers);
    let cache = format!("{TORRENT_BASE}/torrent/{lower}.torrent");
    let source = host_of(base).unwrap_or_else(|| base.to_owned());
    let size_text = detail
        .size_text
        .clone()
        .or_else(|| row.size_text.clone())
        .unwrap_or_default();
    Some(LibgenResult {
        md5: format!("torrent:{lower}"),
        title: if detail.title.is_empty() {
            row.title.clone()
        } else {
            detail.title.clone()
        },
        authors: if detail.authors.is_empty() {
            row.authors.clone()
        } else {
            detail.authors.clone()
        },
        publisher: None,
        year: detail.year.or(row.year),
        language: detail.language.clone().or_else(|| row.language.clone()),
        pages: None,
        size_bytes: detail.size_bytes.or(row.size_bytes),
        size_text,
        extension: detail
            .format
            .clone()
            .or_else(|| row.format.clone())
            .unwrap_or_else(|| "audio".to_owned()),
        file_id: None,
        cover_url: detail.cover_url.clone().or_else(|| row.cover_url.clone()),
        source,
        mirrors: vec![
            MirrorLink {
                label: "itorrents.net".to_owned(),
                url: cache,
            },
            MirrorLink {
                label: "Magnet (built from the page hash)".to_owned(),
                url: built,
            },
        ],
        media: MediaKind::Torrent,
        duration_seconds: None,
        bitrate_kbps: detail.bitrate_kbps.or(row.bitrate_kbps),
        parts: Vec::new(),
        infohash: Some(hash),
        trackers,
        narrator: detail.narrator.clone().or_else(|| row.narrator.clone()),
    })
}

/// The registry is a plain JSON object; only `audiobookbay.mirrors` matters.
#[derive(Debug, Deserialize)]
struct Registry {
    #[serde(default)]
    audiobookbay: Option<BayRegistry>,
}

#[derive(Debug, Deserialize)]
struct BayRegistry {
    #[serde(default)]
    mirrors: Vec<String>,
}

/// Hosts in a registry document, as HTTPS bases, validated and capped.
pub fn discovered_bases(body: &str) -> Vec<String> {
    let Ok(registry) = serde_json::from_str::<Registry>(body) else {
        return Vec::new();
    };
    let Some(bay) = registry.audiobookbay else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for mirror in bay.mirrors {
        let raw = mirror.trim();
        if raw.is_empty() {
            continue;
        }
        let raw = if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.to_owned()
        } else {
            format!("https://{raw}")
        };
        let Some(base) = normalise_base(&raw) else {
            continue;
        };
        let Some(host) = host_of(&base) else {
            continue;
        };
        if !super::discovery::valid_host(&host) {
            continue;
        }
        if !out.iter().any(|existing| existing == &base) {
            out.push(base);
        }
        if out.len() >= MAX_DISCOVERED {
            break;
        }
    }
    out
}

async fn fetch_registry(
    client: &wreq::Client,
    url: &str,
) -> std::result::Result<Vec<String>, String> {
    let response = client
        .get(url)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "the registry answered HTTP {}",
            response.status().as_u16()
        ));
    }
    let body = response.text().await.map_err(|error| error.to_string())?;
    let bases = discovered_bases(&body);
    if bases.is_empty() {
        return Err("the registry listed no usable AudiobookBay mirror".to_owned());
    }
    Ok(bases)
}

fn empty_page(query: &SearchQuery, base: String) -> SearchPage {
    SearchPage {
        results: Vec::new(),
        page: query.page.max(1),
        per_page: PAGE_SIZE,
        total: 0,
        total_is_exact: true,
        on_page_before_filters: 0,
        rows_returned: 0,
        unsupported_rows: 0,
        filters_applied: false,
        source_mirror: host_of(&base).unwrap_or_default(),
        health: Vec::new(),
        sources: Vec::new(),
    }
}

/// The search URL, with a slash before the query on page one.
///
/// The base is an origin with no trailing slash, so building the first page as
/// `{base}?s=` produces a request target with no path. nginx answers that with
/// `400 Bad Request` while a browser and curl quietly normalise it, so the
/// page never arrives. A target always begins with `/`.
fn search_url(base: &str, term: &str, page: u32) -> String {
    let path = if page <= 1 {
        "/".to_owned()
    } else {
        format!("/page/{page}/")
    };
    format!("{base}{path}?s={}&tt=1", page::encode_component(term, true))
}

fn looks_like_tls(message: &str) -> bool {
    message.contains("certificate")
        || message.contains("tls")
        || message.contains("ssl")
        || message.contains("handshake")
}

static SHARED: OnceLock<AudiobookBayProvider> = OnceLock::new();

/// Install the one process-wide provider the audio fan-out consults. The first
/// caller wins; a second install is refused rather than swapping state under a
/// running search.
pub fn install_shared(provider: AudiobookBayProvider) -> bool {
    SHARED.set(provider).is_ok()
}

/// The installed provider, if any. Tests can install one that points at a fake
/// server; production installs the compiled list.
pub fn shared() -> Option<&'static AudiobookBayProvider> {
    SHARED.get()
}

/// The shell's connectivity hook: reset the shared provider's cooldowns when
/// the device changes network, if a provider is installed.
pub fn network_changed() -> bool {
    let Some(provider) = SHARED.get() else {
        return false;
    };
    provider.network_changed();
    true
}

/// The production install point. `Api` has no injection slot for this source
/// in this ticket's file scope, so the production acquisition client installs
/// the shared provider. Constructing a Libgen provider with explicit mirrors
/// (the test form) deliberately does not.
pub fn install_production() -> bool {
    match AudiobookBayProvider::new() {
        Ok(provider) => install_shared(provider),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The live site answers `400 Bad Request` when the page-one URL has no
    /// path (`https://audiobookbay.lu?s=dune`), because the request target
    /// starts with `?` instead of `/`. Every other test serves the stub from a
    /// path that already has one, so only this guards the real URL.
    #[test]
    fn the_search_url_always_starts_its_path_with_a_slash() {
        assert_eq!(
            search_url("https://audiobookbay.lu", "dune", 1),
            "https://audiobookbay.lu/?s=dune&tt=1"
        );
        assert_eq!(
            search_url("http://audiobookbay.is", "ready player one", 2),
            "http://audiobookbay.is/page/2/?s=ready+player+one&tt=1"
        );
    }
}
