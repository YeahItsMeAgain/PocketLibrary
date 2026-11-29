//! Internet Archive: an audio catalogue behind two JSON endpoints.
//!
//! `advancedsearch.php` finds items with `mediatype:audio`; `/metadata/<id>`
//! lists the files inside one item. A search row is cheap: it carries the
//! identifier, title, creator, runtime and the item's size. The file list (and
//! therefore whether the item is one `.m4b` or a folder of chapter MP3s) is read
//! when the person chooses a row, which is also when the downloader resolves it.
//!
//! The host is documented, unauthenticated and does not challenge a plain
//! request. Like every provider here it is user-initiated: one search per tap,
//! no background crawl.

use std::time::Duration;

use serde::Deserialize;
use url::Url;
use wreq_util::Emulation;

use crate::error::{Error, Result};

use super::SearchPage;
use super::audio_cover::{self, AudioCoverCache};
use super::parse::{AudioPart, LibgenResult, MediaKind, SearchQuery};
use super::rank_results;
use super::{CoverSize, ResultCover};

/// The production host. Tests point `with_base` at a local fake.
pub const ARCHIVE_BASE: &str = "https://archive.org";
/// Stable provider id for source reports and settings.
pub const PROVIDER_ID: &str = "archive";
/// Human label for attribution.
pub const PROVIDER_LABEL: &str = "Internet Archive";
/// Rows requested per page; matches the other catalogues so pagers line up.
pub const PAGE_SIZE: u32 = 25;

/// One search client. It holds no catalogue state and can live beside the
/// Libgen and Memory of the World providers.
pub struct ArchiveProvider {
    client: wreq::Client,
    base: String,
    host: String,
    covers: AudioCoverCache,
}

impl ArchiveProvider {
    /// Production provider.
    pub fn new() -> Result<Self> {
        Self::with_base(ARCHIVE_BASE)
    }

