//! The provider seam and the production Open Library/Internet Archive client.

use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;

use super::matching::title_similarity;
use super::{SOURCE_OPEN_LIBRARY, SOURCE_URL};
use crate::cover;
use crate::error::{Error, Result};

// ---------------------------------------------------------------------------
// Provider seam
// ---------------------------------------------------------------------------

/// What to ask a provider for: an ISBN, a known edition/work key, or a title
/// and author search. At most one of `isbn`/`edition_key` is set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LookupRequest {
    pub isbn: Option<String>,
    pub edition_key: Option<String>,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    /// When the answer comes from a title search, add the covers of the first
    /// work's editions after the work cover. The manual chooser wants the UK and
    /// US jackets of the same book; automatic enrichment does not, because a
    /// different edition's jacket is exactly the guess its confidence rules
    /// exist to avoid.
    pub include_edition_covers: bool,
}

/// The text to put in Open Library's `title:` search field.
///
/// The search index matches words, not the catalogue's display title, so a
/// retailer subtitle or a series parenthetical turns a book that Open Library
/// does hold into zero results ("Everyone in My Family Has Killed Someone: The
/// most gripping, twisty…" is the UK jacket's title; dropping the subtitle finds
/// the work). This mirrors [`super::normalise_title`]: cut at the first
/// subtitle separator or parenthetical, but only when what remains is still a
/// title rather than a single word.
pub(super) fn search_title(title: &str) -> &str {
    let mut main = title.trim();
    for separator in [':', '：'] {
        if let Some((head, _)) = main.split_once(separator)
            && head.split_whitespace().count() >= 2
        {
            main = head.trim();
        }
    }
    for separator in ['—', '('] {
        if let Some((head, _)) = main.split_once(separator)
            && head.split_whitespace().count() >= 2
        {
            main = head.trim();
        }
    }
    main
}

/// An Internet Archive item linked to a matched Open Library edition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSupplement {
    pub description: Option<String>,
    pub cover_keys: Vec<String>,
    pub source_url: String,
    pub access_restricted: bool,
}

/// One provider record before confidence matching.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderCandidate {
    /// Stable provider-relative key, e.g. `open_library:/books/OL...M`.
    pub key: String,
    pub source: String,
    pub edition_key: Option<String>,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub cover_keys: Vec<String>,
    pub source_url: String,
    pub ocaid: Option<String>,
    pub supplement: Option<ProviderSupplement>,
}

impl ProviderCandidate {
    pub fn open_library(key: impl Into<String>, title: impl Into<String>) -> Self {
        let key = key.into();
        Self {
            source_url: format!("{SOURCE_URL}{key}"),
            key: format!("open_library:{key}"),
            source: SOURCE_OPEN_LIBRARY.to_owned(),
            title: title.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Offline,
    Timeout,
    RateLimited,
    Status(u16),
    Malformed,
    TooLarge,
    BadContentType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub retry_after_seconds: Option<u64>,
}

impl ProviderError {
    pub fn offline() -> Self {
        Self {
            kind: ProviderErrorKind::Offline,
            retry_after_seconds: None,
        }
    }

    pub fn status(code: u16, retry_after_seconds: Option<u64>) -> Self {
        let kind = if code == 429 {
            ProviderErrorKind::RateLimited
        } else {
            ProviderErrorKind::Status(code)
        };
        Self {
            kind,
            retry_after_seconds,
        }
    }

    pub fn malformed() -> Self {
        Self {
            kind: ProviderErrorKind::Malformed,
            retry_after_seconds: None,
        }
    }

    /// Only temporary faults are retried.
    pub fn retryable(&self) -> bool {
        matches!(
            self.kind,
            ProviderErrorKind::Offline
                | ProviderErrorKind::Timeout
                | ProviderErrorKind::RateLimited
                | ProviderErrorKind::Status(500..=599)
        )
    }

    pub fn code(&self) -> &'static str {
        match self.kind {
            ProviderErrorKind::Offline => "offline",
            ProviderErrorKind::Timeout => "timeout",
            ProviderErrorKind::RateLimited => "rate_limited",
            ProviderErrorKind::Status(401) => "unauthorized",
            ProviderErrorKind::Status(403) => "forbidden",
            ProviderErrorKind::Status(404) => "not_found",
            ProviderErrorKind::Status(429) => "rate_limited",
            ProviderErrorKind::Status(_) => "source_error",
            ProviderErrorKind::Malformed => "malformed",
            ProviderErrorKind::TooLarge => "too_large",
            ProviderErrorKind::BadContentType => "bad_content_type",
        }
    }

    pub fn message(&self) -> &'static str {
        match self.kind {
            ProviderErrorKind::Offline => {
                "You're offline. The book is still here; details were not updated."
            }
            ProviderErrorKind::Timeout => {
                "Open Library did not answer in time. Try again in a moment."
            }
            ProviderErrorKind::RateLimited => {
                "Open Library asked the app to slow down. Try again in a moment."
            }
            ProviderErrorKind::Status(401 | 403) => {
                "Open Library refused this lookup. The file's details are unchanged."
            }
            ProviderErrorKind::Status(404) => "No online match found for this edition.",
            ProviderErrorKind::Status(_) => {
                "Open Library could not answer just now. The file's details are unchanged."
            }
            ProviderErrorKind::Malformed => {
                "Open Library sent a record the app could not read. The file's details are unchanged."
            }
            ProviderErrorKind::TooLarge | ProviderErrorKind::BadContentType => {
                "The cover offered for this edition was not usable. The file's cover is unchanged."
            }
        }
    }
}

