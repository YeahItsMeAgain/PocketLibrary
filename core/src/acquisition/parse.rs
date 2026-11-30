//! Offline parsing and URL building for the Libgen LG+ search page.
//!
//! The live mirrors serve the same nine-column `#tablelibgen` table. Keeping
//! this module pure makes every parser and pagination test run without a
//! network. Link expansion and cover URLs live in [`super::links`]; this
//! module only turns one page into rows.

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::audio_quality::{AudioEvidence, row_evidence};
use super::links::{absolute, expand_libgen_mirrors, host_label, inline_cover_url, row_cover_url};
use super::mirror::Mirror;
use crate::error::{Error, Result};

pub use super::links::MirrorLink;

/// What kind of thing a search row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    /// A reading file (EPUB or PDF).
    #[default]
    Book,
    /// One audio file that is a whole narration.
    File,
    /// A narration made of several parts in listening order.
    Set,
    /// A BitTorrent download described by an info hash.
    Torrent,
}

/// What media a search should return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaFilter {
    #[default]
    Books,
    Audio,
    Both,
}

/// One downloadable part of a narration, in listening order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioPart {
    /// The part's direct file URL.
    pub url: String,
    /// Alternate URLs for this same part, tried after `url`.
    #[serde(default)]
    pub mirrors: Vec<String>,
    /// Exact byte length when the source declares it.
    #[serde(default)]
    pub bytes: Option<u64>,
    /// Part duration when the source declares it, or the cover's own length.
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// Chapter or part name when the source prints one.
    #[serde(default)]
    pub title: Option<String>,
}

/// A single file row from a Libgen search result, or one row from an audio
/// catalogue. Audio rows carry [`MediaKind`], parts and an implied bitrate;
/// book rows leave those at their defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibgenResult {
    pub md5: String,
    pub title: String,
    pub authors: Vec<String>,
    pub publisher: Option<String>,
    pub year: Option<u16>,
    pub language: Option<String>,
    pub pages: Option<u32>,
    /// Human size exactly as the mirror printed it, e.g. `3 MB`.
    pub size_text: String,
    /// Rounded byte estimate parsed from `size_text`; the download queue will
    /// replace it with the exact `content-length` in ticket 11.
    pub size_bytes: Option<u64>,
    pub extension: String,
    pub file_id: Option<u64>,
    /// Absolute URL of the cover on the answering mirror.
    ///
    /// LG+ search results carry no cover by default, but `covers=on` adds a
    /// leading cover cell with the mirror's own reference (94.8% of rows in the
    /// 498-row audit). When that cell is empty the parser derives the path from
    /// the row's topic badge (`l`, `f`, `r`, `m`, `c`) and md5. Rows with
    /// neither leave this `None`, which is a normal result, not an error.
    #[serde(default)]
    pub cover_url: Option<String>,
    /// Mirror host that produced this row, e.g. `libgen.li`.
    pub source: String,
    pub mirrors: Vec<MirrorLink>,
    /// What this row is: a reading file, one audio file, a set, or a torrent.
    #[serde(default)]
    pub media: MediaKind,
    /// Whole-narration duration when the source declares one.
    #[serde(default)]
    pub duration_seconds: Option<u64>,
    /// Implied average bitrate for an audio row, shown before the download.
    #[serde(default)]
    pub bitrate_kbps: Option<u32>,
    /// Parts in listening order. Empty for a single file or a book.
    #[serde(default)]
    pub parts: Vec<AudioPart>,
    /// The torrent's info hash, for a row that downloads by BitTorrent.
    #[serde(default)]
    pub infohash: Option<String>,
    /// Trackers the torrent metadata declares, for the queue and diagnostics.
    #[serde(default)]
    pub trackers: Vec<String>,
    /// Reader name when the source prints one.
    #[serde(default)]
    pub narrator: Option<String>,
}

impl Default for LibgenResult {
    fn default() -> Self {
        Self {
            md5: String::new(),
            title: String::new(),
            authors: Vec::new(),
            publisher: None,
            year: None,
            language: None,
            pages: None,
            size_text: String::new(),
            size_bytes: None,
            extension: String::new(),
            file_id: None,
            cover_url: None,
            source: String::new(),
            mirrors: Vec::new(),
            media: MediaKind::Book,
            duration_seconds: None,
            bitrate_kbps: None,
            parts: Vec::new(),
            infohash: None,
            trackers: Vec::new(),
            narrator: None,
        }
    }
}

/// A parsed page of results. `total` is the mirror's unfiltered total.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSearchPage {
    pub results: Vec<LibgenResult>,
    pub total: u64,
    pub total_is_exact: bool,
    /// File rows the mirror returned on this page, before any rows were
    /// dropped for an unsupported format.
    pub rows_returned: usize,
    /// Rows dropped because the extension is not EPUB or PDF.
    pub unsupported_rows: usize,
}