    /// A provider pointed at another base. Tests use a local fake server.
    pub fn with_base(base: impl Into<String>) -> Result<Self> {
        let base = base.into().trim_end_matches('/').to_owned();
        let parsed = Url::parse(&base).map_err(|_| Error::AudioSourceUnavailable {
            message: "the Internet Archive base URL is invalid".to_owned(),
        })?;
        let host = parsed[url::Position::BeforeHost..url::Position::AfterPort].to_owned();
        let client = wreq::Client::builder()
            .emulation(Emulation::Chrome136)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (archive_client): {error}");
                Error::Offline
            })?;
        Ok(Self {
            client,
            base,
            host,
            covers: AudioCoverCache::default(),
        })
    }

    /// The configured host, e.g. `archive.org`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Search one page of audio items.
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        query.validate()?;
        let Some(q) = search_q(query) else {
            return Ok(self.empty_page(query));
        };
        let url = self.search_url(&q, query.page.max(1));

        let response =
            self.client
                .get(url)
                .send()
                .await
                .map_err(|error| Error::AudioSourceUnavailable {
                    message: error.to_string(),
                })?;
        let status = response.status();
        if !status.is_success() {
            return Err(Error::AudioSourceUnavailable {
                message: format!("the archive answered HTTP {}", status.as_u16()),
            });
        }
        let body = response
            .text()
            .await
            .map_err(|error| Error::AudioSourceUnavailable {
                message: error.to_string(),
            })?;
        let raw: RawResponse =
            serde_json::from_str(&body).map_err(|error| Error::AudioSourceUnavailable {
                message: format!("the search JSON changed shape: {error}"),
            })?;

        let docs = raw.response.docs;
        let before = docs.len();
        let mut results: Vec<LibgenResult> = docs
            .iter()
            .filter_map(|doc| self.map_doc(doc, query))
            .collect();
        results.retain(|row| query.matches_filters(row));
        rank_results(&mut results, query);

        let total = raw.response.num_found;
        Ok(SearchPage {
            filters_applied: results.len() != before,
            results,
            page: query.page.max(1),
            per_page: PAGE_SIZE,
            total,
            total_is_exact: true,
            on_page_before_filters: before,
            rows_returned: before,
            unsupported_rows: 0,
            source_mirror: self.host.clone(),
            health: Vec::new(),
            sources: Vec::new(),
        })
    }

    /// True for a key produced by this provider (`ia:<identifier>`).
    pub fn is_result_key(key: &str) -> bool {
        key.starts_with("ia:")
    }

    /// The identifier behind an `ia:` key.
    pub fn identifier(key: &str) -> Option<&str> {
        key.strip_prefix("ia:").filter(|id| !id.is_empty())
    }

    /// The Archive's own item thumbnail, e.g.
    /// `https://archive.org/services/img/readyplayerone`.
    fn cover_url(&self, identifier: &str) -> Option<String> {
        let mut url = Url::parse(&self.base).ok()?;
        {
            let mut segments = url.path_segments_mut().ok()?;
            segments
                .clear()
                .push("services")
                .push("img")
                .push(identifier);
        }
        Some(url.to_string())
    }

    /// Resolve one Archive row's jacket. Only `/services/img/` on the
    /// configured host is fetched; the WebView supplies this value.
    pub async fn cover(&self, key: &str, cover_url: Option<&str>, size: CoverSize) -> ResultCover {
        if !Self::is_result_key(key) {
            return ResultCover::None;
        }
        let Some(url) = cover_url.and_then(|url| self.trusted_cover_url(url)) else {
            return ResultCover::None;
        };
        let cache_key = audio_cover::cache_key(key, size);
        if let Some(cached) = self.covers.get(&cache_key) {
            return cached;
        }
        let answer = audio_cover::fetch(&self.client, &url, &self.host).await;
        self.covers.put(cache_key, &answer);
        answer
    }

    fn trusted_cover_url(&self, raw: &str) -> Option<String> {
        let url = Url::parse(raw).ok()?;
        let base = Url::parse(&self.base).ok()?;
        if url.origin() != base.origin() || !url.path().starts_with("/services/img/") {
            return None;
        }
        Some(url.to_string())
    }

    fn map_doc(&self, doc: &RawDoc, query: &SearchQuery) -> Option<LibgenResult> {
        let identifier = doc.identifier.trim();
        let title = doc.title.first().map(String::as_str).unwrap_or("");
        if identifier.is_empty() || title.trim().is_empty() {
            return None;
        }
        // `mediatype:audio` also covers songs and podcasts. The archive labels
        // music collections and subjects itself, and a track-shaped title is
        // the fallback for an unlabelled upload.
        if super::audio_quality::archive_looks_like_music(&doc.collection, &doc.subject, title) {
            return None;
        }
        let duration_seconds = doc.runtime.as_deref().and_then(parse_runtime);
        let size_bytes = doc.item_size.as_deref().and_then(parse_number);
        // A known short duration or a known tiny item is not an audiobook,
        // even when the title matches exactly. Unknown evidence is kept and
        // ranked lower rather than hidden.
        if super::audio_quality::audio_evidence(duration_seconds, size_bytes)
            == super::audio_quality::AudioEvidence::Rejected
        {
            return None;
        }
        let size_text = size_bytes.map(human_size).unwrap_or_default();
        let metadata_url = format!("{}/metadata/{identifier}", self.base);
        Some(LibgenResult {
            md5: format!("ia:{identifier}"),
            title: title.trim().to_owned(),
            authors: doc.creator.clone(),
            publisher: None,
            year: doc.date.as_deref().and_then(year_from_date),
            language: doc.language.first().cloned(),
            pages: None,
            size_text,
            size_bytes,
            // The exact shape (one container or a folder of chapters) is known
            // only after `/metadata/<id>`, so the row says "audio" for now.
            extension: "audio".to_owned(),
            file_id: None,
            cover_url: self.cover_url(identifier),
            source: self.host.clone(),
            mirrors: vec![super::MirrorLink {
                label: "Internet Archive".to_owned(),
                url: metadata_url,
            }],
            media: MediaKind::File,
            duration_seconds,
            bitrate_kbps: None,
            parts: Vec::<AudioPart>::new(),
            infohash: None,
            trackers: Vec::new(),
            narrator: None,
        })
        .filter(|row| query.matches_filters(row))
    }

    fn search_url(&self, q: &str, page: u32) -> String {
        let mut url = Url::parse(&format!("{}/advancedsearch.php", self.base))
            .expect("the base URL was parsed at construction");
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", q);
            for field in [
                "identifier",
                "title",
                "creator",
                "runtime",
                "downloads",
                "item_size",
                "collection",
                "subject",
                "language",
                "date",
            ] {
                pairs.append_pair("fl[]", field);
            }
            pairs.append_pair("sort[]", "downloads desc");
            pairs.append_pair("rows", &PAGE_SIZE.to_string());
            pairs.append_pair("page", &page.to_string());
            pairs.append_pair("output", "json");
        }
        url.to_string()
    }

    fn empty_page(&self, query: &SearchQuery) -> SearchPage {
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
            source_mirror: self.host.clone(),
            health: Vec::new(),
            sources: Vec::new(),
        }
    }
}