pub type ProviderResult<T> = std::result::Result<T, ProviderError>;

/// The provider surface. Production has one general provider (Open Library)
/// plus its edition-linked Internet Archive supplement.
pub trait MetadataProvider: Send + Sync {
    fn lookup<'a>(
        &'a self,
        request: LookupRequest,
    ) -> BoxFuture<'a, ProviderResult<Vec<ProviderCandidate>>>;
    fn fetch_cover<'a>(&'a self, key: String) -> BoxFuture<'a, ProviderResult<Vec<u8>>>;
    fn supplement<'a>(&'a self, ocaid: String)
    -> BoxFuture<'a, ProviderResult<ProviderSupplement>>;
}

// ---------------------------------------------------------------------------
// A production Open Library provider
// ---------------------------------------------------------------------------

/// Open Library plus the Internet Archive supplement. Base URLs are
/// configurable so a local fake server can exercise the HTTP seam.
pub struct OpenLibraryProvider {
    client: wreq::Client,
    base: String,
    covers_base: String,
    archive_base: String,
    user_agent: String,
    metadata_gate: tokio::sync::Mutex<Instant>,
    cover_gate: tokio::sync::Mutex<Instant>,
    archive_gate: tokio::sync::Mutex<Instant>,
}

impl OpenLibraryProvider {
    pub fn new() -> Result<Self> {
        Self::with_bases(
            "https://openlibrary.org",
            "https://covers.openlibrary.org",
            "https://archive.org",
        )
    }

