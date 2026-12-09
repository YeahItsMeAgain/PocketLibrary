//! Libgen acquisition: search over the live LG+ mirrors.
//!
//! The provider is deliberately separate from the catalog: it never writes to
//! SQLite, and the UI reaches it through the same command API as everything
//! else. The download queue lives in `crate::download`; this module only
//! resolves search results.

pub(crate) mod archive;
mod audio_cover;
pub(crate) mod audio_quality;
pub mod audiobookbay;
mod cover;
mod discovery;
pub(crate) mod ipaudio;
mod links;
mod mirror;
pub(crate) mod motw;
mod open_library;
mod parse;
mod rank;
pub(crate) mod torrent;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use wreq::header::{ETAG, IF_NONE_MATCH};

use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};
pub use archive::ArchiveProvider;
pub use cover::{CoverCache, CoverSize, ResultCover};
pub use discovery::{SLUM_STATUS_URL, SourceDiscovery, now_unix, parse_slum};
pub use discovery::{SourceDomainView, SourceGroup, SourceState, SourceStatus};
pub use ipaudio::IpaudioProvider;
pub use mirror::MirrorHealth;
use mirror::{BOOTSTRAP_MIRRORS, HealthRegistry, Mirror, order_mirrors};
pub use motw::MotwProvider;
use open_library::OpenLibraryIndex;
pub use parse::{AudioPart, LibgenResult, MediaFilter, MediaKind, MirrorLink, SearchQuery};
use parse::{ParseOutcome, parse_search_page, search_url};
pub(crate) use rank::{page_answers_query, rank_results};
pub use torrent::TorrentProvider;

/// Libgen always serves 25 rows per page; `res` is ignored.
pub const PAGE_SIZE: u32 = 25;

/// The emulated browser every mirror client presents: Chrome 136 on
/// Windows, via wreq-util's built-in profile/platform emulation.
///
/// The profile's default platform is macOS, and Libgen's front answers
/// that exact User-Agent with nginx's default welcome page instead of the
/// results table (verified live 2026-12-09: the Windows platform of the
/// same profile returns the real page). Selecting the platform in the
/// emulation keeps the UA, client hints, TLS and HTTP/2 fingerprints
/// consistent with each other.
pub(crate) fn browser_emulation() -> wreq_util::Emulation {
    wreq_util::Emulation::builder()
        .profile(wreq_util::Profile::Chrome136)
        .platform(wreq_util::Platform::Windows)
        .build()
}

/// One page of search results after client-side filtering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub results: Vec<LibgenResult>,
    pub page: u32,
    pub per_page: u32,
    /// The mirror's own count for the whole query, before client filters.
    pub total: u64,
    /// False when the badge was missing and `total` is only a lower bound.
    pub total_is_exact: bool,
    /// Rows the mirror returned on this page before filters.
    pub on_page_before_filters: usize,
    /// File rows the mirror returned on this page before unsupported formats
    /// were removed.
    pub rows_returned: usize,
    /// Rows removed because the file is not EPUB or PDF.
    pub unsupported_rows: usize,
    /// True when language/format/year removed at least one row.
    pub filters_applied: bool,
    /// Host that answered, e.g. `libgen.li`.
    pub source_mirror: String,
    /// Per-device health for the compiled and discovered mirrors (for
    /// diagnostics).
    pub health: Vec<MirrorHealth>,
    /// What each selected catalogue did for this page. Empty for the
    /// Libgen-only command; the merged catalog fills it in.
    #[serde(default)]
    pub sources: Vec<SourceReport>,
}

/// One catalogue's answer in a merged search page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceReport {
    /// Stable provider id, e.g. `libgen` or `motw`.
    pub id: String,
    /// Human label for attribution.
    pub label: String,
    pub state: SourceReportState,
    /// Rows the provider produced on this page before the client filters.
    pub count: usize,
    /// Calm, stable reason when `state` is `failed`.
    pub error: Option<String>,
    /// Fields this source cannot express in its own request. `year`,
    /// `language` and `format` are then filtered on the returned page;
    /// `audiobooks` or `books` means the catalogue simply has none of that
    /// kind. Empty when the source can use everything the query asked for.
    #[serde(default)]
    pub ignored: Vec<String>,
}

