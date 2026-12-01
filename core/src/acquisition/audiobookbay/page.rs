//! Offline parsing for AudiobookBay search and detail pages.
//!
//! The site wraps field values in styled `<span>`s, so metadata is read from
//! flattened `div.postContent` text with small label scanners rather than from
//! span selectors that change with the theme. Rows can also be hidden in a
//! base64 `div.post.re-ab` card; that card is decoded and parsed as markup, and
//! the outer post is ignored.
//!
//! Nothing here touches the network. The caller supplies a page and a base; a
//! detail page supplies the info hash and trackers, and [`magnet`] builds the
//! link the page never prints.

use std::collections::HashSet;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use scraper::{ElementRef, Html, Selector};
use url::Url;

use crate::error::{Error, Result};

use super::super::parse::SearchQuery;

/// One row as the search page prints it. The hash is not here; it arrives from
/// the detail page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRow {
    pub title: String,
    pub url: String,
    pub format: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub size_text: Option<String>,
    pub size_bytes: Option<u64>,
    pub year: Option<u16>,
    pub language: Option<String>,
    pub authors: Vec<String>,
    pub narrator: Option<String>,
    /// The post's first image, resolved against its page; the site prints the
    /// jacket there. `None` when the post has no image.
    pub cover_url: Option<String>,
}

/// What a search response turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchParse {
    Rows {
        title: String,
        rows: Vec<SearchRow>,
    },
    /// A real answer that listed nothing.
    Empty {
        title: String,
    },
    /// The front page came back instead: the query was silently discarded.
    Dropped {
        title: String,
    },
    Challenge,
    Unrecognised,
}

/// What a detail page says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    pub title: String,
    /// Uppercased, because that is the form a magnet's `xt` uses.
    pub info_hash: String,
    pub trackers: Vec<String>,
    pub format: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub size_text: Option<String>,
    pub size_bytes: Option<u64>,
    pub authors: Vec<String>,
    pub narrator: Option<String>,
    pub year: Option<u16>,
    pub language: Option<String>,
    /// The first image in the post body, resolved against the detail page.
    pub cover_url: Option<String>,
}

/// The lowercased, punctuation-folded term the site will accept.
///
/// One capital letter makes the site return its front page with `200`, so the
/// term is folded before it is sent. `title` wins over `author`: the site's own
/// search box is a title search, and combining title with author over-constrains
/// a catalogue whose rows already carry both.
pub fn search_term(query: &SearchQuery) -> Option<String> {
    let raw = [&query.title, &query.author]
        .into_iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())?;
    let mut folded = String::with_capacity(raw.len());
    let mut pending_space = false;
    for character in raw.chars() {
        if character.is_alphanumeric() {
            for lower in character.to_lowercase() {
                folded.push(lower);
            }
            pending_space = false;
        } else if !pending_space && !folded.is_empty() {
            folded.push(' ');
            pending_space = true;
        }
    }
    let folded = folded.trim().to_owned();
    (!folded.is_empty()).then_some(folded)
}

/// Parse a search page. `term` is the folded query, used only for the title
/// oracle: a real answer names the query, a dropped one is the front page.
pub fn parse_search_page(body: &str, base: &str, term: &str) -> SearchParse {
    if challenge_markers(body) {
        return SearchParse::Challenge;
    }
    let document = Html::parse_document(body);
    let title_selector = Selector::parse("title").expect("static selector");
    let Some(title) = document
        .select(&title_selector)
        .next()
        .map(|element| text_of(&element))
        .filter(|title| !title.is_empty())
    else {
        return SearchParse::Unrecognised;
    };

    let post_selector = Selector::parse("div.post").expect("static selector");
    let mut rows = Vec::new();
    for post in document.select(&post_selector) {
        let row = if post
            .value()
            .classes()
            .any(|class| class.eq_ignore_ascii_case("re-ab"))
        {
            decode_card_row(&post, base)
        } else {
            row_from_post(&post, base)
        };
        if let Some(row) = row {
            rows.push(row);
        }
    }

    let lower_title = title.to_ascii_lowercase();
    let front = super::FRONT_PAGE_TITLE.to_ascii_lowercase();
    let front_page = lower_title == front || lower_title.starts_with(&front);
    if front_page {
        return SearchParse::Dropped { title };
    }
    if rows.is_empty() {
        // A page that answers but whose title neither names the query nor
        // looks like the catalogue is not an honest empty result: it is a
        // redirect shell, a parked page or a changed layout. Report it so the
        // next mirror is tried instead of showing "no results".
        if !term.is_empty() && !title_mentions(&lower_title, term) {
            return SearchParse::Unrecognised;
        }
        return SearchParse::Empty { title };
    }
    SearchParse::Rows { title, rows }
}

