//! Memory of the World: a curated Calibre catalogue behind a JSON API.
//!
//! `library.memoryoftheworld.org` publishes `GET /search/<field>/<term>` and
//! direct `/files/<librarian>/…` book URLs. The host's `robots.txt` is
//! `Disallow: /`, so this module is deliberately a *user-initiated* provider:
//! one search per user action, no catalogue walk, no prefetch, no background
//! polling. The measured endpoints and response shapes are in
//! `.scratch/motw/api.md`.
//!
//! Design rules:
//!
//! * Search pages are cached for [`CACHE_TTL`] and the provider never re-asks
//!   for the same term on a trivial repeat (page turn, reopening a sheet).
//! * Requests are sequential with a small gap; covers use their own gate so an
//!   opened jacket cannot delay the next search.
//! * A failure is typed, short-lived and never fatal to a Libgen search: the
//!   caller merges whatever answered and reports the rest.
//! * The User-Agent is honest. The host refuses the literal `Mozilla/5.0`
//!   shape, but it accepts `PocketLibrary/<version> (+url)`; no impersonation
//!   is needed.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use url::Url;
use wreq::header::{ACCEPT, USER_AGENT};

use crate::cover::gate;
use crate::error::{Error, Result};

use super::SearchPage;
use super::cover::{CoverSize, ResultCover};
use super::parse::{LibgenResult, MirrorLink, SearchQuery};
use super::rank_results;

/// The production host. The provider takes a base so tests use a fake server.
pub const MOTW_BASE: &str = "https://library.memoryoftheworld.org";
/// Stable provider id used in source reports and settings.
pub const PROVIDER_ID: &str = "motw";
/// Human label for attribution.
pub const PROVIDER_LABEL: &str = "Memory of the World";
/// Rows requested per page; matches Libgen's page size so pagers line up.
pub const PAGE_SIZE: u32 = 25;
/// A successful search page is reused for this long.
pub const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
/// A failure is not retried for this long, so keystrokes do not hammer a dead
/// host. It is short enough that a later search still recovers.
pub const FAILURE_COOLDOWN: Duration = Duration::from_secs(30);
/// Minimum gap between outbound MOTW requests.
pub const REQUEST_GAP: Duration = Duration::from_millis(250);
/// How long a search may take before the provider gives up and lets the page
/// return with a source report. Kept below Libgen's own worst case so a dead
/// second catalogue never holds the first one hostage.
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(6);
/// How many search pages the session cache keeps.
const CACHE_MAX: usize = 32;
/// How many cover previews the session cache keeps.
const COVER_CACHE_MAX: usize = 64;
const COVER_CACHE_TTL: Duration = Duration::from_secs(60 * 60);
/// The host's covers are well under this; the gate's own ceiling is 2 MiB.
const COVER_MAX_BYTES: u64 = 2 * 1024 * 1024;

/// One search client. Cheap enough to live beside `LibgenProvider` in `Api`.
pub struct MotwProvider {
    client: wreq::Client,
    base: String,
    host: String,
    user_agent: String,
    search_gate: tokio::sync::Mutex<Instant>,
    cover_gate: tokio::sync::Mutex<Instant>,
    cache: Mutex<HashMap<String, (Instant, SearchPage)>>,
    cooldown: Mutex<Option<(Instant, Failure)>>,
    cover_cache: Mutex<HashMap<String, (Instant, ResultCover)>>,
}

impl MotwProvider {
    /// Production provider: the real host, an honest UA and no request until a
    /// user searches with the source enabled.
    pub fn new() -> Result<Self> {
        Self::with_base(MOTW_BASE)
    }