/// What one provider cannot put into its own search request.
///
/// The UI names these beside the source's status instead of pretending the
/// filter was sent. Only fields the query actually uses are listed, so a
/// notice never mentions an empty control.
pub fn ignored_fields(provider: &str, query: &SearchQuery) -> Vec<String> {
    let mut ignored: Vec<String> = Vec::new();
    let year = query.year_from.is_some() || query.year_to.is_some();
    let language = !query.language.trim().is_empty();
    let format = query.format.trim().to_ascii_lowercase();
    let non_audio_format = !format.is_empty() && format != "audio";
    match provider {
        // The archive can filter by language and date in its own query, but
        // this route only returns audio, so an EPUB/PDF filter is irrelevant.
        "archive" => {
            if non_audio_format {
                ignored.push("format".to_owned());
            }
        }
        // WordPress search takes one term and no date/language facets.
        "ipaudio" => {
            if year {
                ignored.push("year".to_owned());
            }
            if language {
                ignored.push("language".to_owned());
            }
            if non_audio_format {
                ignored.push("format".to_owned());
            }
        }
        // The site's search takes one term and a torrent flag, nothing else, and
        // every result it returns is already an audiobook.
        "audiobookbay" => {
            if year {
                ignored.push("year".to_owned());
            }
            if language {
                ignored.push("language".to_owned());
            }
            if non_audio_format {
                ignored.push("format".to_owned());
            }
        }
        // Libgen and Memory of the World are book catalogues. Neither has a
        // server-side language/format/year filter, and neither has audiobooks.
        _ => {
            if year {
                ignored.push("year".to_owned());
            }
            if language {
                ignored.push("language".to_owned());
            }
            if !format.is_empty() {
                ignored.push("format".to_owned());
            }
            if query.wants_audio() {
                ignored.push("audiobooks".to_owned());
            }
        }
    }
    ignored
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceReportState {
    Ok,
    Failed,
    Skipped,
}

/// The opening seconds of one audio row, fetched as a bounded byte range.
///
/// `Ready` carries the bytes as a data URL so the WebView never fetches a
/// provider itself. A preview is held in memory only; it never lands as a book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AudioPreview {
    Ready {
        data_url: String,
        mime_type: String,
        /// Playback window the bytes were cut for, in seconds.
        seconds: u32,
    },
    Unavailable {
        reason: String,
    },
}

/// A Libgen search client with mirror failover and a local health registry.
pub struct LibgenProvider {
    client: wreq::Client,
    /// The compiled fallback list. Discovery only ever adds to this.
    bootstrap: Vec<Mirror>,
    /// The relevance index that turns a title into a work's ISBNs. `None` in
    /// tests that speak only to a fake mirror, so nothing reaches the public
    /// internet.
    index: Option<OpenLibraryIndex>,
    registry: Mutex<HealthRegistry>,
    discovery: Arc<Mutex<SourceDiscovery>>,
    discovery_refreshing: Arc<AtomicBool>,
    slum_url: String,
    use_slum: bool,
    /// Recently absent covers, so a reopen does not cycle every mirror.
    /// Deliberately separate from `registry`: cover failures never affect
    /// search ordering.
    cover_misses: Mutex<HashMap<String, Instant>>,
    cover_miss_ttl: Duration,
}

impl LibgenProvider {
    /// Production provider: five compiled mirrors, Chrome TLS/browser
    /// impersonation, SLUM as a background hint.
    pub fn new() -> Result<Self> {
        let mut provider = Self::build(
            BOOTSTRAP_MIRRORS
                .iter()
                .map(|base| Mirror::new(*base))
                .collect(),
            true,
        )?;
        provider.index = Some(OpenLibraryIndex::new()?);
        Ok(provider)
    }

    /// Test/development provider with explicit mirror bases and no SLUM.
    pub fn with_mirrors(bases: Vec<String>) -> Result<Self> {
        if bases.is_empty() {
            return Err(Error::AllMirrorsFailed { attempts: 0 });
        }
        Self::build(bases.into_iter().map(Mirror::new).collect(), false)
    }

