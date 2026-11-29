//! The ipaudio network: `goldenaudiobooks.com` and `hdaudiobooks.com`.
//!
//! Both are WordPress sites sharing one catalogue. `wp/v2/search` finds a post;
//! `wp/v2/posts/<id>?_fields=content` embeds direct `ipaudio*.com` MP3 parts.
//! There is no login, no challenge and no JSON record of sizes: the parts must
//! be probed. A single `Range: bytes=0-2047` returns the exact total from
//! `Content-Range` and the first MPEG frame, which gives the bitrate, so the
//! result can say "16 parts · 564 MB · 80 kbps" before any download.
//!
//! `hdaudiobooks.com` is listed because the brief names it, but its posts carry
//! no player (SEO copy only); a post with no part is skipped honestly rather
//! than returned as an empty book.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use scraper::{Html, Selector};
use serde::Deserialize;
use url::Url;
use wreq::header::{ACCEPT, ACCEPT_ENCODING, RANGE, USER_AGENT};
use wreq_util::Emulation;

use crate::error::{Error, Result};

use super::SearchPage;
use super::audio_cover::{self, AudioCoverCache};
use super::parse::{AudioPart, LibgenResult, MediaKind, SearchQuery};
use super::rank_results;
use super::{CoverSize, ResultCover};

/// Hosts that share the ipaudio catalogue.
pub const SITES: [&str; 2] = ["https://goldenaudiobooks.com", "https://hdaudiobooks.com"];
/// Stable provider id for source reports and settings.
pub const PROVIDER_ID: &str = "ipaudio";
/// Human label for attribution.
pub const PROVIDER_LABEL: &str = "Goldenaudiobooks / HDAudiobooks";
/// Posts requested per page.
pub const PAGE_SIZE: u32 = 25;
/// How many search hits get their detail page read on one page of results.
/// Each detail needs one request per part to probe sizes, so this is kept
/// deliberately small: the best-ranked hits are the ones worth the cost.
pub const DETAIL_LIMIT: usize = 4;
/// How long a search page, with its probed parts, is reused.
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const CACHE_MAX: usize = 24;

pub struct IpaudioProvider {
    client: wreq::Client,
    sites: Vec<String>,
    user_agent: String,
    cache: Mutex<HashMap<String, (Instant, SearchPage)>>,
    covers: AudioCoverCache,
}

impl IpaudioProvider {
    pub fn new() -> Result<Self> {
        Self::with_bases(SITES.iter().map(|site| (*site).to_owned()).collect())
    }