/// Build the archive query. A title and an author are both ANDed, so a
/// same-titled work by someone else does not sneak in. Language and the year
/// range are expressed with the archive's own fields; format is not, because
/// this route only asks for audio.
fn search_q(query: &SearchQuery) -> Option<String> {
    let title = query.title.trim();
    let author = query.author.trim();
    if title.is_empty() && author.is_empty() {
        return None;
    }
    let mut parts = vec!["mediatype:audio".to_owned()];
    if !title.is_empty() {
        parts.push(format!("title:(\"{}\")", escape(title)));
    }
    if !author.is_empty() {
        parts.push(format!("creator:(\"{}\")", escape(author)));
    }
    let language = query.language.trim();
    if !language.is_empty() {
        let terms: Vec<String> = archive_language_terms(language)
            .iter()
            .map(|term| format!("\"{term}\""))
            .collect();
        if !terms.is_empty() {
            parts.push(format!("language:({})", terms.join(" OR ")));
        }
    }
    if query.year_from.is_some() || query.year_to.is_some() {
        let from = query.year_from.unwrap_or(1000);
        let to = query.year_to.unwrap_or(2100);
        parts.push(format!("date:[{from}-01-01 TO {to}-12-31]"));
    }
    Some(parts.join(" AND "))
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The archive stores languages as English names or ISO codes depending on the
/// uploader. Asking for both spellings keeps a language filter from silently
/// emptying the page.
fn archive_language_terms(language: &str) -> Vec<&'static str> {
    match language.trim().to_ascii_lowercase().as_str() {
        "english" | "en" | "eng" => vec!["English", "eng"],
        "french" | "fr" | "fre" | "fra" => vec!["French", "fre", "fra"],
        "german" | "de" | "ger" | "deu" => vec!["German", "ger", "deu"],
        "spanish" | "es" | "spa" => vec!["Spanish", "spa"],
        "italian" | "it" | "ita" => vec!["Italian", "ita"],
        "russian" | "ru" | "rus" => vec!["Russian", "rus"],
        "portuguese" | "pt" | "por" => vec!["Portuguese", "por"],
        _ => vec![],
    }
}

fn parse_runtime(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let mut seconds = 0u64;
    let mut seen = false;
    for part in value.split(':') {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        let number: f64 = part.parse().ok()?;
        seconds = seconds.saturating_mul(60).saturating_add(number as u64);
        seen = true;
    }
    seen.then_some(seconds)
}

fn parse_number(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(number) = value.parse::<u64>() {
        return Some(number);
    }
    value
        .parse::<f64>()
        .ok()
        .map(|number| number.max(0.0) as u64)
}

fn year_from_date(value: &str) -> Option<u16> {
    let value = value.trim();
    let year: u16 = value.get(0..4)?.parse().ok()?;
    (1000..=2100).contains(&year).then_some(year)
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{:.0} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{} KB", (bytes + 500) / 1_000)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Debug, Deserialize)]
struct RawResponse {
    response: RawPage,
}

#[derive(Debug, Deserialize)]
struct RawPage {
    #[serde(default, rename = "numFound")]
    num_found: u64,
    #[serde(default)]
    docs: Vec<RawDoc>,
}

#[derive(Debug, Deserialize)]
struct RawDoc {
    #[serde(default)]
    identifier: String,
    #[serde(default, deserialize_with = "string_list")]
    title: Vec<String>,
    #[serde(default, deserialize_with = "string_list")]
    creator: Vec<String>,
    #[serde(default, deserialize_with = "optional_string")]
    runtime: Option<String>,
    #[serde(default, deserialize_with = "optional_string")]
    item_size: Option<String>,
    #[serde(default, deserialize_with = "string_list")]
    language: Vec<String>,
    #[serde(default, deserialize_with = "string_list")]
    collection: Vec<String>,
    #[serde(default, deserialize_with = "string_list")]
    subject: Vec<String>,
    #[serde(default, deserialize_with = "optional_string")]
    date: Option<String>,
}

/// A JSON field that the archive sometimes sends as a string and sometimes as
/// an array of strings.
fn string_list<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        One(String),
        Many(Vec<String>),
    }
    let value = Option::<Either>::deserialize(deserializer)?;
    Ok(match value {
        Some(Either::One(value)) => vec![value],
        Some(Either::Many(values)) => values,
        None => Vec::new(),
    })
}