    fn build(mirrors: Vec<Mirror>, use_slum: bool) -> Result<Self> {
        let client = wreq::Client::builder()
            .emulation(browser_emulation())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (acquisition_client): {error}");
                Error::Offline
            })?;
        Ok(Self {
            client,
            bootstrap: mirrors,
            index: None,
            registry: Mutex::new(HealthRegistry::new()),
            discovery: Arc::new(Mutex::new(SourceDiscovery::default())),
            discovery_refreshing: Arc::new(AtomicBool::new(false)),
            slum_url: SLUM_STATUS_URL.to_owned(),
            use_slum,
            cover_misses: Mutex::new(HashMap::new()),
            cover_miss_ttl: cover::MISSING_TTL,
        })
    }

    /// Persist the last good snapshot beside the library database.
    pub fn with_discovery_cache(self, path: impl Into<PathBuf>) -> Self {
        if let Ok(mut discovery) = self.discovery.lock() {
            *discovery = SourceDiscovery::with_cache_path(path);
        }
        self
    }

    /// Point the SLUM hint at another URL. Used by tests; production never
    /// needs this.
    pub fn with_slum_url(mut self, url: impl Into<String>) -> Self {
        self.slum_url = url.into();
        self.use_slum = true;
        self
    }

    /// Point the relevance index at another base. Used by tests; a provider
    /// built with `with_mirrors` has no index until this is called.
    pub fn with_open_library_base(mut self, base: impl Into<String>) -> Result<Self> {
        self.index = Some(OpenLibraryIndex::with_base(base)?);
        Ok(self)
    }

    /// Search one page. A title or author is resolved through Open Library
    /// first, so the page carries that work's editions rather than every file
    /// that repeats the words. Any index failure falls back to the mirror's
    /// own text search.
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        query.validate()?;
        self.maybe_refresh_slum();
        let mut page = self.search_indexed_or_text(query).await?;
        rank_results(&mut page.results, query);
        Ok(page)
    }

    async fn search_indexed_or_text(&self, query: &SearchQuery) -> Result<SearchPage> {
        if let Some(isbns) = self.index_isbns(query).await {
            let indexed = SearchQuery {
                isbn: isbns.join("|"),
                page: query.page,
                language: query.language.clone(),
                format: query.format.clone(),
                media: query.media,
                year_from: query.year_from,
                year_to: query.year_to,
                ..SearchQuery::default()
            };
            match self.search_mirrors(&indexed).await {
                Ok(page) if page_answers_query(&page.results, query) => return Ok(page),
                // Open Library knows the work but this batch has no files for
                // it, the client filters emptied it, or its rows answer a
                // different title (a translation whose Libgen edition carries
                // these ISBNs, say): the text search is still a useful answer.
                // The mirror's badge total alone proves none of that row is
                // the book the user named.
                Ok(_) | Err(_) => {}
            }
        }
        self.search_mirrors(query).await
    }

    /// The ISBNs of the work the user named, if the index is enabled and the
    /// query is a text search rather than an md5/ISBN/publisher lookup.
    async fn index_isbns(&self, query: &SearchQuery) -> Option<Vec<String>> {
        let index = self.index.as_ref()?;
        if !query.wants_books() {
            return None;
        }
        if !query.md5.trim().is_empty()
            || !query.isbn.trim().is_empty()
            || !query.publisher.trim().is_empty()
        {
            return None;
        }
        if query.title.trim().is_empty() && query.query.trim().is_empty() {
            return None;
        }
        let isbns = index
            .isbns(query.title.trim(), query.author.trim(), query.query.trim())
            .await;
        (!isbns.is_empty()).then_some(isbns)
    }

    /// Search one page across the mirrors in health order.
    async fn search_mirrors(&self, query: &SearchQuery) -> Result<SearchPage> {
        let candidates = self.candidate_mirrors();
        let ordered = {
            let registry = self.registry.lock().map_err(|_| Error::LockPoisoned)?;
            let ranks = self
                .discovery
                .lock()
                .map(|discovery| discovery.ranks())
                .unwrap_or_default();
            order_mirrors(&candidates, &registry, &ranks)
        };

        let mut attempts = 0usize;
        let mut offline_attempts = 0usize;
        let mut last_format_error: Option<String> = None;

        for mirror in ordered {
            attempts += 1;
            match self.fetch_page(&mirror, query).await {
                Ok(html) => match parse_search_page(&html, &mirror.base, &candidates) {
                    ParseOutcome::Page(parsed) => {
                        self.record_success(&mirror)?;
                        let on_page_before_filters = parsed.results.len();
                        let mut results: Vec<_> = parsed
                            .results
                            .into_iter()
                            .filter(|result| query.matches_filters(result))
                            .collect();
                        rank_results(&mut results, query);
                        let filters_applied =
                            query.has_client_filters() && results.len() != on_page_before_filters;
                        return Ok(SearchPage {
                            results,
                            page: query.page,
                            per_page: PAGE_SIZE,
                            total: parsed.total,
                            total_is_exact: parsed.total_is_exact,
                            on_page_before_filters,
                            rows_returned: parsed.rows_returned,
                            unsupported_rows: parsed.unsupported_rows,
                            filters_applied,
                            source_mirror: mirror.host.clone(),
                            health: self.health_snapshot(&candidates)?,
                            sources: Vec::new(),
                        });
                    }
                    ParseOutcome::Empty => {
                        // A valid zero-result page is a success, not a broken
                        // mirror. Do not cycle the other four hosts.
                        self.record_success(&mirror)?;
                        return Ok(SearchPage {
                            results: Vec::new(),
                            page: query.page,
                            per_page: PAGE_SIZE,
                            total: 0,
                            total_is_exact: true,
                            on_page_before_filters: 0,
                            rows_returned: 0,
                            unsupported_rows: 0,
                            filters_applied: false,
                            source_mirror: mirror.host.clone(),
                            health: self.health_snapshot(&candidates)?,
                            sources: Vec::new(),
                        });
                    }
                    ParseOutcome::Challenge => {
                        self.record_failure(&mirror)?;
                    }
                    ParseOutcome::Unrecognised => {
                        self.record_failure(&mirror)?;
                        last_format_error = Some(mirror.host.clone());
                    }
                },
                Err(FetchError::Offline) => {
                    offline_attempts += 1;
                    self.record_failure(&mirror)?;
                }
                Err(FetchError::Status(status)) => {
                    eprintln!(
                        "pocketlibrary: Libgen mirror {} answered {status}",
                        mirror.host
                    );
                    self.record_failure(&mirror)?;
                }
            }
        }

        if attempts > 0 && offline_attempts == attempts {
            return Err(Error::Offline);
        }
        if let Some(mirror) = last_format_error {
            return Err(Error::MirrorFormatChanged { mirror });
        }
        Err(Error::AllMirrorsFailed { attempts })
    }

    /// The read-only discovery view for diagnostics and Settings.
    pub fn source_status(&self) -> SourceStatus {
        self.discovery
            .lock()
            .map(|discovery| discovery.status(now_unix()))
            .unwrap_or_else(|_| SourceStatus {
                stale: true,
                last_error: Some("discovery state is unavailable".to_owned()),
                ..SourceStatus::default()
            })
    }

    /// Probe `status.json` now. This is the explicit Settings action, so it
    /// bypasses the TTL; `search()` uses [`Self::maybe_refresh_slum`] instead.
    /// This is best-effort: a hint must never fail a search, so a SLUM outage
    /// is swallowed and only recorded for diagnostics.
    pub async fn refresh_sources(&self) -> SourceStatus {
        if !self.use_slum {
            return self.source_status();
        }
        if self.discovery_refreshing.swap(true, Ordering::SeqCst) {
            return self.source_status();
        }
        let etag = self
            .discovery
            .lock()
            .ok()
            .and_then(|discovery| discovery.etag().map(str::to_owned));
        refresh_slum(&self.client, &self.slum_url, &self.discovery, etag).await;
        self.discovery_refreshing.store(false, Ordering::SeqCst);
        self.source_status()
    }

    /// Compatibility shim for the original background-health API.
    pub async fn refresh_health_hint(&self) {
        let _ = self.refresh_sources().await;
    }

    fn maybe_refresh_slum(&self) {
        if !self.use_slum {
            return;
        }
        let stale = self
            .discovery
            .lock()
            .map(|discovery| !discovery.is_fresh(now_unix()))
            .unwrap_or(true);
        if !stale {
            return;
        }
        if self.discovery_refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let etag = self
            .discovery
            .lock()
            .ok()
            .and_then(|discovery| discovery.etag().map(str::to_owned));
        let client = self.client.clone();
        let url = self.slum_url.clone();
        let discovery = Arc::clone(&self.discovery);
        let refreshing = Arc::clone(&self.discovery_refreshing);
        // Non-blocking: this search proceeds on the compiled/discovered order.
        tokio::spawn(async move {
            refresh_slum(&client, &url, &discovery, etag).await;
            refreshing.store(false, Ordering::SeqCst);
        });
    }

    /// The compiled list plus any adoptable domains from the last snapshot.
    /// Dedupe is by host, so a discovered alias of a compiled host is ignored.
    fn candidate_mirrors(&self) -> Vec<Mirror> {
        let mut mirrors = self.bootstrap.clone();
        if !self.use_slum {
            return mirrors;
        }
        let Ok(discovery) = self.discovery.lock() else {
            return mirrors;
        };
        for base in discovery.adopted_libgen() {
            let mirror = Mirror::new(base);
            if !mirrors
                .iter()
                .any(|existing| existing.host.eq_ignore_ascii_case(&mirror.host))
            {
                mirrors.push(mirror);
            }
        }
        mirrors
    }

    async fn fetch_page(
        &self,
        mirror: &Mirror,
        query: &SearchQuery,
    ) -> std::result::Result<String, FetchError> {
        let url = search_url(&mirror.base, query);
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|_| FetchError::Offline)?;
        let status = response.status();
        if !status.is_success() {
            return Err(FetchError::Status(status.as_u16()));
        }
        let html = response.text().await.map_err(|_| FetchError::Offline)?;
        Ok(html)
    }

    fn record_success(&self, mirror: &Mirror) -> Result<()> {
        self.registry
            .lock()
            .map_err(|_| Error::LockPoisoned)?
            .record_success(&mirror.host);
        Ok(())
    }

    fn record_failure(&self, mirror: &Mirror) -> Result<()> {
        self.registry
            .lock()
            .map_err(|_| Error::LockPoisoned)?
            .record_failure(&mirror.host);
        Ok(())
    }

    fn health_snapshot(&self, mirrors: &[Mirror]) -> Result<Vec<MirrorHealth>> {
        let registry = self.registry.lock().map_err(|_| Error::LockPoisoned)?;
        Ok(registry.snapshot(mirrors))
    }
}