    pub fn with_bases(bases: Vec<String>) -> Result<Self> {
        if bases.is_empty() {
            return Err(Error::AudioSourceUnavailable {
                message: "no ipaudio host is configured".to_owned(),
            });
        }
        let client = wreq::Client::builder()
            .emulation(Emulation::Chrome136)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (ipaudio_client): {error}");
                Error::Offline
            })?;
        Ok(Self {
            client,
            sites: bases
                .into_iter()
                .map(|base| base.trim_end_matches('/').to_owned())
                .collect(),
            user_agent: format!(
                "PocketLibrary/{} (+https://github.com/YeahItsMeAgain/PocketLibrary)",
                env!("CARGO_PKG_VERSION")
            ),
            cache: Mutex::new(HashMap::new()),
            covers: AudioCoverCache::default(),
        })
    }

    /// Search the configured sites in order. The first site that answers with
    /// usable posts wins; a dead first host does not hide a live second one.
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        query.validate()?;
        let Some(term) = search_term(query) else {
            return Ok(self.empty_page(query));
        };
        let page_number = query.page.max(1);
        let key = format!("{term}\u{0}{page_number}");

        if let Some(cached) = self.cached(&key) {
            return Ok(filtered(cached, query));
        }

        let mut last_error = None;
        for site in &self.sites {
            match self.search_site(site, &term, page_number, query).await {
                Ok(page) => {
                    self.store(key, &page);
                    return Ok(page);
                }
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| Error::AudioSourceUnavailable {
            message: "no ipaudio host answered".to_owned(),
        }))
    }

    /// True for a key produced by this provider (`ipaudio:<host>:<post>`).
    pub fn is_result_key(key: &str) -> bool {
        key.starts_with("ipaudio:")
    }

    /// Resolve one post's jacket. Only an image on a configured host (or the
    /// ipaudio CDN) is fetched; the WebView supplies this value.
    pub async fn cover(&self, key: &str, cover_url: Option<&str>, size: CoverSize) -> ResultCover {
        if !Self::is_result_key(key) {
            return ResultCover::None;
        }
        let Some(url) = cover_url.and_then(|url| self.trusted_cover_url(url)) else {
            return ResultCover::None;
        };
        let source = Url::parse(&url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(str::to_owned))
            .unwrap_or_else(|| PROVIDER_LABEL.to_owned());
        let cache_key = audio_cover::cache_key(key, size);
        if let Some(cached) = self.covers.get(&cache_key) {
            return cached;
        }
        let answer = audio_cover::fetch(&self.client, &url, &source).await;
        self.covers.put(cache_key, &answer);
        answer
    }

    fn trusted_cover_url(&self, raw: &str) -> Option<String> {
        let raw = raw.trim();
        let raw = match raw.strip_prefix("//") {
            Some(rest) => format!("https://{rest}"),
            None => raw.to_owned(),
        };
        let url = Url::parse(&raw).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let configured = self
            .sites
            .iter()
            .filter_map(|site| Url::parse(site).ok())
            .any(|site| site.origin() == url.origin());
        let cdn = url
            .host_str()
            .is_some_and(|host| host == "ipaudio.club" || host.ends_with(".ipaudio.club"));
        (configured || cdn).then(|| url.to_string())
    }

    async fn search_site(
        &self,
        site: &str,
        term: &str,
        page: u32,
        query: &SearchQuery,
    ) -> Result<SearchPage> {
        let posts = self.search_posts(site, term, page).await?;
        let before = posts.len();
        let host = Url::parse(site)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| site.to_owned());

        let mut results = Vec::new();
        for post in posts.iter().take(DETAIL_LIMIT) {
            let Some(content) = self.post_content(site, &post.id).await else {
                continue;
            };
            let urls = extract_parts(&content);
            if urls.is_empty() {
                continue;
            }
            let image = extract_image(&content, site);
            let Some(row) = self.probe_book(site, &host, post, urls, image).await else {
                continue;
            };
            // The WordPress search term is one field. A title search with an
            // author narrows to that author here; a short song never reaches
            // the page, however exactly its title matched.
            if super::audio_quality::row_evidence(&row)
                == super::audio_quality::AudioEvidence::Rejected
            {
                continue;
            }
            if query.matches_filters(&row) && self.author_matches(&row, query) {
                results.push(row);
            }
        }
        rank_results(&mut results, query);

        Ok(SearchPage {
            filters_applied: results.len() != before,
            results,
            page,
            per_page: PAGE_SIZE,
            total: before as u64,
            total_is_exact: true,
            on_page_before_filters: before,
            rows_returned: before,
            unsupported_rows: 0,
            source_mirror: host,
            health: Vec::new(),
            sources: Vec::new(),
        })
    }

    async fn search_posts(&self, site: &str, term: &str, page: u32) -> Result<Vec<Post>> {
        let mut url = Url::parse(&format!("{site}/wp-json/wp/v2/search")).map_err(|_| {
            Error::AudioSourceUnavailable {
                message: "the ipaudio search URL is invalid".to_owned(),
            }
        })?;
        url.query_pairs_mut()
            .append_pair("search", term)
            .append_pair("per_page", &PAGE_SIZE.to_string())
            .append_pair("page", &page.to_string());
        let response = self
            .client
            .get(url.to_string())
            .header(USER_AGENT, &self.user_agent)
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| Error::AudioSourceUnavailable {
                message: error.to_string(),
            })?;
        if !response.status().is_success() {
            return Err(Error::AudioSourceUnavailable {
                message: format!("the site answered HTTP {}", response.status().as_u16()),
            });
        }
        let body = response
            .text()
            .await
            .map_err(|error| Error::AudioSourceUnavailable {
                message: error.to_string(),
            })?;
        serde_json::from_str(&body).map_err(|error| Error::AudioSourceUnavailable {
            message: format!("the search JSON changed shape: {error}"),
        })
    }

    async fn post_content(&self, site: &str, id: &str) -> Option<String> {
        let url = format!("{site}/wp-json/wp/v2/posts/{id}?_fields=content");
        let response = self
            .client
            .get(url)
            .header(USER_AGENT, &self.user_agent)
            .header(ACCEPT, "application/json")
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let body = response.text().await.ok()?;
        let raw: RawPost = serde_json::from_str(&body).ok()?;
        Some(raw.content.rendered)
    }

    async fn probe_book(
        &self,
        _site: &str,
        host: &str,
        post: &Post,
        urls: Vec<String>,
        cover_url: Option<String>,
    ) -> Option<LibgenResult> {
        let mut parts = Vec::with_capacity(urls.len());
        let mut total_bytes = 0u64;
        let mut total_duration_ms = 0i64;
        let mut all_sized = true;
        let mut all_timed = true;

        for url in urls {
            let probe = self.probe_part(&url).await;
            let bytes = probe.bytes;
            let bitrate = probe.bitrate_kbps;
            let duration_ms = match (bytes, bitrate) {
                (Some(bytes), Some(bitrate)) if bitrate > 0 => {
                    i64::try_from(bytes.saturating_mul(8) / u64::from(bitrate)).ok()
                }
                _ => None,
            };
            if let Some(bytes) = bytes {
                total_bytes = total_bytes.saturating_add(bytes);
            } else {
                all_sized = false;
            }
            if let Some(duration_ms) = duration_ms {
                total_duration_ms = total_duration_ms.saturating_add(duration_ms);
            } else {
                all_timed = false;
            }
            parts.push(AudioPart {
                title: part_title(&url),
                url,
                mirrors: Vec::new(),
                bytes,
                duration_ms,
            });
        }

        let media = if parts.len() > 1 {
            MediaKind::Set
        } else {
            MediaKind::File
        };
        let size_bytes = all_sized.then_some(total_bytes);
        let implied_bitrate = if all_timed && total_duration_ms > 0 {
            u32::try_from(total_bytes.saturating_mul(8) / total_duration_ms as u64).ok()
        } else {
            None
        };
        let mirrors = parts
            .iter()
            .enumerate()
            .map(|(index, part)| super::MirrorLink {
                label: format!("Part {}", index + 1),
                url: part.url.clone(),
            })
            .collect();

        Some(LibgenResult {
            md5: format!("ipaudio:{}:{}", host, post.id.trim()),
            title: clean_title(&post.title),
            authors: Vec::new(),
            publisher: None,
            year: None,
            language: None,
            pages: None,
            size_text: size_bytes.map(human_size).unwrap_or_default(),
            size_bytes,
            extension: "mp3".to_owned(),
            file_id: None,
            cover_url,
            source: host.to_owned(),
            mirrors,
            media,
            duration_seconds: (all_timed && total_duration_ms > 0)
                .then_some((total_duration_ms as u64).div_ceil(1000)),
            bitrate_kbps: implied_bitrate,
            parts,
            infohash: None,
            trackers: Vec::new(),
            narrator: None,
        })
    }

    /// One small range request gives the total size and the first frame.
    async fn probe_part(&self, url: &str) -> PartProbe {
        let request = self
            .client
            .get(url)
            .header(USER_AGENT, &self.user_agent)
            .header(ACCEPT_ENCODING, "identity")
            .header(RANGE, "bytes=0-2047");
        let Ok(response) = request.send().await else {
            return PartProbe::default();
        };
        let status = response.status();
        let bytes = response
            .headers()
            .get(wreq::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_total);
        if status.as_u16() == 206 {
            let mut body = Vec::new();
            let mut stream = response.bytes_stream();
            if let Some(Ok(chunk)) = stream.next().await {
                body.extend_from_slice(&chunk);
            }
            return PartProbe {
                bytes,
                bitrate_kbps: mp3_bitrate_kbps(&body),
            };
        }
        if status.is_success() {
            // The host ignored Range: the declared length is still useful, but
            // reading the whole part to find a frame would defeat the probe.
            return PartProbe {
                bytes: bytes.or_else(|| response.content_length()),
                bitrate_kbps: None,
            };
        }
        PartProbe::default()
    }

    /// True when the query's author is not asserted, or the post names them.
    /// The ipaudio catalogue often leaves authors off entirely, so only an
    /// asserted author is narrowed; an author-only search already used the
    /// author as the WordPress term.
    fn author_matches(&self, row: &LibgenResult, query: &SearchQuery) -> bool {
        let wanted = query.author.trim().to_ascii_lowercase();
        if wanted.is_empty() || row.authors.is_empty() {
            return true;
        }
        row.authors
            .iter()
            .any(|author| author.to_ascii_lowercase().contains(&wanted))
    }

    fn cached(&self, key: &str) -> Option<SearchPage> {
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

    fn store(&self, key: String, page: &SearchPage) {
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
            source_mirror: self
                .sites
                .first()
                .cloned()
                .unwrap_or_else(|| PROVIDER_LABEL.to_owned()),
            health: Vec::new(),
            sources: Vec::new(),
        }
    }
}