/// What a fetched response turned out to contain.
#[derive(Debug)]
pub(crate) enum ParseOutcome {
    Page(ParsedSearchPage),
    /// A genuine zero-result page (valid search, no matching rows).
    Empty,
    /// A Cloudflare / DDoS-Guard interstitial rather than results.
    Challenge,
    /// The page is not a recognisable LG+ search result.
    Unrecognised,
}

/// Fields the user can supply. This is deliberately a structured search: the
/// free-text box is gone because each catalogue mapped it to a different field
/// and an unqualified word was matched far too loosely.
///
/// Only `title` and `author` are sent to every provider. Libgen honours both;
/// Memory of the World and the ipaudio network take one field per request; the
/// Internet Archive honours both, plus language and the year range. Language,
/// format and the year range are also applied to the returned page, so a
/// provider that cannot express a field still narrows honestly here.
///
/// `query`, `publisher`, `isbn` and `md5` remain on the wire for the source
/// discovery paths: an identifier lookup and the Open Library index use them,
/// and they are accepted from older callers and tests even though the desk no
/// longer shows a free-text box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub year_from: Option<u16>,
    #[serde(default)]
    pub year_to: Option<u16>,
    #[serde(default)]
    pub language: String,
    /// `epub`, `pdf`, `audio`, or empty for any. Keep it lowercase.
    #[serde(default)]
    pub format: String,
    /// Books, audio, or both. Defaults to books so older callers are unchanged.
    #[serde(default)]
    pub media: MediaFilter,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub isbn: String,
    #[serde(default)]
    pub md5: String,
    #[serde(default = "first_page")]
    pub page: u32,
}

fn first_page() -> u32 {
    1
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            query: String::new(),
            title: String::new(),
            author: String::new(),
            year_from: None,
            year_to: None,
            language: String::new(),
            format: String::new(),
            media: MediaFilter::Books,
            publisher: String::new(),
            isbn: String::new(),
            md5: String::new(),
            page: first_page(),
        }
    }
}

impl SearchQuery {
    /// True when there is nothing to search for. A filter alone is not a
    /// search: every provider needs a title, an author, or an identifier.
    pub fn is_empty(&self) -> bool {
        [
            &self.query,
            &self.title,
            &self.author,
            &self.publisher,
            &self.md5,
        ]
        .iter()
        .all(|value| value.trim().is_empty())
            && normalize_isbn(&self.isbn).is_empty()
    }

    /// Validate before touching the network.
    pub fn validate(&self) -> Result<()> {
        if self.is_empty() {
            return Err(Error::EmptySearch);
        }
        if self.page == 0 {
            return Err(Error::EmptySearch);
        }
        Ok(())
    }

    /// Language/format/year are not server-side filters on every provider; they
    /// are always applied to the returned page.
    pub fn has_client_filters(&self) -> bool {
        self.media != MediaFilter::Books
            || !self.language.trim().is_empty()
            || !self.format.trim().is_empty()
            || self.year_from.is_some()
            || self.year_to.is_some()
    }

    /// Whether this search wants audio rows.
    pub fn wants_audio(&self) -> bool {
        matches!(self.media, MediaFilter::Audio | MediaFilter::Both)
    }

    /// Whether this search wants reading-file rows.
    pub fn wants_books(&self) -> bool {
        matches!(self.media, MediaFilter::Books | MediaFilter::Both)
    }

    /// Apply the filters a catalogue does not express. A result with an
    /// unknown year is dropped when a year range was requested, because it
    /// cannot be proven to belong in the range.
    pub fn matches_filters(&self, result: &LibgenResult) -> bool {
        let audio_result = result.media != MediaKind::Book;
        if audio_result && !self.wants_audio() {
            return false;
        }
        if !audio_result && !self.wants_books() {
            return false;
        }
        if !self.format.trim().is_empty() {
            let wanted = self.format.trim().to_ascii_lowercase();
            if wanted == "audio" {
                if !audio_result {
                    return false;
                }
            } else if audio_result || result.extension.to_ascii_lowercase() != wanted {
                return false;
            }
        }
        if !self.language.trim().is_empty()
            && !language_matches(&self.language, result.language.as_deref())
        {
            return false;
        }
        if self.year_from.is_some() || self.year_to.is_some() {
            let Some(year) = result.year else {
                return false;
            };
            if self.year_from.is_some_and(|from| year < from) {
                return false;
            }
            if self.year_to.is_some_and(|to| year > to) {
                return false;
            }
        }
        true
    }
}