    pub fn with_bases(
        base: impl Into<String>,
        covers_base: impl Into<String>,
        archive_base: impl Into<String>,
    ) -> Result<Self> {
        let client = wreq::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|_| Error::Offline)?;
        Ok(Self {
            client,
            base: base.into().trim_end_matches('/').to_owned(),
            covers_base: covers_base.into().trim_end_matches('/').to_owned(),
            archive_base: archive_base.into().trim_end_matches('/').to_owned(),
            user_agent: format!(
                "PocketLibrary/{} (+https://github.com/YeahItsMeAgain/PocketLibrary)",
                env!("CARGO_PKG_VERSION")
            ),
            metadata_gate: tokio::sync::Mutex::new(Instant::now() - Duration::from_secs(1)),
            cover_gate: tokio::sync::Mutex::new(Instant::now() - Duration::from_secs(4)),
            archive_gate: tokio::sync::Mutex::new(Instant::now() - Duration::from_secs(2)),
        })
    }

    /// Override the identifying User-Agent, used by tests.
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    async fn gate(gate: &tokio::sync::Mutex<Instant>, interval: Duration) {
        let mut last = gate.lock().await;
        let now = Instant::now();
        let ready = *last + interval;
        if ready > now {
            tokio::time::sleep(ready - now).await;
        }
        *last = Instant::now();
    }

    async fn get_json(&self, url: String) -> ProviderResult<serde_json::Value> {
        let response = self
            .client
            .get(url)
            .header(wreq::header::USER_AGENT, &self.user_agent)
            .header(wreq::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    ProviderError {
                        kind: ProviderErrorKind::Timeout,
                        retry_after_seconds: None,
                    }
                } else {
                    ProviderError::offline()
                }
            })?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            return Err(ProviderError::status(status, retry_after(&response)));
        }
        let content_type = response
            .headers()
            .get(wreq::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if let Some(content_type) = content_type
            && !content_type.to_ascii_lowercase().contains("json")
        {
            return Err(ProviderError {
                kind: ProviderErrorKind::BadContentType,
                retry_after_seconds: None,
            });
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| ProviderError::offline())?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err(ProviderError {
                kind: ProviderErrorKind::TooLarge,
                retry_after_seconds: None,
            });
        }
        serde_json::from_slice(&bytes).map_err(|_| ProviderError::malformed())
    }

    /// One search request with the shared field list and rate limit.
    async fn search(&self, query: &str) -> ProviderResult<Vec<ProviderCandidate>> {
        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", query)
            .append_pair(
                "fields",
                "key,title,author_name,first_publish_year,publisher,cover_i,edition_key,description",
            )
            .append_pair("limit", "8")
            .finish();
        Self::gate(&self.metadata_gate, Duration::from_millis(360)).await;
        let value = self
            .get_json(format!("{}/search.json?{encoded}", self.base))
            .await?;
        Ok(value
            .get("docs")
            .and_then(|value| value.as_array())
            .map(|docs| {
                docs.iter()
                    .filter_map(|doc| self.search_candidate(doc))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// The cover ids of the editions of one work, in the provider's order.
    ///
    /// A work record carries a single cover, so the UK and US jackets of the
    /// same novel only appear on its editions. One request per work; an
    /// unreadable or missing edition list is not an error — the work cover is
    /// still a jacket.
    async fn work_edition_cover_keys(&self, work_key: &str) -> Vec<String> {
        let path = work_key
            .strip_prefix("open_library:")
            .unwrap_or(work_key)
            .trim_end_matches(".json");
        if !path.starts_with("/works/") {
            return Vec::new();
        }
        Self::gate(&self.metadata_gate, Duration::from_millis(360)).await;
        let Ok(value) = self
            .get_json(format!("{}{}/editions.json?limit=25", self.base, path))
            .await
        else {
            return Vec::new();
        };
        let mut keys: Vec<String> = Vec::new();
        for edition in value
            .get("entries")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
        {
            for key in edition_cover_keys(edition, None) {
                if key.starts_with("id:") && !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        keys
    }

    async fn edition_candidate(
        &self,
        edition: &serde_json::Value,
        isbn: Option<&str>,
    ) -> Option<ProviderCandidate> {
        let key = edition.get("key")?.as_str()?.to_owned();
        let title = edition
            .get("title")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if title.is_empty() && isbn.is_none() {
            return None;
        }
        let mut candidate = ProviderCandidate::open_library(key.clone(), title);
        candidate.authors = edition_authors(edition);
        candidate.year = edition_year(edition);
        candidate.publisher = edition
            .get("publishers")
            .and_then(|value| value.as_array())
            .and_then(|values| values.first())
            .and_then(|value| value.as_str())
            .map(str::to_owned);
        candidate.description = edition_description(edition);
        candidate.cover_keys = edition_cover_keys(edition, isbn);
        candidate.edition_key = Some(format!("open_library:{key}"));
        candidate.ocaid = edition
            .get("ocaid")
            .and_then(|value| value.as_str())
            .map(str::to_owned);

        // The edition often has no description or cover of its own; one work
        // request fills either gap. An edition without `covers` still carries
        // synthetic `isbn:`/`olid:` keys, so testing `cover_keys.is_empty()`
        // would miss the work cover even when both fallbacks 404 (as they do
        // for the UK Rock Paper Scissors edition).
        let has_cover_id = |keys: &[String]| keys.iter().any(|key| key.starts_with("id:"));
        if (candidate.description.is_none() || !has_cover_id(&candidate.cover_keys))
            && let Some(work) = edition
                .get("works")
                .and_then(|value| value.as_array())
                .and_then(|values| values.first())
                .and_then(|value| value.get("key"))
                .and_then(|value| value.as_str())
        {
            Self::gate(&self.metadata_gate, Duration::from_millis(360)).await;
            if let Ok(value) = self.get_json(format!("{}{}", self.base, work)).await {
                if candidate.description.is_none() {
                    candidate.description = edition_description(&value);
                }
                if !has_cover_id(&candidate.cover_keys) {
                    let work_covers: Vec<String> = edition_cover_keys(&value, None)
                        .into_iter()
                        .filter(|key| key.starts_with("id:"))
                        .collect();
                    for key in work_covers.into_iter().rev() {
                        if !candidate.cover_keys.contains(&key) {
                            candidate.cover_keys.insert(0, key);
                        }
                    }
                }
            }
        }

        if candidate.description.is_none()
            && let Some(ocaid) = candidate.ocaid.clone()
            && let Ok(supplement) = self.supplement(ocaid).await
            && !supplement.access_restricted
        {
            candidate.supplement = Some(supplement);
        }
        Some(candidate)
    }

    fn search_candidate(&self, result: &serde_json::Value) -> Option<ProviderCandidate> {
        let key = result.get("key")?.as_str()?.to_owned();
        let title = result
            .get("title")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned();
        if title.is_empty() {
            return None;
        }
        let mut candidate = ProviderCandidate::open_library(key.clone(), title);
        candidate.authors = result
            .get("author_name")
            .and_then(|value| value.as_array())
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value.as_str())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        candidate.year = result
            .get("first_publish_year")
            .and_then(|value| value.as_i64());
        candidate.publisher = result
            .get("publisher")
            .and_then(|value| value.as_array())
            .and_then(|values| values.first())
            .and_then(|value| value.as_str())
            .map(str::to_owned);
        candidate.description = result.get("description").and_then(description_value);
        candidate.edition_key = result
            .get("edition_key")
            .and_then(|value| value.as_array())
            .and_then(|values| values.first())
            .and_then(|value| value.as_str())
            .map(|key| format!("open_library:/books/{key}"));
        if let Some(cover) = result.get("cover_i").and_then(|value| value.as_i64()) {
            candidate.cover_keys.push(format!("id:{cover}"));
        }
        Some(candidate)
    }
}

fn description_value(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    value
        .get("value")
        .and_then(|inner| inner.as_str())
        .map(str::to_owned)
}

fn edition_description(value: &serde_json::Value) -> Option<String> {
    value.get("description").and_then(description_value)
}

fn edition_authors(value: &serde_json::Value) -> Vec<String> {
    let mut authors = Vec::new();
    if let Some(statement) = value.get("by_statement").and_then(|value| value.as_str()) {
        authors.push(statement.to_owned());
    }
    if authors.is_empty()
        && let Some(values) = value.get("authors").and_then(|value| value.as_array())
    {
        for entry in values {
            if let Some(name) = entry.get("name").and_then(|value| value.as_str()) {
                authors.push(name.to_owned());
            }
        }
    }
    authors
}

fn edition_year(value: &serde_json::Value) -> Option<i64> {
    value
        .get("publish_date")
        .and_then(|value| value.as_str())
        .or_else(|| {
            value
                .get("first_publish_year")
                .and_then(|value| value.as_str())
        })
        .and_then(first_year)
        .or_else(|| {
            value
                .get("first_publish_year")
                .and_then(|value| value.as_i64())
        })
}

fn edition_cover_keys(value: &serde_json::Value, isbn: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(covers) = value.get("covers").and_then(|value| value.as_array()) {
        for cover in covers {
            if let Some(id) = cover.as_i64()
                && id > 0
            {
                keys.push(format!("id:{id}"));
            }
        }
    }
    if let Some(isbn) = isbn {
        keys.push(format!("isbn:{isbn}"));
    }
    if let Some(key) = value.get("key").and_then(|value| value.as_str())
        && let Some(olid) = key.strip_prefix("/books/")
    {
        keys.push(format!("olid:{olid}"));
    }
    keys.dedup();
    keys
}

fn is_missing(kind: &ProviderErrorKind) -> bool {
    matches!(kind, ProviderErrorKind::Status(404))
}

pub(super) fn first_year(value: &str) -> Option<i64> {
    let digits: String = value
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() >= 4 {
        digits[..4].parse().ok()
    } else {
        None
    }
}

fn retry_after(response: &wreq::Response) -> Option<u64> {
    response
        .headers()
        .get(wreq::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
}

impl MetadataProvider for OpenLibraryProvider {
    fn lookup<'a>(
        &'a self,
        request: LookupRequest,
    ) -> BoxFuture<'a, ProviderResult<Vec<ProviderCandidate>>> {
        Box::pin(async move {
            // A key that Open Library does not hold must not end the search:
            // remember the miss and try the title and author below.
            let mut missing: Option<ProviderError> = None;
            if let Some(isbn) = request.isbn.as_deref() {
                Self::gate(&self.metadata_gate, Duration::from_millis(360)).await;
                let lookup = self
                    .get_json(format!("{}/isbn/{isbn}.json", self.base))
                    .await;
                match lookup {
                    Ok(value) => {
                        return Ok(self
                            .edition_candidate(&value, Some(isbn))
                            .await
                            .into_iter()
                            .collect());
                    }
                    // The catalogue's ISBN is not in Open Library. That is a
                    // miss on one key, not on the book: fall through to the
                    // title and author search instead of answering "no match".
                    Err(error) if is_missing(&error.kind) => missing = Some(error),
                    Err(error) => return Err(error),
                }
            }

            if let Some(key) = request.edition_key.as_deref() {
                let path = key.strip_prefix("open_library:").unwrap_or(key).to_owned();
                Self::gate(&self.metadata_gate, Duration::from_millis(360)).await;
                let lookup = self.get_json(format!("{}{}", self.base, path)).await;
                match lookup {
                    Ok(value) => {
                        return Ok(self
                            .edition_candidate(&value, None)
                            .await
                            .into_iter()
                            .collect());
                    }
                    Err(error) if is_missing(&error.kind) => missing = Some(error),
                    Err(error) => return Err(error),
                }
            }

            // The raw title is what the catalogue shows; the search index wants
            // the words of the title without a subtitle or series suffix.
            let title = search_title(&request.title);
            let mut query = Vec::new();
            if !title.is_empty() {
                query.push(format!("title:{title}"));
            }
            let author = request
                .authors
                .iter()
                .find(|author| !author.trim().is_empty())
                .map(|author| author.trim().to_owned());
            if let Some(author) = &author {
                query.push(format!("author:{author}"));
            }
            if query.is_empty() {
                // Nothing to fall back on. If a key was tried and missed, that
                // miss is the answer; otherwise there is no request to make.
                return match missing {
                    Some(error) => Err(error),
                    None => Ok(Vec::new()),
                };
            }
            let mut candidates = self.search(&query.join(" ")).await?;
            if candidates.is_empty() && author.is_some() && !title.is_empty() {
                // A pen name ("Alex North" is catalogued as Steve Mosby) or a
                // differently punctuated author is not a reason to show
                // nothing. Keep only records whose title still agrees, so the
                // jacket grid does not fill up with other books that share a
                // word.
                let fallback = self.search(&format!("title:{title}")).await?;
                candidates = fallback
                    .into_iter()
                    .filter(|candidate| title_similarity(title, &candidate.title) >= 0.7)
                    .collect();
            }
            if request.include_edition_covers
                && let Some(first) = candidates.first_mut()
            {
                for key in self.work_edition_cover_keys(&first.key).await {
                    if !first.cover_keys.contains(&key) {
                        first.cover_keys.push(key);
                    }
                }
            }
            Ok(candidates)
        })
    }

    fn fetch_cover<'a>(&'a self, key: String) -> BoxFuture<'a, ProviderResult<Vec<u8>>> {
        Box::pin(async move {
            let url = if let Some(archive_id) = key.strip_prefix("ia:") {
                Self::gate(&self.archive_gate, Duration::from_millis(1100)).await;
                format!("{}/services/img/{archive_id}", self.archive_base)
            } else {
                Self::gate(&self.cover_gate, Duration::from_secs(3)).await;
                // Cover keys are `id:123`, `isbn:...` or `olid:...`, while the
                // covers API wants them as separate path segments:
                // `/b/id/123-L.jpg`. A colon in the path now returns 404.
                let path = key.replacen(':', "/", 1);
                format!("{}/b/{path}-L.jpg?default=false", self.covers_base)
            };
            let response = self
                .client
                .get(url)
                .header(wreq::header::USER_AGENT, &self.user_agent)
                .send()
                .await
                .map_err(|error| {
                    if error.is_timeout() {
                        ProviderError {
                            kind: ProviderErrorKind::Timeout,
                            retry_after_seconds: None,
                        }
                    } else {
                        ProviderError::offline()
                    }
                })?;
            let status = response.status().as_u16();
            if !response.status().is_success() {
                return Err(ProviderError::status(status, retry_after(&response)));
            }
            let content_type = response
                .headers()
                .get(wreq::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            if let Some(content_type) = &content_type {
                let lower = content_type.to_ascii_lowercase();
                if !lower.starts_with("image/") {
                    return Err(ProviderError {
                        kind: ProviderErrorKind::BadContentType,
                        retry_after_seconds: None,
                    });
                }
            }
            if let Some(length) = response.content_length()
                && length > cover::MAX_ONLINE_COVER_BYTES as u64
            {
                return Err(ProviderError {
                    kind: ProviderErrorKind::TooLarge,
                    retry_after_seconds: None,
                });
            }
            let bytes = response
                .bytes()
                .await
                .map_err(|_| ProviderError::offline())?;
            if bytes.len() > cover::MAX_ONLINE_COVER_BYTES {
                return Err(ProviderError {
                    kind: ProviderErrorKind::TooLarge,
                    retry_after_seconds: None,
                });
            }
            Ok(bytes.to_vec())
        })
    }

    fn supplement<'a>(
        &'a self,
        ocaid: String,
    ) -> BoxFuture<'a, ProviderResult<ProviderSupplement>> {
        Box::pin(async move {
            Self::gate(&self.archive_gate, Duration::from_millis(1100)).await;
            let value = self
                .get_json(format!("{}/metadata/{ocaid}", self.archive_base))
                .await?;
            let access_restricted = value
                .get("access-restricted-item")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let description = value.get("description").and_then(|value| {
                if let Some(text) = value.as_str() {
                    Some(text.to_owned())
                } else if let Some(items) = value.as_array() {
                    Some(
                        items
                            .iter()
                            .filter_map(|item| item.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                } else {
                    None
                }
            });
            Ok(ProviderSupplement {
                description,
                cover_keys: vec![format!("ia:{ocaid}")],
                source_url: format!("https://archive.org/details/{ocaid}"),
                access_restricted,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::search_title;

    #[test]
    fn the_search_title_drops_a_subtitle_or_series_suffix() {
        // The UK jacket's full title returns zero search results; the work is
        // found without it.
        assert_eq!(
            search_title(
                "Everyone in My Family Has Killed Someone: The most gripping, twisty murder mystery thriller of the year"
            ),
            "Everyone in My Family Has Killed Someone"
        );
        assert_eq!(
            search_title("Everyone in My Family Has Killed Someone: A Novel"),
            "Everyone in My Family Has Killed Someone"
        );
        assert_eq!(
            search_title(
                "Everyone in My Family Has Killed Someone (Everyone in My Family Has Killed Someone, #1)"
            ),
            "Everyone in My Family Has Killed Someone"
        );
        assert_eq!(search_title("The Whisper Man — A Novel"), "The Whisper Man");
    }

    #[test]
    fn the_search_title_keeps_a_short_title_before_a_colon() {
        // Cutting "Dune" out of "Dune: Messiah" would search for the wrong book,
        // exactly as `normalise_title` refuses to do.
        assert_eq!(search_title("Dune: Messiah"), "Dune: Messiah");
        assert_eq!(search_title("Ready Player One"), "Ready Player One");
        assert_eq!(search_title("  Spaced  "), "Spaced");
    }
}