    /// A provider pointed at another base. Integration tests use a local fake.
    pub fn with_base(base: impl Into<String>) -> Result<Self> {
        let base = base.into().trim_end_matches('/').to_owned();
        let parsed = Url::parse(&base).map_err(|_| Error::MotwUnavailable {
            message: "the source base URL is invalid".to_owned(),
        })?;
        let host = parsed[url::Position::BeforeHost..url::Position::AfterPort].to_owned();
        let client = wreq::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (motw_client): {error}");
                Error::Offline
            })?;
        Ok(Self {
            client,
            base,
            host,
            user_agent: format!(
                "PocketLibrary/{} (+https://github.com/YeahItsMeAgain/PocketLibrary)",
                env!("CARGO_PKG_VERSION")
            ),
            search_gate: tokio::sync::Mutex::new(Instant::now() - REQUEST_GAP),
            cover_gate: tokio::sync::Mutex::new(Instant::now() - REQUEST_GAP),
            cache: Mutex::new(HashMap::new()),
            cooldown: Mutex::new(None),
            cover_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Override the identifying UA. Tests keep the production string; this is
    /// only here so a future probe can assert what was sent.
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// The configured host, e.g. `library.memoryoftheworld.org`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Search one page. The source has no combined free-text field, so a
    /// general query goes to `all`; a title or author search uses the narrower
    /// field and the query's own filters still apply afterwards.
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        let (field, term) = search_terms(query)?;
        let page = query.page.max(1);
        let key = format!("{}\u{0}{term}\u{0}{page}", field.as_str());

        let raw = match self.cached_page(&key) {
            Some(cached) => cached,
            None => {
                if let Some(failure) = self.cached_failure() {
                    return Err(failure.into_error());
                }
                match self.fetch_page(field, &term, page).await {
                    Ok(raw) => {
                        // Cache the unfiltered page: client filters are a UI
                        // concern, and reusing a filtered page for a different
                        // filter would be wrong.
                        self.store_page(key, &raw);
                        raw
                    }
                    Err((failure, error)) => {
                        self.store_failure(failure);
                        return Err(error);
                    }
                }
            }
        };

        let mut page_data = raw;
        let before = page_data.results.len();
        // The host has one field per request. When a title search also carries
        // an author, apply that half here so a same-titled book by someone else
        // does not sneak in.
        let author_filter = (!matches!(field, SearchField::Author)
            && !query.author.trim().is_empty())
        .then(|| query.author.trim().to_ascii_lowercase());
        page_data.results.retain(|result| {
            query.matches_filters(result)
                && author_filter.as_deref().is_none_or(|wanted| {
                    result
                        .authors
                        .iter()
                        .any(|author| author.to_ascii_lowercase().contains(wanted))
                })
        });
        page_data.filters_applied = before != page_data.results.len();
        page_data.on_page_before_filters = before;
        rank_results(&mut page_data.results, query);
        Ok(page_data)
    }

    /// True for a key produced by this provider (`motw:<uuid>:<format>`).
    pub fn is_result_key(key: &str) -> bool {
        key.starts_with("motw:")
    }

    /// Resolve one result's jacket. Only a URL on the configured host under
    /// `/files/` is fetched; anything else answers `none`, because the WebView
    /// supplies this value.
    pub async fn cover(&self, key: &str, cover_url: Option<&str>, size: CoverSize) -> ResultCover {
        if !Self::is_result_key(key) {
            return ResultCover::None;
        }
        let Some(url) = cover_url.and_then(|url| self.trusted_cover_url(url)) else {
            return ResultCover::None;
        };
        let cache_key = format!("{key}\u{0}{}", size_label(size));
        if let Some(cached) = self.cached_cover(&cache_key) {
            return cached;
        }

        let answer = self.fetch_cover(&url, size).await;
        self.store_cover(cache_key, &answer);
        answer
    }

    fn trusted_cover_url(&self, raw: &str) -> Option<String> {
        let url = Url::parse(raw).ok()?;
        let base = Url::parse(&self.base).ok()?;
        if url.origin() != base.origin() || !url.path().starts_with("/files/") {
            return None;
        }
        Some(url.to_string())
    }

    async fn fetch_page(&self, field: SearchField, term: &str, page: u32) -> FetchOutcome {
        self.gate(&self.search_gate).await;
        let Some(url) = self.search_url(field, term, page) else {
            return Err((
                Failure::Unavailable,
                Error::MotwUnavailable {
                    message: "the search URL could not be built".to_owned(),
                },
            ));
        };
        let response = match self
            .client
            .get(url)
            .header(USER_AGENT, &self.user_agent)
            .header(ACCEPT, "application/json")
            .timeout(SEARCH_TIMEOUT)
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) => {
                return Err((
                    Failure::Unavailable,
                    Error::MotwUnavailable {
                        message: error.to_string(),
                    },
                ));
            }
        };
        let status = response.status().as_u16();
        if !response.status().is_success() {
            return Err((Failure::Http(status), Error::MotwHttp { status }));
        }
        let body = match response.text().await {
            Ok(body) => body,
            Err(error) => {
                return Err((
                    Failure::Unavailable,
                    Error::MotwUnavailable {
                        message: error.to_string(),
                    },
                ));
            }
        };
        match parse_response(&body, &self.base, &self.host, page) {
            Ok(page) => Ok(page),
            Err(ParseError::Malformed(message)) => {
                Err((Failure::Malformed, Error::MotwFormatChanged { message }))
            }
        }
    }

    async fn fetch_cover(&self, url: &str, size: CoverSize) -> ResultCover {
        self.gate(&self.cover_gate).await;
        let request = self
            .client
            .get(url)
            .header(USER_AGENT, &self.user_agent)
            .header(ACCEPT, "image/*");
        let Ok(response) = request.send().await else {
            return ResultCover::Unavailable {
                message: UNAVAILABLE_MESSAGE.to_owned(),
            };
        };
        let status = response.status();
        if matches!(status.as_u16(), 404 | 410) {
            return ResultCover::None;
        }
        if !status.is_success() {
            return ResultCover::Unavailable {
                message: UNAVAILABLE_MESSAGE.to_owned(),
            };
        }
        let content_type = response
            .headers()
            .get(wreq::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if content_type
            .as_deref()
            .is_some_and(|value| !value.to_ascii_lowercase().starts_with("image/"))
        {
            return ResultCover::Unavailable {
                message: UNAVAILABLE_MESSAGE.to_owned(),
            };
        }
        if response
            .content_length()
            .is_some_and(|length| length > COVER_MAX_BYTES)
        {
            return ResultCover::None;
        }
        let Ok(bytes) = response.bytes().await else {
            return ResultCover::Unavailable {
                message: UNAVAILABLE_MESSAGE.to_owned(),
            };
        };
        if bytes.is_empty() {
            return ResultCover::None;
        }
        if bytes.len() as u64 > COVER_MAX_BYTES {
            return ResultCover::None;
        }
        let policy = gate::Policy::Preview(match size {
            CoverSize::Thumb => gate::PreviewSize::Thumb,
            CoverSize::Full => gate::PreviewSize::Full,
        });
        match gate::admit(&bytes, policy, content_type.as_deref()) {
            Ok(jacket) => ResultCover::Found {
                data_url: gate::data_url(&jacket.bytes),
                source: self.host.clone(),
                width: jacket.width,
                height: jacket.height,
            },
            // A cut-off or oddly typed body is a transport problem, not proof
            // that the jacket is absent; allow a retry.
            Err(gate::CoverRejection::Incomplete | gate::CoverRejection::UnsupportedFormat) => {
                ResultCover::Unavailable {
                    message: UNAVAILABLE_MESSAGE.to_owned(),
                }
            }
            Err(_) => ResultCover::None,
        }
    }

    fn search_url(&self, field: SearchField, term: &str, page: u32) -> Option<String> {
        let mut url = Url::parse(&self.base).ok()?;
        {
            let mut segments = url.path_segments_mut().ok()?;
            segments
                .clear()
                .push("search")
                .push(field.as_str())
                .push(term);
        }
        url.query_pairs_mut()
            .append_pair(
                "offset",
                &((page.saturating_sub(1)) * PAGE_SIZE).to_string(),
            )
            .append_pair("limit", &PAGE_SIZE.to_string());
        Some(url.to_string())
    }

    async fn gate(&self, gate: &tokio::sync::Mutex<Instant>) {
        let mut last = gate.lock().await;
        let now = Instant::now();
        let ready = *last + REQUEST_GAP;
        if ready > now {
            tokio::time::sleep(ready - now).await;
        }
        *last = Instant::now();
    }

    fn cached_page(&self, key: &str) -> Option<SearchPage> {
        let mut cache = self.cache.lock().ok()?;
        match cache.get(key) {
            Some((at, page)) if at.elapsed() < CACHE_TTL => Some(page.clone()),
            Some(_) => {
                cache.remove(key);
                None
            }
            None => None,
        }
    }

    fn store_page(&self, key: String, page: &SearchPage) {
        let Ok(mut cache) = self.cache.lock() else {
            return;
        };
        if cache.len() >= CACHE_MAX
            && !cache.contains_key(&key)
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(key, (Instant::now(), page.clone()));
    }

    fn cached_failure(&self) -> Option<Failure> {
        let cooldown = self.cooldown.lock().ok()?;
        let (at, failure) = cooldown.as_ref()?;
        (at.elapsed() < FAILURE_COOLDOWN).then(|| failure.clone())
    }

    fn store_failure(&self, failure: Failure) {
        if let Ok(mut cooldown) = self.cooldown.lock() {
            *cooldown = Some((Instant::now(), failure));
        }
    }

    fn cached_cover(&self, key: &str) -> Option<ResultCover> {
        let mut cache = self.cover_cache.lock().ok()?;
        match cache.get(key) {
            Some((at, answer)) if at.elapsed() < COVER_CACHE_TTL => Some(answer.clone()),
            Some(_) => {
                cache.remove(key);
                None
            }
            None => None,
        }
    }

    fn store_cover(&self, key: String, answer: &ResultCover) {
        let Ok(mut cache) = self.cover_cache.lock() else {
            return;
        };
        if cache.len() >= COVER_CACHE_MAX
            && !cache.contains_key(&key)
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(key, (Instant::now(), answer.clone()));
    }
}