/// A base64 `div.post.re-ab` card becomes its own fragment. The fragment owns
/// the decoded markup, so the row is extracted inside this call.
fn decode_card_row(post: &ElementRef<'_>, base: &str) -> Option<SearchRow> {
    let encoded: String = post
        .text()
        .collect::<String>()
        .split_whitespace()
        .collect::<String>();
    let bytes = STANDARD
        .decode(encoded.as_bytes())
        .or_else(|_| STANDARD_NO_PAD.decode(encoded.as_bytes()))
        .ok()?;
    let markup = String::from_utf8(bytes).ok()?;
    let fragment = Html::parse_fragment(&markup);
    let selector = Selector::parse("div.post").ok()?;
    // Jackett wraps the decoded payload in a new `div.post`, which means the
    // payload itself is the post's contents. Accept either shape: a payload
    // that already has the wrapper, or one that starts at `postTitle`.
    if let Some(inner) = fragment.select(&selector).next() {
        return row_from_post(&inner, base);
    }
    row_from_post(&fragment.root_element(), base)
}

fn row_from_post(post: &ElementRef<'_>, base: &str) -> Option<SearchRow> {
    let link_selector = Selector::parse("div.postTitle h2 a").expect("static selector");
    let anchor = post.select(&link_selector).next()?;
    let title = text_of(&anchor);
    if title.is_empty() {
        return None;
    }
    let href = anchor.value().attr("href")?.trim();
    let base_host = Url::parse(base).ok()?.host_str()?.to_ascii_lowercase();
    let url = Url::parse(base).ok()?.join(href).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if url
        .host_str()
        .is_none_or(|host| !host.eq_ignore_ascii_case(&base_host))
    {
        return None;
    }

    let content = flatten(post, "div.postContent");
    let info = flatten(post, "div.postInfo");
    let format = labelled(&content, "Format:").and_then(clean_format);
    let bitrate_kbps = labelled(&content, "Bitrate:").and_then(parse_bitrate);
    let size_text = labelled(&content, "File Size:").map(str::to_owned);
    let size_bytes = size_text.as_deref().and_then(parse_size);
    let year = labelled(&content, "Posted:").and_then(parse_year);
    let language = labelled(&info, "Language:").map(str::to_owned);
    let authors = labelled(&content, "Written by")
        .map(split_authors)
        .unwrap_or_default();
    let narrator = labelled(&content, "Read by").map(clean_narrator);
    let cover_url = post_cover_url(post, url.as_str());
    Some(SearchRow {
        title,
        url: url.to_string(),
        format,
        bitrate_kbps,
        size_text,
        size_bytes,
        year,
        language,
        authors,
        narrator,
        cover_url,
    })
}

/// Parse a detail page's hash, trackers and metadata.
pub fn parse_detail_page(body: &str) -> Result<Detail> {
    parse_detail_page_at(body, "")
}