enum FetchError {
    Offline,
    Status(u16),
}

async fn refresh_slum(
    client: &wreq::Client,
    url: &str,
    discovery: &Arc<Mutex<SourceDiscovery>>,
    etag: Option<String>,
) {
    let mut request = client.get(url).timeout(Duration::from_secs(8));
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("SLUM is unreachable ({error})");
            if let Ok(mut discovery) = discovery.lock() {
                discovery.record_error(message.clone());
            }
            log_event(
                Level::Warn,
                "sources",
                &format!("{message}; keeping the compiled and cached domain list"),
            );
            return;
        }
    };
    if response.status() == wreq::StatusCode::NOT_MODIFIED {
        if let Ok(mut discovery) = discovery.lock() {
            discovery.touch(now_unix());
        }
        return;
    }
    if !response.status().is_success() {
        let message = format!("SLUM answered HTTP {}", response.status().as_u16());
        if let Ok(mut discovery) = discovery.lock() {
            discovery.record_error(message.clone());
        }
        log_event(
            Level::Warn,
            "sources",
            &format!("{message}; keeping the compiled and cached domain list"),
        );
        return;
    }
    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = match response.text().await {
        Ok(body) => body,
        Err(error) => {
            let message = format!("SLUM response was unreadable ({error})");
            if let Ok(mut discovery) = discovery.lock() {
                discovery.record_error(message.clone());
            }
            log_event(Level::Warn, "sources", &message);
            return;
        }
    };
    let snapshot = match parse_slum(&body) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let message = format!("SLUM snapshot changed shape: {error}");
            if let Ok(mut discovery) = discovery.lock() {
                discovery.record_error(message.clone());
            }
            log_event(
                Level::Warn,
                "sources",
                &format!("{message}; keeping the previous list"),
            );
            return;
        }
    };
    let generated_at = snapshot.generated_at.clone().unwrap_or_default();
    if let Ok(mut discovery) = discovery.lock() {
        let summary = discovery.store(snapshot, etag, now_unix());
        log_event(
            Level::Info,
            "sources",
            &format!(
                "SLUM {generated_at}: {} libgen domains, {} adopted ({} new), {} protected, {} down",
                summary.total, summary.adopted, summary.added, summary.protected, summary.down
            ),
        );
    }
}