type FetchOutcome = std::result::Result<SearchPage, (Failure, Error)>;

/// What went wrong, kept so a cached failure can be re-typed for the caller.
#[derive(Debug, Clone)]
enum Failure {
    Http(u16),
    Malformed,
    Unavailable,
}

impl Failure {
    fn into_error(self) -> Error {
        match self {
            Self::Http(status) => Error::MotwHttp { status },
            Self::Malformed => Error::MotwFormatChanged {
                message: "the search response changed shape".to_owned(),
            },
            Self::Unavailable => Error::MotwUnavailable {
                message: "the source did not answer".to_owned(),
            },
        }
    }
}

const UNAVAILABLE_MESSAGE: &str =
    "Memory of the World did not answer for this cover. Search still works; try the cover again.";

fn size_label(size: CoverSize) -> &'static str {
    match size {
        CoverSize::Thumb => "thumb",
        CoverSize::Full => "full",
    }
}

/// The API's documented search fields plus `all`. Singular `title`/`author`
/// and plural `titles`/`authors` both answered on the probe; the singular form
/// is the one the host's own error text names.
#[derive(Debug, Clone, Copy)]
enum SearchField {
    Title,
    Author,
    All,
}

impl SearchField {
    fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::All => "all",
        }
    }
}

fn search_terms(query: &SearchQuery) -> Result<(SearchField, String)> {
    let title = query.title.trim();
    let author = query.author.trim();
    let text = query.query.trim();
    if !title.is_empty() {
        Ok((SearchField::Title, title.to_owned()))
    } else if !author.is_empty() {
        Ok((SearchField::Author, author.to_owned()))
    } else if !text.is_empty() {
        Ok((SearchField::All, text.to_owned()))
    } else {
        Err(Error::EmptySearch)
    }
}