/// The same parse, with the page URL so a relative jacket image resolves.
pub fn parse_detail_page_at(body: &str, page_url: &str) -> Result<Detail> {
    let document = Html::parse_document(body);
    let title_selector = Selector::parse("div.postTitle h1").expect("static selector");
    let fallback_title_selector = Selector::parse("h1").expect("static selector");
    let title = document
        .select(&title_selector)
        .next()
        .or_else(|| document.select(&fallback_title_selector).next())
        .map(|element| text_of(&element))
        .unwrap_or_default();

    let row_selector = Selector::parse("tr").expect("static selector");
    let cell_selector = Selector::parse("td").expect("static selector");
    let mut info_hash = None;
    let mut trackers = Vec::new();
    let mut combined_size = None;
    for row in document.select(&row_selector) {
        let cells: Vec<_> = row.select(&cell_selector).collect();
        if cells.len() < 2 {
            continue;
        }
        // The download row carries a hidden third cell, so the value is the
        // first non-empty cell after the label, not `:last-child`. A spacer
        // cell before the value is normal on the live table.
        let label = text_of(&cells[0]);
        let label = label.trim_end_matches(':').trim();
        let value = cells
            .iter()
            .skip(1)
            .map(|cell| text_of(cell))
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        if label.eq_ignore_ascii_case("Info Hash") {
            info_hash = Some(normalise_hash(&value)?);
        } else if label.eq_ignore_ascii_case("Tracker")
            || label.eq_ignore_ascii_case("Announce URL")
        {
            push_tracker(&mut trackers, &value);
        } else if label.eq_ignore_ascii_case("Combined File Size") && !value.is_empty() {
            combined_size = Some(value);
        }
    }
    let Some(info_hash) = info_hash else {
        return Err(Error::AudioSourceUnavailable {
            message: "the AudiobookBay detail page printed no info hash".to_owned(),
        });
    };

    let content = flatten_document(&document, "div.postContent");
    let info = flatten_document(&document, "div.postInfo");
    let format = labelled(&content, "Format:").and_then(clean_format);
    // The detail body writes `Bit Rate:` with a space; older posts and the
    // search blurb write `Bitrate:`. Both are the same field.
    let bitrate_kbps = labelled(&content, "Bitrate:")
        .or_else(|| labelled(&content, "Bit Rate:"))
        .and_then(parse_bitrate);
    // The table's own cell is the authority: the search blurb can contain a
    // trailing tips block whose "Combined File Size:" contains the substring
    // "File Size:", and a naive label scan would run into it.
    let size_text = combined_size.or_else(|| labelled(&content, "File Size:").map(str::to_owned));
    let size_bytes = size_text.as_deref().and_then(parse_size);
    let year = labelled(&content, "Posted:")
        .or_else(|| labelled(&info, "Posted:"))
        .and_then(parse_year);
    let language = labelled(&info, "Language:")
        .or_else(|| labelled(&content, "Language:"))
        .map(str::to_owned);
    let authors = labelled(&content, "Written by")
        .map(split_authors)
        .unwrap_or_default();
    let narrator = labelled(&content, "Read by").map(clean_narrator);
    let cover_url = document_cover_url(&document, page_url);

    Ok(Detail {
        title,
        info_hash,
        trackers,
        format,
        bitrate_kbps,
        size_text,
        size_bytes,
        authors,
        narrator,
        year,
        language,
        cover_url,
    })
}

/// Build the magnet a page never prints. The page's trackers come first, in
/// page order; the fallback list only fills the tail. `dn` keeps the title
/// readable (`+` for spaces), and the hash is uppercased as `xt` expects.
///
/// A 40-hex v1 hash uses `urn:btih:`. A 64-hex v2 hash uses
/// `urn:btmh:1220<hex>` because `btih` cannot carry it; the site has only ever
/// printed 40-hex, so that branch is future-proofing, not a live path.
pub fn magnet(info_hash: &str, title: &str, trackers: &[String]) -> String {
    let hash = info_hash.trim().to_ascii_uppercase();
    let xt = if hash.len() == 64 {
        format!("urn:btmh:1220{hash}")
    } else {
        format!("urn:btih:{hash}")
    };
    let mut out = format!("magnet:?xt={xt}&dn={}", encode_component(title, true));
    let mut seen = HashSet::new();
    for tracker in trackers
        .iter()
        .map(String::as_str)
        .chain(super::FALLBACK_TRACKERS)
    {
        let tracker = tracker.trim();
        if tracker.is_empty() || !seen.insert(tracker.to_owned()) {
            continue;
        }
        out.push_str("&tr=");
        out.push_str(&encode_component(tracker, false));
    }
    out
}

/// Sort rows by how well their title matches the folded term, best first. The
/// provider resolves only the first [`super::DETAIL_LIMIT`] rows, and the site
/// often puts the wanted book at #7 or #8; sorting first is what keeps a
/// six-request budget from missing it. Ties keep the page's own order.
pub(super) fn rank_rows(rows: &mut [SearchRow], term: &str) {
    let words: Vec<&str> = term
        .split_whitespace()
        .filter(|word| word.chars().count() >= 3)
        .collect();
    rows.sort_by_key(|row| {
        let title = row.title.to_ascii_lowercase();
        let mut score = words.iter().filter(|word| title.contains(**word)).count();
        if !term.is_empty() && title.contains(term) {
            score += words.len().max(1);
        }
        if row.authors.iter().any(|author| {
            let author = author.to_ascii_lowercase();
            !author.is_empty() && (term.contains(&author) || author.contains(term))
        }) {
            score += 2;
        }
        std::cmp::Reverse(score)
    });
}

/// The post body's first image. The cover is printed before any player or
/// download icon, and a missing image is normal.
fn post_cover_url(post: &ElementRef<'_>, page_url: &str) -> Option<String> {
    let selector = Selector::parse("div.postContent img[src]").expect("static selector");
    let src = post.select(&selector).next()?.value().attr("src")?.trim();
    resolve_image(src, page_url)
}