fn filtered(page: SearchPage, query: &SearchQuery) -> SearchPage {
    let before = page.results.len();
    let mut results: Vec<_> = page
        .results
        .into_iter()
        .filter(|row| query.matches_filters(row))
        .collect();
    rank_results(&mut results, query);
    SearchPage {
        filters_applied: results.len() != before,
        results,
        page: page.page,
        per_page: page.per_page,
        total: page.total,
        total_is_exact: page.total_is_exact,
        on_page_before_filters: page.on_page_before_filters,
        rows_returned: page.rows_returned,
        unsupported_rows: page.unsupported_rows,
        source_mirror: page.source_mirror,
        health: page.health,
        sources: page.sources,
    }
}

#[derive(Debug, Default)]
struct PartProbe {
    bytes: Option<u64>,
    bitrate_kbps: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct RawPost {
    content: Rendered,
}

#[derive(Debug, Deserialize)]
struct Rendered {
    #[serde(default)]
    rendered: String,
}

#[derive(Debug, Deserialize)]
struct Post {
    #[serde(deserialize_with = "id_string")]
    id: String,
    #[serde(default)]
    title: String,
}

/// WordPress sends the post id as a number; this keeps it as text for the URL
/// and the provider key.
fn id_string<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Number(u64),
        Text(String),
    }
    Ok(match Either::deserialize(deserializer)? {
        Either::Number(number) => number.to_string(),
        Either::Text(text) => text,
    })
}