// ---------------------------------------------------------------------------
// Response shape
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RawPage {
    #[serde(default)]
    #[serde(rename = "_items")]
    items: Option<Vec<RawItem>>,
    #[serde(default)]
    #[serde(rename = "_meta")]
    meta: Option<RawMeta>,
}

#[derive(Debug, Deserialize, Default)]
struct RawMeta {
    #[serde(default)]
    total: u64,
}

#[derive(Debug, Deserialize)]
struct RawItem {
    #[serde(rename = "_id")]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    publisher: Option<String>,
    #[serde(default)]
    pubdate: Option<String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    library_url: Option<String>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    formats: Vec<RawFormat>,
}

#[derive(Debug, Deserialize)]
struct RawFormat {
    #[serde(default)]
    format: String,
    #[serde(default)]
    dir_path: String,
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug)]
enum ParseError {
    Malformed(String),
}

fn parse_response(
    body: &str,
    base: &str,
    host: &str,
    page: u32,
) -> std::result::Result<SearchPage, ParseError> {
    let raw: RawPage = serde_json::from_str(body)
        .map_err(|error| ParseError::Malformed(format!("search JSON: {error}")))?;
    let total = raw.meta.map(|meta| meta.total).unwrap_or(0);
    let items = raw.items.unwrap_or_default();
    let mut results = Vec::new();
    let mut unsupported = 0usize;
    for item in &items {
        let mapped = map_item(item, base, host, &mut unsupported);
        results.extend(mapped);
    }
    Ok(SearchPage {
        results,
        page: page.max(1),
        per_page: PAGE_SIZE,
        total,
        total_is_exact: true,
        on_page_before_filters: 0,
        rows_returned: items.len(),
        unsupported_rows: unsupported,
        filters_applied: false,
        source_mirror: host.to_owned(),
        health: Vec::new(),
        sources: Vec::new(),
    })
}