fn document_cover_url(document: &Html, page_url: &str) -> Option<String> {
    let selector = Selector::parse("div.postContent img[src]").expect("static selector");
    let src = document
        .select(&selector)
        .next()?
        .value()
        .attr("src")?
        .trim();
    resolve_image(src, page_url)
}

/// Resolve the site's image reference. Absolute and protocol-relative images
/// work even without a page URL; a root-relative image needs the detail page.
fn resolve_image(src: &str, page_url: &str) -> Option<String> {
    if src.is_empty() || src.starts_with("data:") {
        return None;
    }
    let raw = match src.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => src.to_owned(),
    };
    let url = match Url::parse(&raw) {
        Ok(url) => url,
        Err(_) => Url::parse(page_url).ok()?.join(&raw).ok()?,
    };
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

fn flatten(post: &ElementRef<'_>, selector: &str) -> String {
    let selector = Selector::parse(selector).expect("static selector");
    post.select(&selector)
        .next()
        .map(|element| text_of(&element))
        .unwrap_or_default()
}

fn flatten_document(document: &Html, selector: &str) -> String {
    let selector = Selector::parse(selector).expect("static selector");
    document
        .select(&selector)
        .next()
        .map(|element| text_of(&element))
        .unwrap_or_default()
}

/// Text with a space at every node boundary. The page prints
/// `English<span>Keywords: …</span>` with no literal space, so collecting the
/// nodes into one string would weld the fields together.
fn text_of(element: &ElementRef<'_>) -> String {
    normalize(&element.text().collect::<Vec<_>>().join(" "))
}

fn normalize(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The value after a label, stopping at the next field printed on the same
/// line. Values are wrapped in styled spans, so this works on flattened text.
///
/// The search is word-bounded: `File Size:` must not match the tail of
/// `Combined File Size:`, which is what the live table prints. The stop set
/// covers every field and download-tip marker the real pages put after a
/// value, because the detail table sits inside `div.postContent` and a scan
/// without those bounds swallows the whole rest of the page.
fn labelled<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let start = find_label(text, label)? + label.len();
    let rest = text[start..].trim_start();
    let end = [
        " / ",
        " Bitrate:",
        " Format:",
        " File Size:",
        " Combined File Size:",
        " Piece Size:",
        " Comment:",
        " Info Hash:",
        " Torrent Download",
        " Direct Download",
        " Audiobook Details",
        " Announce URL:",
        " Tracker:",
        " Creation Date:",
        " This is a",
        " Posted:",
        " Language:",
        " Category:",
        " Keywords:",
        " Written by",
        " Read by",
        " Unabridged",
        " Abridged",
        " Tips",
    ]
    .iter()
    .filter_map(|marker| rest.find(marker))
    .min()
    .unwrap_or(rest.len());
    let value = rest[..end].trim();
    (!value.is_empty()).then_some(value)
}

/// Find a label that starts a word. A label preceded by a letter or digit is
/// part of a longer word (`Combined File Size:` contains `File Size:`) and is
/// skipped.
fn find_label(text: &str, label: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(offset) = text[from..].find(label) {
        let at = from + offset;
        let preceded_by_word = text[..at]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_alphanumeric());
        // `Combined File Size:` is a different field whose label ends with
        // `File Size:`; a plain prefix check would mistake it for the search
        // blurb's own size label.
        let part_of_combined = label.eq_ignore_ascii_case("File Size:")
            && text[..at].to_ascii_lowercase().ends_with("combined ");
        if !preceded_by_word && !part_of_combined {
            return Some(at);
        }
        from = at + label.len();
    }
    None
}