fn search_term(query: &SearchQuery) -> Option<String> {
    [&query.title, &query.author]
        .into_iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Pull every distinct MP3 URL out of a WordPress post body.
fn extract_parts(html: &str) -> Vec<String> {
    let normalised = html.replace("\\/", "/");
    let mut urls = Vec::new();
    for needle in ["https://", "http://"] {
        let mut from = 0;
        while let Some(offset) = normalised[from..].find(needle) {
            let start = from + offset;
            let rest = &normalised[start..];
            let end = rest
                .find(|character: char| {
                    character.is_whitespace()
                        || matches!(character, '"' | '\'' | '<' | '>' | ')' | ']')
                })
                .unwrap_or(rest.len());
            let candidate = rest[..end].trim_end_matches(['.', ',']);
            let lower = candidate.to_ascii_lowercase();
            if lower.ends_with(".mp3") && !urls.iter().any(|url| url == candidate) {
                urls.push(candidate.to_owned());
            }
            from = start + end.max(1);
        }
    }
    urls.sort_by(|left, right| natural_cmp(part_name(left), part_name(right)));
    urls
}

fn part_name(url: &str) -> &str {
    url.rsplit('/').find(|part| !part.is_empty()).unwrap_or(url)
}

/// The first image in a WordPress post body, resolved against the site.
///
/// The post's cover is the first `<img>`; a player widget or an icon may come
/// later. A data URL is not a catalogue image, and a missing image is normal.
fn extract_image(html: &str, site: &str) -> Option<String> {
    let document = Html::parse_fragment(html);
    let selector = Selector::parse("img[src]").expect("static selector");
    let src = document
        .select(&selector)
        .next()?
        .value()
        .attr("src")?
        .trim();
    if src.is_empty() || src.starts_with("data:") {
        return None;
    }
    if let Some(rest) = src.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    Url::parse(site)
        .ok()?
        .join(src)
        .ok()
        .map(|url| url.to_string())
}

fn part_title(url: &str) -> Option<String> {
    let name = part_name(url);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    (!stem.is_empty()).then(|| stem.to_owned())
}

fn clean_title(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut in_tag = false;
    for character in raw.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text.replace("&#8211;", "–")
        .replace("&#038;", "&")
        .replace("&amp;", "&")
        .replace("&#039;", "'")
        .replace("&#8217;", "’")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn natural_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    let left = left.to_ascii_lowercase();
    let right = right.to_ascii_lowercase();
    let (mut a, mut b) = (0usize, 0usize);
    while a < left.len() && b < right.len() {
        let left_byte = left.as_bytes()[a];
        let right_byte = right.as_bytes()[b];
        if left_byte.is_ascii_digit() && right_byte.is_ascii_digit() {
            let left_start = a;
            let right_start = b;
            while a < left.len() && left.as_bytes()[a].is_ascii_digit() {
                a += 1;
            }
            while b < right.len() && right.as_bytes()[b].is_ascii_digit() {
                b += 1;
            }
            let left_digits = left[left_start..a].trim_start_matches('0');
            let right_digits = right[right_start..b].trim_start_matches('0');
            let order = left_digits
                .len()
                .cmp(&right_digits.len())
                .then_with(|| left_digits.cmp(right_digits));
            if order != std::cmp::Ordering::Equal {
                return order;
            }
            continue;
        }
        let order = left_byte.cmp(&right_byte);
        if order != std::cmp::Ordering::Equal {
            return order;
        }
        a += 1;
        b += 1;
    }
    left.len().cmp(&right.len()).then_with(|| left.cmp(&right))
}

fn parse_content_total(value: &str) -> Option<u64> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (_, total) = rest.split_once('/')?;
    let total = total.trim();
    if total == "*" {
        return None;
    }
    total.parse().ok()
}