/// A book can carry several files. Each supported file becomes its own row so
/// the queue key and the format are unambiguous; the reader only opens EPUB
/// and PDF, so every other format is counted and skipped.
fn map_item(item: &RawItem, base: &str, host: &str, unsupported: &mut usize) -> Vec<LibgenResult> {
    let title = item.title.trim();
    if title.is_empty() || item.id.trim().is_empty() {
        return Vec::new();
    }
    let authors: Vec<String> = item
        .authors
        .iter()
        .map(|author| author.trim().to_owned())
        .filter(|author| !author.is_empty())
        .collect();
    let publisher = item
        .publisher
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let year = year_from_pubdate(item.pubdate.as_deref());
    let language = language_name(item.languages.first().map(String::as_str));
    let library_url = item.library_url.as_deref().unwrap_or_default();
    if library_url.trim().is_empty() || item.formats.is_empty() {
        return Vec::new();
    }
    let cover_url = item
        .cover_url
        .as_deref()
        .and_then(|cover| absolute_url(base, &format!("{library_url}{cover}")));

    let mut rows = Vec::new();
    for format in &item.formats {
        let extension = format.format.trim().to_ascii_lowercase();
        if extension.is_empty() || format.file_name.trim().is_empty() {
            continue;
        }
        if !matches!(extension.as_str(), "epub" | "pdf") {
            *unsupported += 1;
            continue;
        }
        let Some(file_url) = absolute_url(
            base,
            &format!("{library_url}{}{}", format.dir_path, format.file_name),
        ) else {
            continue;
        };
        rows.push(LibgenResult {
            md5: format!("motw:{}:{extension}", item.id.trim()),
            title: title.to_owned(),
            authors: authors.clone(),
            publisher: publisher.clone(),
            year,
            language: language.clone(),
            pages: None,
            size_text: human_size(format.size),
            size_bytes: (format.size > 0).then_some(format.size),
            extension,
            file_id: None,
            cover_url: cover_url.clone(),
            source: host.to_owned(),
            mirrors: vec![MirrorLink {
                label: format!("Memory of the World ({})", format.format.to_uppercase()),
                url: file_url,
            }],
            ..LibgenResult::default()
        });
    }
    rows
}

/// Build an absolute URL on `base`, percent-encoding each path segment. The
/// host's paths contain spaces, parentheses and apostrophes.
fn absolute_url(base: &str, relative: &str) -> Option<String> {
    let mut url = Url::parse(base).ok()?;
    {
        let mut segments = url.path_segments_mut().ok()?;
        segments.clear();
        for part in relative.split('/').filter(|part| !part.is_empty()) {
            segments.push(part);
        }
    }
    Some(url.to_string())
}

fn year_from_pubdate(value: Option<&str>) -> Option<u16> {
    let text = value?.trim();
    let year: u16 = text.get(0..4)?.parse().ok()?;
    (1000..=2100).contains(&year).then_some(year)
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        let mb = bytes as f64 / 1_000_000.0;
        let text = format!("{mb:.1}");
        let text = text.strip_suffix(".0").unwrap_or(&text);
        format!("{text} MB")
    } else if bytes >= 1_000 {
        format!("{} KB", (bytes + 500) / 1_000)
    } else {
        format!("{bytes} B")
    }
}

