//! Cover previews for Libgen search results.
//!
//! LG+ does not put a jacket `<img>` in its results table. The parser derives a
//! cover URL from each row's topic badge and md5 (see `parse::row_cover_url`),
//! and this module turns that URL into a data URL for the WebView.
//!
//! Two rules shape the design:
//!
//! * A missing cover is normal. The command answers `none`, never an error.
//! * A cover failure never touches the mirror health registry. Search ordering
//!   must stay honest: a slow image host must not demote a working text mirror.
//!
//! The disk cache is keyed by md5 and preview size, bounded to 200 entries /
//! 32 MB, and evicts the least recently used file by mtime. Images are stored
//! as received (a 3 KB `_small.jpg` thumbnail or the full jacket), not
//! re-encoded: the preview must show the mirror's jacket, not a normalised
//! derivative.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use url::Url;

use super::LibgenProvider;
use super::mirror::Mirror;

/// Hard ceiling for one preview response, before it reaches the WebView.
pub const MAX_PREVIEW_BYTES: usize = 2 * 1024 * 1024;
/// Entries and bytes the on-disk preview cache may hold.
pub const CACHE_MAX_ENTRIES: usize = 1_000;
pub const CACHE_MAX_BYTES: u64 = 50 * 1024 * 1024;
/// The origin sends `Cache-Control: max-age=604800`.
pub const CACHE_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Anything smaller than this is a placeholder, not a jacket.
const MIN_PREVIEW_SIDE: u32 = 40;
/// The app's manual cover gate; the automatic gate (300x450) rejects real
/// 292x500 jackets that are perfectly readable previews.
const MIN_FULL_WIDTH: u32 = 200;
const MIN_FULL_HEIGHT: u32 = 300;
/// A `none` answer is remembered briefly so reopening a sheet does not cycle
/// every mirror. `unavailable` is never remembered: Retry must reach the net.
pub(super) const MISSING_TTL: Duration = Duration::from_secs(300);
const CACHE_MAGIC: &str = "PLCOVER1";
const UNAVAILABLE_MESSAGE: &str =
    "The mirror did not answer for this jacket. Search still works; try the cover again.";

/// Which preview the UI asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSize {
    /// The row thumbnail: the mirror's `_small.jpg` (about 66x100, 2-5 KB).
    Thumb,
    /// The sheet preview: the full jacket (about 300x500, 20-280 KB).
    Full,
}

impl CoverSize {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "full" => Self::Full,
            _ => Self::Thumb,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Thumb => "_small",
            Self::Full => "",
        }
    }

    fn filename(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Full => "full",
        }
    }

    fn request_timeout(self) -> Duration {
        match self {
            Self::Thumb => Duration::from_secs(8),
            Self::Full => Duration::from_secs(12),
        }
    }

    /// Total budget across the source, one retry and failovers.
    fn deadline(self) -> Duration {
        match self {
            Self::Thumb => Duration::from_secs(18),
            Self::Full => Duration::from_secs(24),
        }
    }

    /// The smallest image worth showing at this size. Thumbnails are decoration
    /// at 44x66, so the mirror's 64x100 `_small` passes; the sheet uses the
    /// app's manual gate rather than the stricter automatic one.
    fn min_dimensions(self) -> (u32, u32) {
        match self {
            Self::Thumb => (MIN_PREVIEW_SIDE, MIN_PREVIEW_SIDE),
            Self::Full => (MIN_FULL_WIDTH, MIN_FULL_HEIGHT),
        }
    }
}

/// The wire shape of `result_cover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ResultCover {
    Found {
        data_url: String,
        /// Mirror host that served the image, e.g. `libgen.li`.
        source: String,
        width: u32,
        height: u32,
    },
    /// The row has no cover, or the mirror has no image for it.
    None,
    /// The mirror could not be reached. Worth a retry; not an error banner.
    Unavailable { message: String },
}

impl ResultCover {
    fn found(bytes: &[u8], source: String, width: u32, height: u32) -> Self {
        Self::Found {
            data_url: data_url(bytes),
            source,
            width,
            height,
        }
    }
}

pub fn is_md5(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn mime_for(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        "application/octet-stream"
    }
}

fn looks_like_image(bytes: &[u8]) -> bool {
    mime_for(bytes) != "application/octet-stream"
}