#[cfg(test)]
mod discovery_integration_tests {
    use super::*;

    #[test]
    fn constructing_a_libgen_provider_does_not_install_audiobookbay() {
        // Installing the shared audio provider belongs to `Api::open`; a
        // Libgen constructor must stay free of that side effect.
        assert!(audiobookbay::shared().is_none());
        let _ = LibgenProvider::new().expect("provider");
        assert!(audiobookbay::shared().is_none());
        let _ = LibgenProvider::with_mirrors(vec!["http://127.0.0.1:1".into()]).expect("provider");
        assert!(audiobookbay::shared().is_none());
    }

    fn provider_with_snapshot(body: &str) -> LibgenProvider {
        let provider = LibgenProvider::new().expect("provider");
        let snapshot = parse_slum(body).expect("snapshot");
        provider
            .discovery
            .lock()
            .expect("discovery")
            .store(snapshot, None, now_unix());
        provider
    }

    #[test]
    fn an_unprotected_discovered_domain_is_added_once() {
        let body = r#"{
          "generated_at": "2026-11-28T00:00:00Z",
          "sites": [{"id": "libgen", "domains": [
            {"url": "https://libgen.bz", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://libgen.example", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://libgen.example/", "status": "UP", "last_check": {"timestamp": "t", "body_contains_pass": true}},
            {"url": "https://protected.example", "status": "PROTECTED", "last_check": {"timestamp": "t", "protection_type": "Cloudflare"}}
          ]}]
        }"#;
        let provider = provider_with_snapshot(body);
        let hosts: Vec<String> = provider
            .candidate_mirrors()
            .into_iter()
            .map(|mirror| mirror.host)
            .collect();
        assert_eq!(
            hosts
                .iter()
                .filter(|host| *host == "libgen.example")
                .count(),
            1
        );
        assert!(!hosts.iter().any(|host| host == "protected.example"));
        // The compiled five are always present; discovery only appends.
        for bootstrap in BOOTSTRAP_MIRRORS {
            let host = Mirror::new(bootstrap).host;
            assert!(hosts.contains(&host));
        }
    }