fn optional_string<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        One(String),
        Number(f64),
    }
    Ok(
        Option::<Either>::deserialize(deserializer)?.map(|value| match value {
            Either::One(value) => value,
            Either::Number(value) => value.to_string(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_is_parsed_from_hours_minutes_seconds() {
        assert_eq!(parse_runtime("1:12:14"), Some(4334));
        assert_eq!(parse_runtime("06:31"), Some(391));
        assert_eq!(parse_runtime("42"), Some(42));
        assert_eq!(parse_runtime(""), None);
        assert_eq!(parse_runtime("n.d."), None);
    }

    #[test]
    fn the_query_maps_every_field_the_archive_honours() {
        let query = SearchQuery {
            title: "The Art of War".into(),
            author: "Sun Tzu".into(),
            language: "English".into(),
            year_from: Some(2006),
            year_to: Some(2008),
            media: super::super::parse::MediaFilter::Audio,
            ..SearchQuery::default()
        };
        let q = search_q(&query).expect("query");
        assert!(q.starts_with("mediatype:audio AND "));
        assert!(q.contains("title:(\"The Art of War\")"));
        assert!(q.contains("creator:(\"Sun Tzu\")"));
        assert!(q.contains("language:(\"English\" OR \"eng\")"));
        assert!(q.contains("date:[2006-01-01 TO 2008-12-31]"));
    }

    #[test]
    fn music_and_short_items_are_excluded_even_on_an_exact_title() {
        let provider = ArchiveProvider::with_base("https://archive.org").expect("provider");
        let query = SearchQuery {
            title: "Ready Player One".into(),
            media: super::super::parse::MediaFilter::Audio,
            ..SearchQuery::default()
        };
        let doc = |fields: &str| -> RawDoc {
            serde_json::from_str(&format!(
                r#"{{"identifier":"x","title":["Ready Player One"]{fields}}}"#
            ))
            .expect("doc")
        };
        assert!(
            provider
                .map_doc(&doc(r#","runtime":"3:10","item_size":"8000000""#), &query)
                .is_none(),
            "a three-minute exact title is not a book"
        );
        assert!(
            provider
                .map_doc(&doc(r#","collection":"etree""#), &query)
                .is_none(),
            "a music collection is excluded before the duration test"
        );
        let kept = provider
            .map_doc(&doc(r#","runtime":"2:30:00""#), &query)
            .expect("a long item");
        assert_eq!(kept.duration_seconds, Some(9000));
        let unmeasured = provider
            .map_doc(&doc(""), &query)
            .expect("no size means no proof it is short");
        assert!(unmeasured.size_bytes.is_none());
    }

    #[test]
    fn a_key_round_trips_to_its_identifier() {
        assert!(ArchiveProvider::is_result_key("ia:art_of_war_librivox"));
        assert_eq!(
            ArchiveProvider::identifier("ia:art_of_war_librivox"),
            Some("art_of_war_librivox")
        );
        assert!(!ArchiveProvider::is_result_key("motw:x:epub"));
    }

    #[test]
    fn every_row_carries_the_archive_thumbnail_url() {
        let provider = ArchiveProvider::with_base("https://archive.org").expect("provider");
        assert_eq!(
            provider.cover_url("ready_player_one"),
            Some("https://archive.org/services/img/ready_player_one".to_owned())
        );
        assert!(
            provider
                .trusted_cover_url("https://archive.org/details/ready_player_one")
                .is_none(),
            "only the thumbnail route is a cover"
        );
        assert!(
            provider
                .trusted_cover_url("https://example.com/services/img/x")
                .is_none(),
            "a foreign host is refused"
        );
    }
}