fn data_url(bytes: &[u8]) -> String {
    format!(
        "data:{};base64,{}",
        mime_for(bytes),
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if !looks_like_image(bytes) {
        return None;
    }
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Reject bodies that were cut off mid-stream.
///
/// The `.la` mirror was observed answering `200` with exactly 20 480 bytes and
/// then stalling. A truncated JPEG still yields header dimensions, so the
/// trailer is the honest completeness check. Unknown formats are refused.
fn is_complete_image(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let end = bytes
            .iter()
            .rposition(|byte| !byte.is_ascii_whitespace())
            .map(|index| index + 1)
            .unwrap_or(0);
        end >= 4 && bytes[end - 2] == 0xFF && bytes[end - 1] == 0xD9
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        bytes.ends_with(b"IEND\xaeB`\x82")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        let Some(size) = bytes
            .get(4..8)
            .and_then(|field| <[u8; 4]>::try_from(field).ok())
        else {
            return false;
        };
        u32::from_le_bytes(size) as usize + 8 <= bytes.len()
    } else {
        false
    }
}

// ---------------------------------------------------------------------------
// Disk cache
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedCover {
    pub bytes: Vec<u8>,
    pub source: String,
    pub width: u32,
    pub height: u32,
}

/// A bounded, disk-backed preview cache.
///
/// Each file holds a tiny text header (source, dimensions) followed by the
/// image bytes, so a cached preview still reports where it came from after an
/// app restart. Eviction is by file mtime: `get` touches it.
#[derive(Debug)]
pub struct CoverCache {
    dir: PathBuf,
    max_entries: usize,
    max_bytes: u64,
    ttl: Duration,
}

impl CoverCache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            max_entries: CACHE_MAX_ENTRIES,
            max_bytes: CACHE_MAX_BYTES,
            ttl: CACHE_TTL,
        }
    }

    pub fn with_limits(dir: impl Into<PathBuf>, max_entries: usize, max_bytes: u64) -> Self {
        Self {
            dir: dir.into(),
            max_entries,
            max_bytes,
            ttl: CACHE_TTL,
        }
    }

    pub fn with_policy(
        dir: impl Into<PathBuf>,
        max_entries: usize,
        max_bytes: u64,
        ttl: Duration,
    ) -> Self {
        Self {
            dir: dir.into(),
            max_entries,
            max_bytes,
            ttl,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, md5: &str, size: CoverSize) -> PathBuf {
        self.dir.join(format!("{md5}-{}.cover", size.filename()))
    }

    /// Read a cached preview and mark it as recently used. An entry older than
    /// the origin's one-week cache lifetime is discarded.
    pub fn get(&self, md5: &str, size: CoverSize) -> Option<CachedCover> {
        if !is_md5(md5) {
            return None;
        }
        let path = self.path(md5, size);
        let raw = fs::read(&path).ok()?;
        let (parsed, fetched_at) = decode_entry(&raw)?;
        if unix_now().saturating_sub(fetched_at) > self.ttl.as_secs() {
            let _ = fs::remove_file(&path);
            return None;
        }
        touch(&path);
        Some(parsed)
    }

    /// Store a preview. A too-large or empty image is refused.
    pub fn put(
        &self,
        md5: &str,
        size: CoverSize,
        source: &str,
        width: u32,
        height: u32,
        bytes: &[u8],
    ) -> Option<()> {
        if !is_md5(md5) || bytes.is_empty() || bytes.len() > MAX_PREVIEW_BYTES {
            return None;
        }
        fs::create_dir_all(&self.dir).ok()?;
        let path = self.path(md5, size);
        let temp = self.dir.join(format!(".{md5}-{}.tmp", size.filename()));
        let entry = encode_entry(source, width, height, unix_now(), bytes);
        fs::write(&temp, entry).ok()?;
        fs::rename(&temp, &path).ok()?;
        self.enforce();
        Some(())
    }

    /// Delete the oldest files until the entry and byte budgets hold.
    pub fn enforce(&self) {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut entries: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("cover") {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            entries.push((modified, metadata.len(), path));
        }
        entries.sort_by_key(|(modified, _, _)| *modified);
        let mut count = entries.len() as u64;
        let mut bytes: u64 = entries.iter().map(|(_, len, _)| *len).sum();
        for (_, len, path) in entries {
            if count <= self.max_entries as u64 && bytes <= self.max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                count = count.saturating_sub(1);
                bytes = bytes.saturating_sub(len);
            }
        }
    }

    pub fn entry_count(&self) -> usize {
        fs::read_dir(&self.dir)
            .map(|read| {
                read.flatten()
                    .filter(|entry| {
                        entry.path().extension().and_then(|ext| ext.to_str()) == Some("cover")
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    pub fn total_bytes(&self) -> u64 {
        fs::read_dir(&self.dir)
            .map(|read| {
                read.flatten()
                    .filter(|entry| {
                        entry.path().extension().and_then(|ext| ext.to_str()) == Some("cover")
                    })
                    .filter_map(|entry| entry.metadata().ok().map(|meta| meta.len()))
                    .sum()
            })
            .unwrap_or(0)
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|age| age.as_secs())
        .unwrap_or(0)
}

fn encode_entry(source: &str, width: u32, height: u32, fetched_at: u64, bytes: &[u8]) -> Vec<u8> {
    let header = format!("{CACHE_MAGIC}\n{source}\n{width} {height}\n{fetched_at}\n\n");
    let mut out = Vec::with_capacity(header.len() + bytes.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(bytes);
    out
}

fn decode_entry(raw: &[u8]) -> Option<(CachedCover, u64)> {
    let split = raw.windows(2).position(|window| window == b"\n\n")?;
    let header = std::str::from_utf8(&raw[..split]).ok()?;
    let mut lines = header.lines();
    if lines.next()? != CACHE_MAGIC {
        return None;
    }
    let source = lines.next()?.trim().to_owned();
    let mut dimensions = lines.next()?.split_whitespace();
    let width = dimensions.next()?.parse().ok()?;
    let height = dimensions.next()?.parse().ok()?;
    let fetched_at = lines.next()?.trim().parse().ok()?;
    let bytes = raw.get(split + 2..)?.to_vec();
    if bytes.is_empty() || source.is_empty() {
        return None;
    }
    Some((
        CachedCover {
            bytes,
            source,
            width,
            height,
        },
        fetched_at,
    ))
}

fn touch(path: &Path) {
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

// ---------------------------------------------------------------------------
// URL validation and fetching
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct CoverTarget {
    /// Host (with port for local test servers) that the parser used.
    host: String,
    /// `prefix/folder/<md5>` without the size suffix or `.jpg`.
    path: String,
}

/// Accept only the cover paths the parser can produce, on a configured mirror.
///
/// The WebView supplies the URL, so this is the trust boundary: a malformed or
/// foreign URL is treated as "no cover" rather than fetched.
fn parse_cover_target(url: &str, md5: &str) -> Option<CoverTarget> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let authority = &parsed[url::Position::BeforeHost..url::Position::AfterPort];
    let segments: Vec<&str> = parsed.path_segments()?.collect();
    if segments.len() != 3 {
        return None;
    }
    if !matches!(
        segments[0],
        "covers" | "fictioncovers" | "fictionruscovers" | "magzcovers" | "comiccovers"
    ) {
        return None;
    }
    if segments[1].is_empty() || !segments[1].bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if segments[2] != format!("{md5}.jpg") && segments[2] != format!("{md5}_small.jpg") {
        return None;
    }
    Some(CoverTarget {
        host: authority.to_owned(),
        path: format!("{}/{}/{md5}", segments[0], segments[1]),
    })
}

enum CoverFetch {
    Found {
        bytes: Vec<u8>,
        source: String,
        width: u32,
        height: u32,
    },
    Missing,
    Unavailable,
}

impl LibgenProvider {
    /// Resolve one search result's jacket to a data URL.
    ///
    /// `cover_url` comes from [`super::LibgenResult::cover_url`]. A row without
    /// one, a foreign URL, or a missing image all answer [`ResultCover::None`].
    pub async fn result_cover(
        &self,
        md5: &str,
        cover_url: Option<&str>,
        size: CoverSize,
        cache: &CoverCache,
    ) -> ResultCover {
        let md5 = md5.trim().to_ascii_lowercase();
        if !is_md5(&md5) {
            return ResultCover::None;
        }
        if let Some(cached) = cache.get(&md5, size) {
            return ResultCover::found(&cached.bytes, cached.source, cached.width, cached.height);
        }
        if self.cover_is_known_missing(&md5, size) {
            return ResultCover::None;
        }
        let candidates = self.candidate_mirrors();
        let Some(target) = cover_url.and_then(|url| {
            let target = parse_cover_target(url, &md5)?;
            candidates
                .iter()
                .any(|mirror| mirror.host == target.host)
                .then_some(target)
        }) else {
            return ResultCover::None;
        };

        match self.fetch_cover(&target, size).await {
            CoverFetch::Found {
                bytes,
                source,
                width,
                height,
            } => {
                cache.put(&md5, size, &source, width, height, &bytes);
                self.forget_cover_missing(&md5, size);
                ResultCover::found(&bytes, source, width, height)
            }
            CoverFetch::Missing => {
                self.remember_cover_missing(&md5, size);
                ResultCover::None
            }
            CoverFetch::Unavailable => ResultCover::Unavailable {
                message: UNAVAILABLE_MESSAGE.to_owned(),
            },
        }
    }

    fn cover_miss_key(md5: &str, size: CoverSize) -> String {
        format!("{md5}-{}", size.filename())
    }

    fn cover_is_known_missing(&self, md5: &str, size: CoverSize) -> bool {
        let key = Self::cover_miss_key(md5, size);
        let Ok(misses) = self.cover_misses.lock() else {
            return false;
        };
        misses
            .get(&key)
            .is_some_and(|at| at.elapsed() < self.cover_miss_ttl)
    }

    fn remember_cover_missing(&self, md5: &str, size: CoverSize) {
        if let Ok(mut misses) = self.cover_misses.lock() {
            misses.insert(Self::cover_miss_key(md5, size), Instant::now());
        }
    }

    fn forget_cover_missing(&self, md5: &str, size: CoverSize) {
        if let Ok(mut misses) = self.cover_misses.lock() {
            misses.remove(&Self::cover_miss_key(md5, size));
        }
    }

    /// Try the source mirror, retry it once, then fail over to other mirrors.
    /// Health is deliberately untouched here.
    async fn fetch_cover(&self, target: &CoverTarget, size: CoverSize) -> CoverFetch {
        let deadline = Instant::now() + size.deadline();
        let candidates = self.candidate_mirrors();
        let source = candidates.iter().find(|mirror| mirror.host == target.host);
        let ordered: Vec<&Mirror> = source
            .into_iter()
            .chain(
                candidates
                    .iter()
                    .filter(|mirror| mirror.host != target.host),
            )
            .take(4)
            .collect();

        let mut saw_missing = false;
        let mut saw_transient = false;
        for (index, mirror) in ordered.iter().enumerate() {
            if Instant::now() >= deadline {
                break;
            }
            let result = self.fetch_cover_from(mirror, target, size).await;
            match result {
                CoverFetch::Found {
                    bytes,
                    source,
                    width,
                    height,
                } => {
                    return CoverFetch::Found {
                        bytes,
                        source,
                        width,
                        height,
                    };
                }
                CoverFetch::Missing => saw_missing = true,
                CoverFetch::Unavailable => {
                    saw_transient = true;
                    // One retry of the source mirror before cycling the others.
                    if index == 0 && Instant::now() < deadline {
                        match self.fetch_cover_from(mirror, target, size).await {
                            CoverFetch::Found {
                                bytes,
                                source,
                                width,
                                height,
                            } => {
                                return CoverFetch::Found {
                                    bytes,
                                    source,
                                    width,
                                    height,
                                };
                            }
                            CoverFetch::Missing => saw_missing = true,
                            CoverFetch::Unavailable => {}
                        }
                    }
                }
            }
        }

        if saw_transient {
            CoverFetch::Unavailable
        } else if saw_missing {
            CoverFetch::Missing
        } else {
            CoverFetch::Unavailable
        }
    }

    async fn fetch_cover_from(
        &self,
        mirror: &Mirror,
        target: &CoverTarget,
        size: CoverSize,
    ) -> CoverFetch {
        let url = format!("{}/{}{}.jpg", mirror.base, target.path, size.suffix());
        // The mirrors answer a request without a Referer with `200` and an
        // empty body. The Referer is not decoration; it is required.
        let referer = format!("{}/", mirror.base);
        let request = self
            .client
            .get(&url)
            .timeout(size.request_timeout())
            .header(wreq::header::REFERER, &referer)
            .header(
                wreq::header::ACCEPT,
                "image/avif,image/webp,image/apng,image/*,*/*;q=0.8",
            );
        let Ok(response) = request.send().await else {
            return CoverFetch::Unavailable;
        };
        let status = response.status();
        if status == wreq::StatusCode::NOT_FOUND || status == wreq::StatusCode::GONE {
            return CoverFetch::Missing;
        }
        if !status.is_success() {
            return CoverFetch::Unavailable;
        }
        let content_type = response
            .headers()
            .get(wreq::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !content_type.is_empty() && !content_type.starts_with("image/") {
            // A challenge page is not a cover, but it is also not proof that
            // the jacket is absent.
            return CoverFetch::Unavailable;
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_PREVIEW_BYTES as u64)
        {
            return CoverFetch::Missing;
        }
        let Ok(bytes) = response.bytes().await else {
            return CoverFetch::Unavailable;
        };
        if bytes.is_empty() {
            return CoverFetch::Missing;
        }
        if bytes.len() > MAX_PREVIEW_BYTES {
            return CoverFetch::Missing;
        }
        if !is_complete_image(&bytes) {
            // A cut-off body is a bad fetch, not proof that the jacket is
            // absent; fail over and allow a later retry.
            return CoverFetch::Unavailable;
        }
        let Some((width, height)) = image_dimensions(&bytes) else {
            return CoverFetch::Missing;
        };
        let (min_width, min_height) = size.min_dimensions();
        if width < min_width || height < min_height {
            return CoverFetch::Missing;
        }
        CoverFetch::Found {
            bytes: bytes.to_vec(),
            source: mirror.host.clone(),
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([120, 60, 40]));
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image::DynamicImage::ImageRgb8(image))
            .expect("encode jpeg");
        bytes
    }

    fn cache() -> (tempfile::TempDir, CoverCache) {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let cache = CoverCache::new(dir.path().join("covers"));
        (dir, cache)
    }

    #[test]
    fn cache_round_trips_bytes_source_and_dimensions() {
        let (_dir, cache) = cache();
        assert!(
            cache
                .get("d".repeat(32).as_str(), CoverSize::Full)
                .is_none(),
            "a cold key misses"
        );
        let bytes = jpeg(324, 500);
        cache
            .put(
                "a1423442916f2f3def9517a3bf4dee48",
                CoverSize::Full,
                "libgen.li",
                324,
                500,
                &bytes,
            )
            .expect("put");
        let hit = cache
            .get("a1423442916f2f3def9517a3bf4dee48", CoverSize::Full)
            .expect("hit");
        assert_eq!(hit.bytes, bytes);
        assert_eq!(hit.source, "libgen.li");
        assert_eq!((hit.width, hit.height), (324, 500));
    }

    #[test]
    fn thumb_and_full_are_separate_entries() {
        let (_dir, cache) = cache();
        let thumb = jpeg(66, 100);
        let full = jpeg(324, 500);
        let md5 = "b".repeat(32);
        cache
            .put(&md5, CoverSize::Thumb, "libgen.li", 66, 100, &thumb)
            .expect("thumb");
        cache
            .put(&md5, CoverSize::Full, "libgen.li", 324, 500, &full)
            .expect("full");
        assert_eq!(cache.get(&md5, CoverSize::Thumb).unwrap().bytes, thumb);
        assert_eq!(cache.get(&md5, CoverSize::Full).unwrap().bytes, full);
        assert_eq!(cache.entry_count(), 2);
    }

    #[test]
    fn eviction_removes_the_oldest_entry_first() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let cache = CoverCache::with_limits(dir.path().join("covers"), 2, 32 * 1024 * 1024);
        let bytes = jpeg(324, 500);
        let md5s = ["a".repeat(32), "b".repeat(32), "c".repeat(32)];
        for (index, md5) in md5s.iter().enumerate() {
            cache
                .put(md5, CoverSize::Full, "libgen.li", 324, 500, &bytes)
                .expect("put");
            let path = cache.path(md5, CoverSize::Full);
            let file = fs::File::options().write(true).open(&path).expect("open");
            file.set_modified(SystemTime::now() - Duration::from_secs(30 - index as u64 * 10))
                .expect("mtime");
        }
        cache.enforce();
        assert_eq!(cache.entry_count(), 2);
        assert!(cache.get(&md5s[0], CoverSize::Full).is_none());
        assert!(cache.get(&md5s[1], CoverSize::Full).is_some());
        assert!(cache.get(&md5s[2], CoverSize::Full).is_some());
    }

    #[test]
    fn eviction_honours_the_byte_budget() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let bytes = jpeg(324, 500);
        let one_entry = encode_entry("libgen.li", 324, 500, unix_now(), &bytes).len() as u64;
        let cache =
            CoverCache::with_limits(dir.path().join("covers"), 200, one_entry + one_entry / 2);
        let first = "a".repeat(32);
        let second = "b".repeat(32);
        cache
            .put(&first, CoverSize::Full, "libgen.li", 324, 500, &bytes)
            .expect("first");
        let path = cache.path(&first, CoverSize::Full);
        let file = fs::File::options().write(true).open(&path).expect("open");
        file.set_modified(SystemTime::now() - Duration::from_secs(60))
            .expect("mtime");
        cache
            .put(&second, CoverSize::Full, "libgen.li", 324, 500, &bytes)
            .expect("second");
        assert_eq!(cache.entry_count(), 1);
        assert!(cache.get(&first, CoverSize::Full).is_none());
        assert!(cache.get(&second, CoverSize::Full).is_some());
    }

    #[test]
    fn an_entry_older_than_the_ttl_is_dropped() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let cache = CoverCache::with_policy(
            dir.path().join("covers"),
            10,
            32 * 1024 * 1024,
            Duration::from_secs(60),
        );
        let md5 = "e".repeat(32);
        fs::create_dir_all(cache.dir()).expect("dir");
        let path = cache.path(&md5, CoverSize::Full);
        let entry = encode_entry(
            "libgen.li",
            324,
            500,
            unix_now().saturating_sub(120),
            &jpeg(324, 500),
        );
        fs::write(&path, entry).expect("write");
        assert!(cache.get(&md5, CoverSize::Full).is_none());
        assert!(!path.exists(), "the expired file is removed");
    }

    #[test]
    fn a_truncated_jpeg_is_rejected_even_though_its_header_decodes() {
        let mut bytes = jpeg(324, 500);
        assert!(is_complete_image(&bytes));
        bytes.truncate(bytes.len() - 100);
        assert_eq!(image_dimensions(&bytes), Some((324, 500)));
        assert!(!is_complete_image(&bytes));
    }

    #[test]
    fn invalid_keys_and_corrupt_entries_are_ignored() {
        let (_dir, cache) = cache();
        assert!(
            cache
                .put("../escape", CoverSize::Thumb, "libgen.li", 66, 100, b"x")
                .is_none()
        );
        let md5 = "c".repeat(32);
        let path = cache.path(&md5, CoverSize::Thumb);
        fs::create_dir_all(cache.dir()).expect("dir");
        fs::write(&path, b"not a cache entry").expect("write");
        assert!(cache.get(&md5, CoverSize::Thumb).is_none());
    }

    #[test]
    fn cover_urls_must_name_a_known_mirror_and_a_parser_shaped_path() {
        let md5 = "a1423442916f2f3def9517a3bf4dee48";
        let target = parse_cover_target(
            &format!("https://libgen.li/fictioncovers/3913000/{md5}_small.jpg"),
            md5,
        )
        .expect("valid target");
        assert_eq!(target.host, "libgen.li");
        assert_eq!(target.path, format!("fictioncovers/3913000/{md5}"));

        assert!(
            parse_cover_target(
                &format!("https://example.com/covers/3913000/{md5}.jpg"),
                md5
            )
            .is_some(),
            "host allow-listing happens against the provider's mirrors"
        );
        assert!(
            parse_cover_target(&format!("https://libgen.li/../../etc/{md5}.jpg"), md5).is_none()
        );
        assert!(parse_cover_target("https://libgen.li/covers/3913000/other.jpg", md5).is_none());
    }

    #[test]
    fn a_small_real_image_yields_dimensions_but_html_does_not() {
        assert_eq!(image_dimensions(&jpeg(66, 100)), Some((66, 100)));
        assert!(is_complete_image(&jpeg(66, 100)));
        assert_eq!(image_dimensions(b"<html>challenge</html>"), None);
        assert!(!is_complete_image(b"<html>challenge</html>"));
        assert_eq!(image_dimensions(&[]), None);
    }

    #[test]
    fn result_cover_serialises_as_the_typed_contract() {
        let found = ResultCover::Found {
            data_url: "data:image/jpeg;base64,AA==".to_owned(),
            source: "libgen.li".to_owned(),
            width: 324,
            height: 500,
        };
        let json = serde_json::to_value(&found).expect("json");
        assert_eq!(json["state"], "found");
        assert_eq!(json["dataUrl"], "data:image/jpeg;base64,AA==");
        assert_eq!(json["source"], "libgen.li");
        assert_eq!(json["width"], 324);
        assert_eq!(json["height"], 500);

        assert_eq!(
            serde_json::to_value(ResultCover::None).expect("json"),
            serde_json::json!({ "state": "none" })
        );
        let unavailable = serde_json::to_value(ResultCover::Unavailable {
            message: "try again".to_owned(),
        })
        .expect("json");
        assert_eq!(unavailable["state"], "unavailable");
        assert_eq!(unavailable["message"], "try again");
    }
}