/// The bitrate of the first MPEG audio frame in `bytes`, in kbps.
fn mp3_bitrate_kbps(bytes: &[u8]) -> Option<u32> {
    let start = id3_len(bytes)?;
    let mut at = start;
    while at + 4 <= bytes.len() {
        if let Some(kbps) = frame_bitrate(&bytes[at..at + 4])
            && kbps > 0
        {
            return Some(kbps);
        }
        at += 1;
    }
    None
}

fn id3_len(bytes: &[u8]) -> Option<usize> {
    if !bytes.starts_with(b"ID3") {
        return Some(0);
    }
    if bytes.len() < 10 {
        return None;
    }
    let size = bytes[6..10].iter().fold(0usize, |value, byte| {
        (value << 7) | usize::from(byte & 0x7f)
    });
    Some(10 + size)
}

fn frame_bitrate(header: &[u8]) -> Option<u32> {
    const V1_L1: [u32; 16] = [
        0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0,
    ];
    const V1_L2: [u32; 16] = [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0,
    ];
    const V1_L3: [u32; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    const V2_L1: [u32; 16] = [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0,
    ];
    const V2_L23: [u32; 16] = [
        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
    ];

    if header[0] != 0xff || header[1] & 0xe0 != 0xe0 {
        return None;
    }
    let version = (header[1] >> 3) & 0x03;
    let layer = (header[1] >> 1) & 0x03;
    let bitrate_index = usize::from(header[2] >> 4);
    let sample_rate_index = (header[2] >> 2) & 0x03;
    if bitrate_index == 0 || bitrate_index == 15 || sample_rate_index == 3 {
        return None;
    }
    let table = match (version, layer) {
        (3, 3) => &V1_L1,
        (3, 2) => &V1_L2,
        (3, 1) => &V1_L3,
        (_, 3) => &V2_L1,
        (_, 2) | (_, 1) => &V2_L23,
        _ => return None,
    };
    Some(table[bitrate_index])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_extracted_in_natural_order() {
        let html = r#"
          <audio src="https://ipaudio.club/x/10.mp3"></audio>
          <audio src='https://ipaudio.club/x/2.mp3'></audio>
          <a href="https://ipaudio.club/x/1.mp3">one</a>
          <a href="https://ipaudio.club/cover.jpg">cover</a>
          <p>https:\/\/ipaudio.club\/x\/3.mp3</p>
        "#;
        let parts = extract_parts(html);
        assert_eq!(
            parts,
            vec![
                "https://ipaudio.club/x/1.mp3",
                "https://ipaudio.club/x/2.mp3",
                "https://ipaudio.club/x/3.mp3",
                "https://ipaudio.club/x/10.mp3",
            ]
        );
    }

    #[test]
    fn the_fixture_frame_is_eight_kbps() {
        let bytes = [0xff, 0xe3, 0x18, 0x00];
        assert_eq!(frame_bitrate(&bytes), Some(8));
    }

    #[test]
    fn a_content_range_total_is_read() {
        assert_eq!(
            parse_content_total("bytes 0-2047/36000436"),
            Some(36_000_436)
        );
        assert_eq!(parse_content_total("bytes 0-2047/*"), None);
    }

    #[test]
    fn a_post_with_no_parts_yields_none() {
        assert!(extract_parts("<p>SEO copy only</p>").is_empty());
    }

    #[test]
    fn one_wordpress_term_comes_from_the_title_then_the_author() {
        let both = SearchQuery {
            title: "  Dune ".into(),
            author: "Frank Herbert".into(),
            ..SearchQuery::default()
        };
        assert_eq!(search_term(&both).as_deref(), Some("Dune"));
        let author_only = SearchQuery {
            author: " Frank Herbert ".into(),
            ..SearchQuery::default()
        };
        assert_eq!(search_term(&author_only).as_deref(), Some("Frank Herbert"));
        assert_eq!(search_term(&SearchQuery::default()), None);
    }

    #[test]
    fn the_cover_is_the_first_image_resolved_against_the_site() {
        let html = r#"<figure><img src="/wp-content/uploads/2020/09/cover.jpg"
          alt="A cover" /></figure><audio src="https://ipaudio.club/x/01.mp3"></audio>"#;
        assert_eq!(
            extract_image(html, "https://goldenaudiobooks.com").as_deref(),
            Some("https://goldenaudiobooks.com/wp-content/uploads/2020/09/cover.jpg")
        );
        assert_eq!(
            extract_image(
                r#"<img src="//ipaudio.club/c.jpg">"#,
                "https://goldenaudiobooks.com"
            )
            .as_deref(),
            Some("https://ipaudio.club/c.jpg")
        );
        assert_eq!(
            extract_image("<p>No picture</p>", "https://goldenaudiobooks.com"),
            None
        );
        assert_eq!(
            extract_image(
                r#"<img src="data:image/png;base64,AA==">"#,
                "https://goldenaudiobooks.com"
            ),
            None
        );
    }

    #[test]
    fn only_the_configured_host_and_the_ipaudio_cdn_are_trusted_for_covers() {
        let provider = IpaudioProvider::with_bases(vec!["https://goldenaudiobooks.com".into()])
            .expect("provider");
        assert!(
            provider
                .trusted_cover_url("https://goldenaudiobooks.com/wp-content/uploads/c.jpg")
                .is_some()
        );
        assert!(
            provider
                .trusted_cover_url("https://ipaudio.club/wp-content/uploads/c.jpg")
                .is_some()
        );
        assert!(
            provider
                .trusted_cover_url("https://example.com/c.jpg")
                .is_none()
        );
        assert!(
            provider
                .trusted_cover_url("data:image/png;base64,AA==")
                .is_none()
        );
    }
}