pub(crate) fn language_matches(wanted: &str, actual: Option<&str>) -> bool {
    let Some(actual) = actual else {
        return false;
    };
    let wanted = wanted.trim().to_ascii_lowercase();
    let actual = actual.trim().to_ascii_lowercase();
    if wanted == actual {
        return true;
    }
    // Accept ISO-ish codes for the common cases without pretending to be a
    // full language table.
    match wanted.as_str() {
        "en" | "eng" => actual.starts_with("english"),
        "fr" | "fre" | "fra" => actual.starts_with("french"),
        "de" | "ger" | "deu" => actual.starts_with("german"),
        "es" | "spa" => actual.starts_with("spanish"),
        "it" | "ita" => actual.starts_with("italian"),
        "ru" | "rus" => actual.starts_with("russian"),
        "pt" | "por" => actual.starts_with("portuguese"),
        _ => false,
    }
}

/// Put the rows that answer the user's words first.
///
/// LG+ has no relevance order. The index bridge narrows the candidate set to
/// one work, but translations of that work and ISBN collisions can still lead
/// the page. This score is deliberately small and deterministic: title
/// coverage outranks author coverage, an exact or prefix title match wins, and
/// the requested language and EPUB break the remaining ties.
///
/// Text is compared after case, accent and punctuation folding, so `Pokémon:`
/// matches `pokemon` and `Dune:` matches `dune`.
///
/// Audio rows carry one more tiebreak: within an equal score, a measured
/// narration sits above one whose provider reported no length or size, and a
/// row known to be too short sits last. That only separates equally relevant
/// rows: it never lifts an unmeasured audiobook above a closer title, and it
/// never hides a row (the runtime floor lives in [`SearchQuery::matches_filters`]
/// and the providers' own evidence checks).
pub(crate) fn rank_results(results: &mut [LibgenResult], query: &SearchQuery) {
    let title_text = if !query.title.trim().is_empty() {
        query.title.as_str()
    } else if !query.query.trim().is_empty() {
        query.query.as_str()
    } else {
        // An author-only search ranks the name it was given.
        query.author.as_str()
    };
    let title_terms = words(title_text);
    let author_terms = words(&query.author);
    let language = query.language.trim();
    if title_terms.is_empty() && author_terms.is_empty() && language.is_empty() {
        return;
    }
    results.sort_by_key(|result| {
        (
            std::cmp::Reverse(score(result, &title_terms, &author_terms, language)),
            evidence_rank(result),
        )
    });
}

/// Books are always verified. Audio rows the provider could not measure rank
/// below measured ones, and a row known to be too short ranks last; none are
/// hidden by the ranking itself.
fn evidence_rank(result: &LibgenResult) -> u8 {
    if result.media == MediaKind::Book {
        return 0;
    }
    match row_evidence(result) {
        AudioEvidence::Verified => 0,
        AudioEvidence::Unknown => 1,
        AudioEvidence::Rejected => 2,
    }
}

fn score(
    result: &LibgenResult,
    title_terms: &[String],
    author_terms: &[String],
    language: &str,
) -> u32 {
    let title = words(&result.title).join(" ");
    let authors = words(&result.authors.join(" ")).join(" ");
    let wanted = title_terms.join(" ");
    let mut score = 0;
    if !wanted.is_empty() {
        if title == wanted {
            score += 1_000;
        } else if title.starts_with(&wanted) {
            score += 500;
        }
        if title_terms.iter().all(|term| title.contains(term.as_str())) {
            score += 200;
        }
        score += 40
            * title_terms
                .iter()
                .filter(|term| title.contains(term.as_str()))
                .count() as u32;
    }
    score += 30
        * author_terms
            .iter()
            .filter(|term| authors.contains(term.as_str()))
            .count() as u32;
    if !language.is_empty() && language_matches(language, result.language.as_deref()) {
        // A tiebreaker, never stronger than a title term: a translation of the
        // right book still beats an unrelated book in the right language.
        score += 100;
    }
    if result.extension.eq_ignore_ascii_case("epub") {
        score += 10;
    }
    if result.year.is_some() {
        score += 2;
    }
    score
}