fn language_name(code: Option<&str>) -> Option<String> {
    let code = code?.trim();
    if code.is_empty() {
        return None;
    }
    let name = match code.to_ascii_lowercase().as_str() {
        "eng" | "en" => "English",
        "fre" | "fra" | "fr" => "French",
        "ger" | "deu" | "de" => "German",
        "spa" | "es" => "Spanish",
        "ita" | "it" => "Italian",
        "rus" | "ru" => "Russian",
        "por" | "pt" => "Portuguese",
        "dut" | "nld" | "nl" => "Dutch",
        "lat" | "la" => "Latin",
        "gre" | "ell" | "el" => "Greek",
        "ara" | "ar" => "Arabic",
        "heb" | "he" => "Hebrew",
        "pol" | "pl" => "Polish",
        "swe" | "sv" => "Swedish",
        "dan" | "da" => "Danish",
        "nor" | "no" => "Norwegian",
        "fin" | "fi" => "Finnish",
        "cze" | "ces" | "cs" => "Czech",
        "tur" | "tr" => "Turkish",
        "jpn" | "ja" => "Japanese",
        "chi" | "zho" | "zh" => "Chinese",
        "kor" | "ko" => "Korean",
        other => return Some(other.to_owned()),
    };
    Some(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> RawItem {
        serde_json::from_str(
            r#"{
              "_id": "7874cd8b-de8b-5995-a622-7c3970bd4d2c",
              "title": "Orwell on Truth",
              "authors": ["George Orwell"],
              "publisher": "Houghton Mifflin Harcourt",
              "series": "",
              "pubdate": "2018-04-03T05:00:00Z",
              "languages": ["eng"],
              "library_url": "/files/calamitousannunciation/",
              "cover_url": "George Orwell/Orwell on Truth (3571)/cover.jpg",
              "formats": [
                {"format": "epub", "dir_path": "George Orwell/Orwell on Truth (3571)/",
                 "file_name": "Orwell on Truth - George Orwell.epub", "size": 4931799},
                {"format": "azw3", "dir_path": "George Orwell/Orwell on Truth (3571)/",
                 "file_name": "Orwell on Truth - George Orwell.azw3", "size": 5000000}
              ]
            }"#,
        )
        .expect("raw item")
    }

    #[test]
    fn maps_one_supported_format_and_counts_the_unsupported_one() {
        let mut unsupported = 0;
        let rows = map_item(
            &item(),
            "https://example.test",
            "example.test",
            &mut unsupported,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(unsupported, 1);
        let row = &rows[0];
        assert_eq!(row.md5, "motw:7874cd8b-de8b-5995-a622-7c3970bd4d2c:epub");
        assert_eq!(row.title, "Orwell on Truth");
        assert_eq!(row.authors, vec!["George Orwell"]);
        assert_eq!(row.publisher.as_deref(), Some("Houghton Mifflin Harcourt"));
        assert_eq!(row.year, Some(2018));
        assert_eq!(row.language.as_deref(), Some("English"));
        assert_eq!(row.size_bytes, Some(4_931_799));
        assert_eq!(row.size_text, "4.9 MB");
        assert_eq!(row.source, "example.test");
        assert_eq!(
            row.cover_url.as_deref(),
            Some(
                "https://example.test/files/calamitousannunciation/George%20Orwell/Orwell%20on%20Truth%20(3571)/cover.jpg"
            )
        );
        assert_eq!(
            row.mirrors[0].url,
            "https://example.test/files/calamitousannunciation/George%20Orwell/Orwell%20on%20Truth%20(3571)/Orwell%20on%20Truth%20-%20George%20Orwell.epub"
        );
        assert_eq!(row.mirrors[0].label, "Memory of the World (EPUB)");
    }

    #[test]
    fn a_book_with_two_supported_formats_becomes_two_distinct_keys() {
        let raw: RawItem = serde_json::from_str(
            r#"{"_id":"abc","title":"T","authors":[],"library_url":"/files/x/","formats":[
              {"format":"epub","dir_path":"d/","file_name":"t.epub","size":10},
              {"format":"pdf","dir_path":"d/","file_name":"t.pdf","size":20}
            ]}"#,
        )
        .expect("raw item");
        let mut unsupported = 0;
        let rows = map_item(
            &raw,
            "https://example.test",
            "example.test",
            &mut unsupported,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(unsupported, 0);
        assert_ne!(rows[0].md5, rows[1].md5);
        assert_eq!(rows[0].extension, "epub");
        assert_eq!(rows[1].extension, "pdf");
    }

    #[test]
    fn a_zero_result_page_with_a_null_items_list_is_a_valid_empty_page() {
        let page = parse_response(
            r#"{"_items":null,"_meta":{"total":0,"page":1,"max_results":2}}"#,
            "https://example.test",
            "example.test",
            1,
        )
        .expect("empty page");
        assert!(page.results.is_empty());
        assert_eq!(page.total, 0);
        assert!(page.total_is_exact);
    }

    #[test]
    fn bad_json_is_a_malformed_error_not_a_page() {
        let error = parse_response(
            "<html>challenge</html>",
            "https://example.test",
            "example.test",
            1,
        )
        .expect_err("malformed");
        assert!(matches!(error, ParseError::Malformed(_)));
    }

    #[test]
    fn a_year_outside_the_sane_range_is_not_guessed() {
        assert_eq!(year_from_pubdate(Some("2018-04-03T05:00:00Z")), Some(2018));
        assert_eq!(year_from_pubdate(Some("n.d.")), None);
        assert_eq!(year_from_pubdate(Some("987-01-01")), None);
        assert_eq!(year_from_pubdate(None), None);
    }

    #[test]
    fn only_this_providers_keys_are_recognised() {
        assert!(MotwProvider::is_result_key("motw:abc:epub"));
        assert!(!MotwProvider::is_result_key(
            "a1423442916f2f3def9517a3bf4dee48"
        ));
    }
}