    #[test]
    fn a_parse_failure_leaves_the_compiled_list_untouched() {
        let body = r#"{"generated_at":"2026-11-28T00:00:00Z","sites":[{"id":"libgen","domains":[
          {"url":"https://libgen.extra","status":"UP","last_check":{"timestamp":"t","body_contains_pass":true}}
        ]}]}"#;
        let provider = provider_with_snapshot(body);
        assert_eq!(
            provider.candidate_mirrors().len(),
            BOOTSTRAP_MIRRORS.len() + 1
        );
        // A later bad parse is rejected before it can clear the candidates.
        assert!(parse_slum("{\"sites\":[]}").is_err());
        provider
            .discovery
            .lock()
            .expect("discovery")
            .record_error("SLUM snapshot changed shape");
        assert_eq!(
            provider.candidate_mirrors().len(),
            BOOTSTRAP_MIRRORS.len() + 1
        );
        assert!(provider.source_status().last_error.is_some());
    }

    #[test]
    fn ignored_fields_only_name_what_the_query_uses() {
        let empty = SearchQuery::default();
        assert!(ignored_fields("libgen", &empty).is_empty());
        assert!(ignored_fields("archive", &empty).is_empty());
        assert!(ignored_fields("ipaudio", &empty).is_empty());

        let narrowed = SearchQuery {
            title: "Dune".into(),
            year_from: Some(1960),
            language: "English".into(),
            format: "epub".into(),
            ..SearchQuery::default()
        };
        assert_eq!(
            ignored_fields("libgen", &narrowed),
            vec!["year", "language", "format"]
        );
        assert_eq!(
            ignored_fields("motw", &narrowed),
            vec!["year", "language", "format"]
        );
        // The archive can take the year range and language; it is audio-only,
        // so only the EPUB filter cannot apply.
        assert_eq!(ignored_fields("archive", &narrowed), vec!["format"]);
        assert_eq!(
            ignored_fields("ipaudio", &narrowed),
            vec!["year", "language", "format"]
        );
    }

    #[test]
    fn a_both_search_says_the_book_catalogues_have_no_audiobooks() {
        let both = SearchQuery {
            title: "Dune".into(),
            media: MediaFilter::Both,
            ..SearchQuery::default()
        };
        assert_eq!(ignored_fields("libgen", &both), vec!["audiobooks"]);
        assert_eq!(ignored_fields("motw", &both), vec!["audiobooks"]);
        assert!(ignored_fields("archive", &both).is_empty());
        assert!(ignored_fields("ipaudio", &both).is_empty());
    }
}