/// Case-, accent- and punctuation-insensitive words, so `Dune:` and `dune`
/// compare equal and `Pokémon` folds to `pokemon`.
fn words(value: &str) -> Vec<String> {
    let lowered: String = value
        .nfkd()
        .filter(|character| !unicode_normalization::char::is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect();
    let mut out = String::with_capacity(lowered.len());
    let mut space = false;
    for character in lowered.chars() {
        if character.is_alphanumeric() {
            out.push(character);
            space = false;
        } else if !space && !out.is_empty() {
            out.push(' ');
            space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.split_whitespace().map(str::to_owned).collect()
}

/// Build `GET /index.php` for one page of results.
///
/// `publisher` and `ISBN` are folded in where LG+ supports them. `columns[]`
/// scopes the terms to title/author/publisher, which is the only server-side
/// field filtering the mirror honours. Language, format and the year range are
/// applied after parsing, because LG+ has no column for them.
///
/// A title or author search always sends `columns[]=t&columns[]=a`: leaving
/// `columns[]` off makes LG+ search every field, including year and publisher,
/// which turns `1984` into hundreds of thousands of rows. An MD5 lookup uses
/// `gmode=1`; an ISBN batch uses `columns[]=i`, where `|` means OR.
///
/// Text searches also restrict `topics[]` to the book topics (Libgen, Fiction,
/// Fiction RUS). LG+ otherwise includes comics, magazines, standards and
/// scientific articles, and the parser has to discard those rows because the
/// app only opens EPUB and PDF.
pub fn search_url(base: &str, query: &SearchQuery) -> String {
    let mut params: Vec<(String, String)> = Vec::new();

    let md5 = query.md5.trim().to_ascii_lowercase();
    let isbn = isbn_batch(&query.isbn);
    if !md5.is_empty() {
        params.push(("req".into(), format!("md5:{md5}")));
        params.push(("gmode".into(), "1".into()));
    } else if !isbn.is_empty() {
        params.push(("req".into(), isbn));
        params.push(("columns[]".into(), "i".into()));
    } else {
        let has_query = !query.query.trim().is_empty();
        let mut terms: Vec<String> = Vec::new();
        if !query.title.trim().is_empty() {
            terms.push(query.title.trim().to_owned());
        }
        if !query.author.trim().is_empty() {
            terms.push(query.author.trim().to_owned());
        }
        if !query.publisher.trim().is_empty() {
            terms.push(query.publisher.trim().to_owned());
        }
        if has_query {
            terms.push(query.query.trim().to_owned());
        }
        params.push(("req".into(), terms.join(" ")));

        let mut columns: Vec<&str> = Vec::new();
        if !query.title.trim().is_empty() || has_query {
            columns.push("t");
        }
        if !query.author.trim().is_empty() || has_query {
            columns.push("a");
        }
        if !query.publisher.trim().is_empty() {
            columns.push("p");
        }
        for column in columns {
            params.push(("columns[]".into(), column.into()));
        }

        for topic in ["l", "f", "r"] {
            params.push(("topics[]".into(), topic.into()));
        }
    }

    params.push(("res".into(), "25".into()));
    if query.page > 1 {
        params.push(("page".into(), query.page.to_string()));
    }
    // LG+'s "Show Covers" switch. It adds a leading cover cell to every row
    // (making 10 cells instead of 9) and ~4.8 KB of `<img>` markup per page.
    // The parser tolerates both shapes; leaving the flag off would also lose
    // the mirror's own cover URL and force a badge-derived guess.
    params.push(("covers".into(), "on".into()));

    let encoded = params
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}/index.php?{encoded}", base.trim_end_matches('/'))
}

/// ISBNs are printed with hyphens on the book and pasted with them, but LG+
/// only matches the bare digits (plus a trailing `X`). Keep alphanumerics and
/// drop spaces, hyphens and the various dash characters.
pub(crate) fn normalize_isbn(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

/// LG+ treats `|` as OR inside `columns[]=i`, so one request can ask for every
/// edition ISBN Open Library returned. A single ISBN keeps its old shape; the
/// separators are the only change.
pub(crate) fn isbn_batch(value: &str) -> String {
    value
        .split('|')
        .map(normalize_isbn)
        .filter(|isbn| !isbn.is_empty())
        .collect::<Vec<_>>()
        .join("|")
}

/// RFC 3986 form encoding; spaces become `+` like the Libgen search form.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn challenge_markers(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("cf-mitigated")
        || lower.contains("<title>just a moment")
        || lower.contains("ddos-guard")
        || lower.contains("attention required! | cloudflare")
        || lower.contains("enable javascript and cookies to continue")
}

fn looks_empty(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("no files found")
        || lower.contains("nothing found")
        || lower.contains("no results found")
}

/// Parse a search response. `base` is used to make relative mirror links
/// absolute and to label the source host. `active_mirrors` is the compiled
/// list plus any discovered hosts, in the order the acquisition layer tries
/// them; only a host in that list may be expanded into per-mirror links.
pub(crate) fn parse_search_page(body: &str, base: &str, active_mirrors: &[Mirror]) -> ParseOutcome {
    if challenge_markers(body) {
        return ParseOutcome::Challenge;
    }

    let document = Html::parse_document(body);
    let table_selector = Selector::parse("#tablelibgen").expect("static selector");
    let Some(table) = document.select(&table_selector).next() else {
        if looks_empty(body) {
            return ParseOutcome::Empty;
        }
        return ParseOutcome::Unrecognised;
    };

    let tbody_selector = Selector::parse("tbody tr").expect("static selector");
    let row_selector = Selector::parse("tr").expect("static selector");
    let cell_selector = Selector::parse("td").expect("static selector");
    let anchor_selector = Selector::parse("a").expect("static selector");
    let badge_selector = Selector::parse("span.badge-secondary").expect("static selector");
    let image_selector = Selector::parse("img").expect("static selector");

    let rows: Vec<_> = {
        let body_rows: Vec<_> = table.select(&tbody_selector).collect();
        if body_rows.is_empty() {
            table
                .select(&row_selector)
                .filter(|row| row.select(&cell_selector).count() >= 9)
                .collect()
        } else {
            body_rows
        }
    };

    let host = host_label(base);
    let mut results = Vec::new();
    let mut rows_returned = 0usize;
    let mut unsupported_rows = 0usize;
    for row in rows {
        let cells: Vec<_> = row.select(&cell_selector).collect();
        if cells.len() < 9 {
            continue;
        }
        // `covers=on` prepends one cover cell, so the same nine fields shift to
        // 1..=9. Both shapes must parse: a flag that silently empties every
        // result is the worst possible regression here.
        let offset = usize::from(cells.len() >= 10);
        rows_returned += 1;

        let title_cell = &cells[offset];
        let title = title_cell
            .select(&anchor_selector)
            .next()
            .map(|anchor| normalize(&anchor.text().collect::<String>()))
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| normalize(&title_cell.text().collect::<String>()));

        let authors = normalize(&cells[offset + 1].text().collect::<String>())
            .split(';')
            .map(|author| author.trim().to_owned())
            .filter(|author| !author.is_empty())
            .collect::<Vec<_>>();

        let publisher = text_of(&cells[offset + 2]);
        let year = parse_year(text_of(&cells[offset + 3]).as_deref().unwrap_or(""));
        let language = text_of(&cells[offset + 4]);
        let pages = parse_pages(text_of(&cells[offset + 5]).as_deref().unwrap_or(""));
        let size_cell = &cells[offset + 6];
        let size_text = normalize(&size_cell.text().collect::<String>());
        let file_id = size_cell
            .select(&anchor_selector)
            .next()
            .and_then(|anchor| anchor.value().attr("href"))
            .and_then(parse_file_id);
        let extension =
            normalize(&cells[offset + 7].text().collect::<String>()).to_ascii_lowercase();

        if title.is_empty() {
            continue;
        }
        if !matches!(extension.as_str(), "epub" | "pdf") {
            unsupported_rows += 1;
            continue;
        }

        let mut md5 = None;
        let mut links = Vec::new();
        for anchor in cells[offset + 8].select(&anchor_selector) {
            let Some(href) = anchor.value().attr("href") else {
                continue;
            };
            // Only the LG+ ads.php endpoint is an in-app acquisition path.
            // Randombook, libgen.pw, libgen.me and Anna's Archive are dropped.
            if !href.contains("ads.php") {
                continue;
            }
            let url = absolute(base, href);
            if md5.is_none() {
                md5 = parse_md5(href);
            }
            if links.iter().any(|link: &MirrorLink| link.url == url) {
                continue;
            }
            let label = host_label(&url);
            links.push(MirrorLink { label, url });
        }

        let Some(md5) = md5 else {
            continue;
        };
        expand_libgen_mirrors(&mut links, base, &md5, active_mirrors);
        // Prefer the mirror's own cover reference; fall back to the badge path
        // when the cover cell is empty (the row may still have a cover whose
        // record simply was not rendered with one).
        let cover_url = if offset == 1 {
            inline_cover_url(&cells[0], &image_selector, base)
        } else {
            None
        }
        .or_else(|| row_cover_url(title_cell, &badge_selector, base, &md5));

        results.push(LibgenResult {
            md5,
            title,
            authors,
            publisher,
            year,
            language,
            pages,
            size_text: size_text.clone(),
            size_bytes: parse_size(&size_text),
            extension,
            file_id,
            cover_url,
            source: host.clone(),
            mirrors: links,
            ..LibgenResult::default()
        });
    }

    let parsed_total = parse_total(body);
    let total_is_exact = parsed_total.is_some();
    let total = parsed_total.unwrap_or(results.len() as u64);

    if results.is_empty() && rows_returned == 0 && (!total_is_exact || total == 0) {
        return ParseOutcome::Empty;
    }

    ParseOutcome::Page(ParsedSearchPage {
        results,
        total,
        total_is_exact,
        rows_returned,
        unsupported_rows,
    })
}

fn text_of(cell: &scraper::ElementRef<'_>) -> Option<String> {
    let text = normalize(&cell.text().collect::<String>());
    (!text.is_empty()).then_some(text)
}

pub(crate) fn normalize(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_year(value: &str) -> Option<u16> {
    let digits: String = value
        .chars()
        .skip_while(|ch| !ch.is_ascii_digit())
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    let year = digits.parse::<u16>().ok()?;
    (1000..=2100).contains(&year).then_some(year)
}

fn parse_pages(value: &str) -> Option<u32> {
    let digits: String = value.chars().filter(|ch| ch.is_ascii_digit()).collect();
    let pages = digits.parse::<u32>().ok()?;
    (pages > 0).then_some(pages)
}

fn parse_file_id(href: &str) -> Option<u64> {
    let start = href.find("id=")? + 3;
    href[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()
}

fn parse_md5(href: &str) -> Option<String> {
    let start = href.find("md5=")? + 4;
    let candidate: String = href[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_hexdigit())
        .collect();
    (candidate.len() == 32).then(|| candidate.to_ascii_lowercase())
}

fn parse_size(text: &str) -> Option<u64> {
    let lower = text.trim().to_ascii_lowercase().replace(',', ".");
    let number: String = lower
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect();
    let value = number.parse::<f64>().ok()?;
    let multiplier = if lower.contains("gb") {
        1_000_000_000.0
    } else if lower.contains("mb") {
        1_000_000.0
    } else if lower.contains("kb") {
        1_000.0
    } else {
        1.0
    };
    let bytes = (value * multiplier).round();
    (bytes > 0.0).then_some(bytes as u64)
}

fn parse_total(body: &str) -> Option<u64> {
    // The badge is `Files <span class="badge badge-primary">43</span>`.
    // Search for that exact shape; "Files" also appears in the navigation and
    // the search-form labels.
    let index = body.find("Files <span")?;
    let rest = &body[index..];
    let open = rest.find('>')?;
    let after = &rest[open + 1..];
    let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_spaces_and_brackets() {
        assert_eq!(encode("Rock Paper"), "Rock+Paper");
        assert_eq!(encode("columns[]"), "columns%5B%5D");
    }

    #[test]
    fn title_author_page_url() {
        let query = SearchQuery {
            title: "Rock Paper Scissors".into(),
            author: "Alice Feeney".into(),
            page: 2,
            ..SearchQuery::default()
        };
        let url = search_url("https://libgen.bz", &query);
        assert!(url.contains("req=Rock+Paper+Scissors+Alice+Feeney"));
        assert!(url.contains("columns%5B%5D=t"));
        assert!(url.contains("columns%5B%5D=a"));
        assert!(url.contains("topics%5B%5D=l"));
        assert!(url.contains("topics%5B%5D=f"));
        assert!(url.contains("topics%5B%5D=r"));
        assert!(url.ends_with("res=25&page=2&covers=on"));
    }

    #[test]
    fn an_author_only_search_sends_only_the_author_column() {
        let query = SearchQuery {
            author: "Alice Feeney".into(),
            ..SearchQuery::default()
        };
        let url = search_url("https://libgen.li/", &query);
        assert!(url.contains("req=Alice+Feeney"));
        assert!(url.contains("columns%5B%5D=a"));
        assert!(!url.contains("columns%5B%5D=t"));
    }

    #[test]
    fn a_filter_without_a_title_or_author_is_not_a_search() {
        let query = SearchQuery {
            format: "epub".into(),
            year_from: Some(2000),
            language: "English".into(),
            ..SearchQuery::default()
        };
        assert!(query.is_empty());
        assert!(query.validate().is_err());
    }

    #[test]
    fn the_format_filter_understands_audio_and_book_extensions() {
        let base = |format: &str| SearchQuery {
            title: "Dune".into(),
            format: format.into(),
            media: MediaFilter::Both,
            ..SearchQuery::default()
        };
        let audio = LibgenResult {
            extension: "audio".into(),
            media: MediaKind::File,
            ..LibgenResult::default()
        };
        let epub = LibgenResult {
            extension: "epub".into(),
            ..LibgenResult::default()
        };
        assert!(base("audio").matches_filters(&audio));
        assert!(!base("audio").matches_filters(&epub));
        assert!(base("epub").matches_filters(&epub));
        assert!(base("").matches_filters(&audio));
    }

    #[test]
    fn counts_rows_dropped_for_unsupported_formats() {
        let body = include_str!("../../tests/fixtures/libgen-rock-paper-scissors.html");
        let ParseOutcome::Page(page) = parse_search_page(body, "https://libgen.li", &[]) else {
            panic!("expected a search page");
        };
        assert_eq!(page.rows_returned, 25);
        assert_eq!(page.unsupported_rows, 7);
        assert_eq!(page.results.len(), 18);
    }

    #[test]
    fn parses_human_sizes() {
        assert_eq!(parse_size("3 MB"), Some(3_000_000));
        assert_eq!(parse_size("783 kB"), Some(783_000));
        assert_eq!(parse_size("1.2 GB"), Some(1_200_000_000));
    }

    #[test]
    fn a_covers_on_page_keeps_every_column_aligned() {
        let body = include_str!("../../tests/fixtures/libgen-cover-column.html");
        let ParseOutcome::Page(page) = parse_search_page(body, "https://libgen.li", &[]) else {
            panic!("expected a search page");
        };
        assert_eq!(
            page.results.len(),
            3,
            "the cover cell must not empty search"
        );
        assert_eq!(page.rows_returned, 3);

        let first = &page.results[0];
        assert_eq!(first.title, "Rock Paper Scissors");
        assert_eq!(first.authors, vec!["Alice Feeney"]);
        assert_eq!(first.publisher.as_deref(), Some("HarperCollins Publishers"));
        assert_eq!(first.year, Some(2021));
        assert_eq!(first.extension, "epub");
        assert!(
            first.mirrors.iter().any(|m| m.url.contains("ads.php")),
            "the tenth cell is still the mirrors column"
        );
        assert_eq!(
            first.cover_url.as_deref(),
            Some("https://libgen.li/fictioncovers/3913000/a1423442916f2f3def9517a3bf4dee48.jpg"),
            "the inline _small reference is normalised to the full cover"
        );

        // An empty cover cell still uses the badge's predictable path.
        assert_eq!(
            page.results[1].cover_url.as_deref(),
            Some("https://libgen.li/covers/2365000/521021a784b4928c241fbf1b99dc8d5e.jpg")
        );
        // No badge and no cover cell = no cover URL, not a parse failure.
        assert_eq!(page.results[2].cover_url, None);
        assert_eq!(page.results[2].title, "A Row With No Badge");
    }

    #[test]
    fn an_isbn_batch_survives_normalisation_as_an_or_query() {
        let query = SearchQuery {
            isbn: "978-0-441-17271-9 | 2266320548 | 9780441172719".into(),
            ..SearchQuery::default()
        };
        let url = search_url("https://libgen.li", &query);
        assert!(
            url.contains("req=9780441172719%7C2266320548%7C9780441172719"),
            "{url}"
        );
        assert!(url.contains("columns%5B%5D=i"), "{url}");
    }

    #[test]
    fn a_single_isbn_is_unchanged() {
        let query = SearchQuery {
            isbn: "978-0-00-837100-5".into(),
            ..SearchQuery::default()
        };
        assert!(search_url("https://libgen.li", &query).contains("req=9780008371005&"));
    }

    fn ranked(index: u32, title: &str, authors: &[&str], language: &str) -> LibgenResult {
        LibgenResult {
            md5: format!("md5-{index}"),
            title: title.to_owned(),
            authors: authors.iter().map(|author| (*author).to_owned()).collect(),
            publisher: None,
            year: Some(2021),
            language: Some(language.to_owned()),
            pages: Some(300),
            size_text: "1 MB".to_owned(),
            size_bytes: Some(1_000_000),
            extension: "epub".to_owned(),
            file_id: None,
            cover_url: None,
            source: "libgen.li".to_owned(),
            mirrors: Vec::new(),
            ..LibgenResult::default()
        }
    }

    #[test]
    fn relevance_puts_the_named_book_before_translations_and_collisions() {
        let mut results = vec![
            ranked(
                0,
                "Will Shetterly - Tangled Lands",
                &["Will Shetterly"],
                "English",
            ),
            ranked(1, "Le cycle de Dune 1", &["Frank Herbert"], "French"),
            ranked(
                2,
                "Phra Ajaan Dune Atulo - Gifts He Left Behind",
                &["Atulo"],
                "English",
            ),
            ranked(3, "Dune 1 - Dune", &["Frank Herbert"], "English"),
        ];
        let query = SearchQuery {
            query: "Dune".into(),
            language: "English".into(),
            ..SearchQuery::default()
        };
        rank_results(&mut results, &query);
        assert_eq!(results[0].title, "Dune 1 - Dune");
        assert_eq!(
            results[1].title, "Phra Ajaan Dune Atulo - Gifts He Left Behind",
            "the requested language breaks the title tie"
        );
        assert_eq!(results[2].title, "Le cycle de Dune 1");
        assert_eq!(
            results.last().expect("last").title,
            "Will Shetterly - Tangled Lands"
        );
    }

    #[test]
    fn rank_without_terms_is_stable() {
        let mut results = vec![
            ranked(0, "First", &[], "English"),
            ranked(1, "Second", &[], "English"),
        ];
        rank_results(&mut results, &SearchQuery::default());
        assert_eq!(results[0].title, "First");
        assert_eq!(results[1].title, "Second");
    }

    #[test]
    fn author_terms_lift_the_matching_author() {
        let mut results = vec![
            ranked(0, "Dune", &["Someone Else"], "English"),
            ranked(1, "Dune", &["Frank Herbert"], "English"),
        ];
        let query = SearchQuery {
            title: "Dune".into(),
            author: "Frank Herbert".into(),
            ..SearchQuery::default()
        };
        rank_results(&mut results, &query);
        assert_eq!(results[0].authors, vec!["Frank Herbert"]);
    }

    // --- The audiobook branch's relevance floor -------------------------
    //
    // Moved here from `acquisition::relevance` when ranking folded into the
    // parser with master's Open Library work. They describe the desk's
    // ordering: exact title, then prefix, then loose by word coverage, with
    // audio evidence only separating rows of equal relevance.

    fn row(title: &str, author: &str) -> LibgenResult {
        LibgenResult {
            title: title.to_owned(),
            authors: vec![author.to_owned()],
            ..LibgenResult::default()
        }
    }

    fn title_query(term: &str) -> SearchQuery {
        SearchQuery {
            title: term.to_owned(),
            ..SearchQuery::default()
        }
    }

    fn titles(results: &[LibgenResult]) -> Vec<&str> {
        results.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn exact_then_prefix_then_loose_then_unrelated() {
        let mut results = vec![
            row("S&L Podcast - Ready Player One Kick-off", "Podcast"),
            row("Ready Player Two", "Ernest Cline"),
            row("Ready Player One Ernest Cline", "Ernest Cline"),
            row("Ready Player One", "Ernest Cline"),
        ];
        rank_results(&mut results, &title_query("ready player one"));
        // Among loose rows, one that carries the whole phrase beats one that
        // only shares two words.
        assert_eq!(
            titles(&results),
            vec![
                "Ready Player One",
                "Ready Player One Ernest Cline",
                "S&L Podcast - Ready Player One Kick-off",
                "Ready Player Two",
            ]
        );
    }

    #[test]
    fn case_accents_and_punctuation_do_not_hide_an_exact_title() {
        let mut results = vec![
            row("Pokémon: The Novel", "Author"),
            row("Pokemon The Novel And More", "Author"),
            row("POKEMON THE NOVEL", "Author"),
        ];
        rank_results(&mut results, &title_query("pokemon the novel"));
        // Both spellings normalise to the exact title; the longer title is a
        // prefix match and therefore ranks below them.
        assert_eq!(
            titles(&results),
            vec![
                "Pokémon: The Novel",
                "POKEMON THE NOVEL",
                "Pokemon The Novel And More",
            ]
        );
    }

    #[test]
    fn an_author_only_search_ranks_the_author() {
        let mut results = vec![row("A Book", "Alice Feeney"), row("Another", "Alice")];
        let mut author_query = SearchQuery {
            author: "alice feeney".to_owned(),
            ..SearchQuery::default()
        };
        rank_results(&mut results, &author_query);
        assert_eq!(titles(&results), vec!["A Book", "Another"]);

        // The title field, when present, is what the search is about.
        author_query.title = "another".to_owned();
        rank_results(&mut results, &author_query);
        assert_eq!(titles(&results), vec!["Another", "A Book"]);
    }

    #[test]
    fn ties_keep_the_provider_order_and_audio_rows_rank_like_books() {
        let mut results = vec![
            LibgenResult {
                media: MediaKind::Set,
                duration_seconds: Some(9 * 3600),
                ..row("The Whisper Man", "Alex North")
            },
            LibgenResult {
                media: MediaKind::File,
                duration_seconds: Some(9 * 3600),
                ..row("Ready Player One", "Ernest Cline")
            },
            row("Ready Player One", "Ernest Cline"),
        ];
        rank_results(&mut results, &title_query("ready player one"));
        assert_eq!(
            titles(&results),
            vec!["Ready Player One", "Ready Player One", "The Whisper Man"]
        );
        // The two equal titles retain their original relative order.
        assert_eq!(results[0].media, MediaKind::File);
        assert_eq!(results[1].media, MediaKind::Book);
    }

    #[test]
    fn an_unmeasured_audio_row_ranks_below_a_measured_one_of_the_same_title() {
        let mut results = vec![
            LibgenResult {
                media: MediaKind::File,
                ..row("Ready Player One", "Ernest Cline")
            },
            LibgenResult {
                media: MediaKind::File,
                duration_seconds: Some(9 * 3600),
                ..row("Ready Player One", "Ernest Cline")
            },
        ];
        rank_results(&mut results, &title_query("ready player one"));
        assert_eq!(results[0].duration_seconds, Some(9 * 3600));
        // Still shown: no size is not proof of a song.
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn an_empty_search_leaves_the_page_alone() {
        let mut results = vec![row("B", "Author"), row("A", "Author")];
        rank_results(&mut results, &SearchQuery::default());
        assert_eq!(titles(&results), vec!["B", "A"]);
    }
}