fn clean_format(value: &str) -> Option<String> {
    let first = value
        .split(['/', '(', ' '])
        .find(|part| !part.trim().is_empty())?;
    let cleaned: String = first
        .trim()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn parse_bitrate(value: &str) -> Option<u32> {
    let lower = value.to_ascii_lowercase();
    let digits: String = lower
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let number: f64 = digits.parse().ok()?;
    let kbps = if lower.contains("mbps") || lower.contains("mb/s") {
        number * 1_000.0
    } else if lower.contains("kbps") || lower.contains("kb/s") {
        number
    } else if lower.contains("bps") {
        number / 1_000.0
    } else {
        number
    };
    let rounded = kbps.round();
    (rounded > 0.0).then(|| rounded.min(f64::from(u32::MAX)) as u32)
}

/// AudiobookBay prints `MBs`/`GBs`/`KBs`, and the probe proved they are binary
/// (535.47 MBs is 561.5 MB decimal in the torrent), so use 1024 here rather
/// than the decimal units the Libgen parser uses.
fn parse_size(value: &str) -> Option<u64> {
    let lower = value.trim().to_ascii_lowercase().replace(',', ".");
    let number: String = lower
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let number: f64 = number.parse().ok()?;
    let multiplier = if lower.contains("tb") {
        1024.0 * 1024.0 * 1024.0 * 1024.0
    } else if lower.contains("gb") {
        1024.0 * 1024.0 * 1024.0
    } else if lower.contains("mb") {
        1024.0 * 1024.0
    } else if lower.contains("kb") {
        1024.0
    } else {
        1.0
    };
    let bytes = (number * multiplier).round();
    (bytes > 0.0).then_some(bytes as u64)
}

fn parse_year(value: &str) -> Option<u16> {
    value
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| part.len() == 4)
        .find_map(|part| part.parse::<u16>().ok())
        .filter(|year| (1000..=2100).contains(year))
}

fn split_authors(value: &str) -> Vec<String> {
    tidy_commas(value)
        .split([',', '&'])
        .flat_map(|part| part.split(" and "))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn clean_narrator(value: &str) -> String {
    tidy_commas(value)
        .trim_end_matches("Unabridged")
        .trim_end_matches("Abridged")
        .trim()
        .to_owned()
}

/// Collapse whitespace and drop the space the live markup puts before a comma:
/// three linked narrators read `Fitzpatrick , Imani Jade Powers , Scott Brick`
/// because each `</a>,` is a separate text node. Authors use the same shape.
fn tidy_commas(value: &str) -> String {
    let collapsed = normalize(value);
    let mut out = String::with_capacity(collapsed.len());
    let mut characters = collapsed.chars().peekable();
    while let Some(character) = characters.next() {
        if character == ' ' && characters.peek() == Some(&',') {
            continue;
        }
        out.push(character);
    }
    out
}

fn normalise_hash(value: &str) -> Result<String> {
    let hash: String = value
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if (hash.len() == 40 || hash.len() == 64)
        && hash.chars().all(|character| character.is_ascii_hexdigit())
    {
        return Ok(hash.to_ascii_uppercase());
    }
    Err(Error::AudioSourceUnavailable {
        message: format!(
            "the AudiobookBay detail page printed an unexpected info hash ({} characters)",
            hash.chars().count()
        ),
    })
}

fn push_tracker(trackers: &mut Vec<String>, value: &str) {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if (lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("udp://"))
        && !trackers.iter().any(|tracker| tracker == value)
    {
        trackers.push(value.to_owned());
    }
}

fn title_mentions(title: &str, term: &str) -> bool {
    let words: Vec<&str> = term
        .split_whitespace()
        .filter(|word| word.chars().count() >= 3)
        .collect();
    if words.is_empty() {
        return title.contains(term);
    }
    words.iter().any(|word| title.contains(word))
}

fn challenge_markers(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("cf-mitigated")
        || lower.contains("<title>just a moment")
        || lower.contains("ddos-guard")
        || lower.contains("attention required! | cloudflare")
        || lower.contains("enable javascript and cookies to continue")
}

/// RFC 3986 encoding with `+` for spaces when `plus_for_space` is set, which
/// is what a magnet's `dn` conventionally uses.
pub(super) fn encode_component(value: &str, plus_for_space: bool) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' if plus_for_space => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_inside_a_longer_word_is_not_the_label() {
        let text = "Combined File Size: 1.26 GBs Piece Size: 512 KBs";
        assert_eq!(labelled(text, "File Size:"), None);
        assert_eq!(labelled(text, "Combined File Size:"), Some("1.26 GBs"));
        assert_eq!(
            labelled("Posted: 1 Jan 2024 Format: MP3", "Format:"),
            Some("MP3")
        );
    }

    #[test]
    fn narrator_commas_lose_the_space_before_them() {
        assert_eq!(
            clean_narrator("Dylan Reilly Fitzpatrick , Imani Jade Powers , Scott Brick"),
            "Dylan Reilly Fitzpatrick, Imani Jade Powers, Scott Brick"
        );
    }

    #[test]
    fn author_commas_use_the_same_normalisation() {
        assert_eq!(
            split_authors("Frank Herbert , Brian Herbert & Kevin J. Anderson"),
            vec!["Frank Herbert", "Brian Herbert", "Kevin J. Anderson"]
        );
    }
}
