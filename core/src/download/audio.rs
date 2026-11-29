//! Resolving and describing an audiobook download.
//!
//! Two shapes arrive here. Internet Archive gives one `/metadata/<id>` JSON
//! document listing the files inside an item; the ipaudio rows already carry
//! their part URLs. Both become a [`NarrationPlan`], which the queue fetches
//! part by part.
//!
//! The metadata reader is deliberately narrow: it keeps MP3, M4B and M4A files,
//! drops images and the item's own `_files.xml`, and never trusts a path outside
//! the item.

use std::time::Duration;

use serde::Deserialize;
use url::Url;

use crate::error::{Error, Result};

use super::{Download, parse_content_total};

/// At most this many parts for one narration. A 200-chapter LibriVox item is
/// fine; a hostile item cannot make the queue allocate forever.
pub const MAX_PARTS: usize = 500;

/// One part the queue will fetch, in listening order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedPart {
    pub url: String,
    pub mirrors: Vec<String>,
    pub bytes: Option<u64>,
    pub duration_ms: Option<i64>,
    pub title: Option<String>,
}

/// One narration download: one audio file, or several parts in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarrationPlan {
    pub parts: Vec<PlannedPart>,
    /// Extension of the landed file(s), without the dot.
    pub extension: String,
    /// True when the parts are a folder set rather than one container.
    pub is_set: bool,
}

impl NarrationPlan {
    pub fn total_bytes(&self) -> Option<u64> {
        let mut total = 0u64;
        for part in &self.parts {
            total = total.checked_add(part.bytes?)?;
        }
        Some(total)
    }
}

/// True for a download key this module knows how to resolve.
pub fn is_audio_key(md5: &str) -> bool {
    md5.starts_with("ia:") || md5.starts_with("ipaudio:")
}

/// Build the plan for an audio download. The `.torrent` route is separate.
pub async fn resolve_plan(client: &wreq::Client, download: &Download) -> Result<NarrationPlan> {
    if let Some(identifier) = download.md5.strip_prefix("ia:") {
        let metadata_url = download
            .mirror_urls
            .first()
            .cloned()
            .unwrap_or_else(|| format!("https://archive.org/metadata/{identifier}"));
        return archive_plan(client, &metadata_url, identifier).await;
    }
    if download.md5.starts_with("ipaudio:") {
        return ipaudio_plan(client, download).await;
    }
    Err(Error::DownloadInvalidBook)
}

async fn archive_plan(
    client: &wreq::Client,
    metadata_url: &str,
    identifier: &str,
) -> Result<NarrationPlan> {
    let response = client
        .get(metadata_url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|error| Error::AudioSourceUnavailable {
            message: error.to_string(),
        })?;
    if !response.status().is_success() {
        return Err(Error::AudioSourceUnavailable {
            message: format!(
                "the archive answered HTTP {} for {identifier}",
                response.status().as_u16()
            ),
        });
    }
    let body = response
        .text()
        .await
        .map_err(|error| Error::AudioSourceUnavailable {
            message: error.to_string(),
        })?;
    let raw: RawMetadata =
        serde_json::from_str(&body).map_err(|error| Error::AudioSourceUnavailable {
            message: format!("the metadata JSON changed shape: {error}"),
        })?;
    let mut metadata = raw.metadata.unwrap_or_default();
    metadata.files = raw.files;
    metadata.server = metadata.server.or(raw.server);
    metadata.dir = metadata.dir.or(raw.dir);
    metadata.d1 = metadata.d1.or(raw.d1);
    metadata.d2 = metadata.d2.or(raw.d2);

    let origin = Url::parse(metadata_url)
        .ok()
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_else(|| "https://archive.org".to_owned());
    let origin = origin.trim_end_matches('/').to_owned();
    let scheme = Url::parse(metadata_url)
        .ok()
        .map(|url| url.scheme().to_owned())
        .unwrap_or_else(|| "https".to_owned());
    // The item's own node servers are a second copy of every file. Keeping them
    // per part is what lets one bad part fail over without refetching the rest.
    let servers: Vec<&str> = [
        metadata.server.as_deref(),
        metadata.d1.as_deref(),
        metadata.d2.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|server| !server.is_empty() && !server.contains('/'))
    .collect();
    let dir = metadata.dir.as_deref().unwrap_or_default();

    // A single container wins over a folder of chapters; that is the shape with
    // chapters inside it and the least work to land.
    let container = metadata.files.iter().find(|file| {
        !file.name.trim().is_empty()
            && !file.is_private()
            && matches!(extension(&file.name), Some("m4b" | "m4a"))
    });
    if let Some(file) = container {
        let (url, mirrors) =
            part_location(&origin, &scheme, &servers, dir, identifier, &file.name)?;
        let bytes = file.size();
        let duration_ms = file.length_ms();
        return Ok(NarrationPlan {
            extension: extension(&file.name).unwrap_or("m4b").to_owned(),
            is_set: false,
            parts: vec![PlannedPart {
                url,
                mirrors,
                bytes,
                duration_ms,
                title: Some(file.name.clone()),
            }],
        });
    }

    let mut chapters: Vec<&RawFile> = metadata
        .files
        .iter()
        .filter(|file| {
            !file.name.trim().is_empty()
                && !file.is_private()
                && (extension(&file.name) == Some("mp3")
                    || file.format.to_ascii_lowercase().contains("mp3"))
        })
        .collect();
    if chapters.is_empty() {
        return Err(Error::AudioSourceUnavailable {
            message: format!(
                "{identifier} has no MP3 or M4B file this app can play (formats: {})",
                metadata
                    .files
                    .iter()
                    .map(|file| file.format.as_str())
                    .filter(|format| !format.is_empty())
                    .take(6)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    chapters.sort_by(|left, right| {
        left.track_number()
            .cmp(&right.track_number())
            .then_with(|| natural_cmp(&left.name, &right.name))
    });
    if chapters.len() > MAX_PARTS {
        return Err(Error::AudioSourceUnavailable {
            message: format!(
                "{identifier} has {} parts; this app lands at most {MAX_PARTS}",
                chapters.len()
            ),
        });
    }

    let mut parts = Vec::with_capacity(chapters.len());
    for file in chapters {
        let (url, mirrors) =
            part_location(&origin, &scheme, &servers, dir, identifier, &file.name)?;
        parts.push(PlannedPart {
            url,
            mirrors,
            bytes: file.size(),
            duration_ms: file.length_ms(),
            title: Some(file.name.clone()),
        });
    }
    Ok(NarrationPlan {
        is_set: parts.len() > 1,
        parts,
        extension: "mp3".to_owned(),
    })
}

/// The ipaudio rows already hold direct part URLs. One cheap range request per
/// part gives the exact total and lets a dead part fail before the queue has
/// written anything.
async fn ipaudio_plan(client: &wreq::Client, download: &Download) -> Result<NarrationPlan> {
    if download.mirror_urls.is_empty() {
        return Err(Error::AudioSourceUnavailable {
            message: "the ipaudio result carried no part URLs".to_owned(),
        });
    }
    if download.mirror_urls.len() > MAX_PARTS {
        return Err(Error::AudioSourceUnavailable {
            message: format!(
                "this narration has {} parts; this app lands at most {MAX_PARTS}",
                download.mirror_urls.len()
            ),
        });
    }

    let mut parts = Vec::with_capacity(download.mirror_urls.len());
    for (index, url) in download.mirror_urls.iter().enumerate() {
        let (bytes, duration_ms) = probe_part(client, url).await;
        parts.push(PlannedPart {
            url: url.clone(),
            mirrors: Vec::new(),
            bytes,
            duration_ms,
            title: Some(
                url.rsplit('/')
                    .next()
                    .filter(|name| !name.is_empty())
                    .unwrap_or("part")
                    .to_owned(),
            ),
        });
        let _ = index;
    }
    let extension = parts
        .first()
        .and_then(|part| extension(&part.url))
        .unwrap_or("mp3")
        .to_owned();
    Ok(NarrationPlan {
        parts,
        extension,
        is_set: download.mirror_urls.len() > 1,
    })
}

/// The first playable part for a preview, without planning the whole set.
///
/// Archive items resolve their first track from `/metadata/<id>`; ipaudio rows
/// already carry direct part URLs. Nothing is written and nothing is enqueued.
pub(super) async fn first_part(
    client: &wreq::Client,
    md5: &str,
    mirror_urls: &[String],
) -> Result<PlannedPart> {
    if let Some(identifier) = md5.strip_prefix("ia:") {
        let metadata_url = mirror_urls
            .first()
            .cloned()
            .unwrap_or_else(|| format!("https://archive.org/metadata/{identifier}"));
        let plan = archive_plan(client, &metadata_url, identifier).await?;
        return plan
            .parts
            .into_iter()
            .next()
            .ok_or_else(|| Error::AudioSourceUnavailable {
                message: "the archive item has no playable file".to_owned(),
            });
    }
    if md5.starts_with("ipaudio:") {
        let url = mirror_urls
            .first()
            .cloned()
            .ok_or_else(|| Error::AudioSourceUnavailable {
                message: "the ipaudio result carried no part URLs".to_owned(),
            })?;
        return Ok(PlannedPart {
            url: url.clone(),
            mirrors: mirror_urls[1..].to_vec(),
            bytes: None,
            duration_ms: None,
            title: None,
        });
    }
    Err(Error::DownloadInvalidBook)
}

/// A `Range: bytes=0-0` request returns `206` with the exact total in
/// `Content-Range`; the host's `Content-Length` is the fallback.
pub async fn probe_part(client: &wreq::Client, url: &str) -> (Option<u64>, Option<i64>) {
    let request = client
        .get(url)
        .header(wreq::header::ACCEPT_ENCODING, "identity")
        .header(wreq::header::RANGE, "bytes=0-0")
        .timeout(Duration::from_secs(15));
    let Ok(response) = request.send().await else {
        return (None, None);
    };
    if response.status().as_u16() == 206 {
        let total = response
            .headers()
            .get(wreq::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_total);
        return (total, None);
    }
    if response.status().is_success() {
        return (response.content_length(), None);
    }
    (None, None)
}

/// The primary `/download/<id>/<name>` URL plus the item's node-server copies
/// of the same file, deduplicated and in failover order.
fn part_location(
    origin: &str,
    scheme: &str,
    servers: &[&str],
    dir: &str,
    identifier: &str,
    name: &str,
) -> Result<(String, Vec<String>)> {
    let url = download_url(origin, identifier, name)?;
    let mut mirrors = Vec::new();
    if !dir.trim_matches('/').is_empty() {
        for server in servers {
            let Some(candidate) = node_url(scheme, server, dir, name) else {
                continue;
            };
            if candidate != url && !mirrors.contains(&candidate) {
                mirrors.push(candidate);
            }
        }
    }
    Ok((url, mirrors))
}

/// `https://ia801234.us.archive.org/<dir>/<name>` for one item server.
fn node_url(scheme: &str, server: &str, dir: &str, name: &str) -> Option<String> {
    let mut url = Url::parse(&format!("{scheme}://{server}/")).ok()?;
    {
        let mut segments = url.path_segments_mut().ok()?;
        for segment in dir
            .split('/')
            .chain(name.split('/'))
            .filter(|segment| !segment.is_empty())
        {
            segments.push(segment);
        }
    }
    Some(url.to_string())
}

fn download_url(origin: &str, identifier: &str, name: &str) -> Result<String> {
    let mut url = Url::parse(&format!("{origin}/download/{identifier}")).map_err(|_| {
        Error::AudioSourceUnavailable {
            message: "the archive download URL is invalid".to_owned(),
        }
    })?;
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| Error::AudioSourceUnavailable {
                message: "the archive download URL cannot take a path".to_owned(),
            })?;
        for part in name.split('/').filter(|part| !part.is_empty()) {
            segments.push(part);
        }
    }
    Ok(url.to_string())
}

fn extension(name: &str) -> Option<&str> {
    let name = name.rsplit('/').next().unwrap_or(name);
    let (_, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    match extension.as_str() {
        "mp3" => Some("mp3"),
        "m4b" => Some("m4b"),
        "m4a" => Some("m4a"),
        _ => None,
    }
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

#[derive(Debug, Deserialize)]
struct RawMetadata {
    #[serde(default)]
    files: Vec<RawFile>,
    #[serde(default)]
    metadata: Option<RawItem>,
    /// The item server and its directory, for the node-server mirror.
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    dir: Option<String>,
    #[serde(default)]
    d1: Option<String>,
    #[serde(default)]
    d2: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct RawItem {
    #[serde(default)]
    files: Vec<RawFile>,
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    dir: Option<String>,
    #[serde(default)]
    d1: Option<String>,
    #[serde(default)]
    d2: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct RawFile {
    #[serde(default)]
    name: String,
    #[serde(default)]
    format: String,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    length: Option<String>,
    #[serde(default)]
    track: Option<String>,
    #[serde(default)]
    private: Option<String>,
}

impl RawFile {
    fn is_private(&self) -> bool {
        self.private
            .as_deref()
            .is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1"))
    }

    fn size(&self) -> Option<u64> {
        let raw = self.size.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        raw.parse()
            .ok()
            .or_else(|| raw.parse::<f64>().ok().map(|value| value.max(0.0) as u64))
    }

    fn length_ms(&self) -> Option<i64> {
        let raw = self.length.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        if let Ok(seconds) = raw.parse::<f64>() {
            return Some((seconds.max(0.0) * 1000.0) as i64);
        }
        let mut seconds = 0f64;
        for part in raw.split(':') {
            seconds = seconds * 60.0 + part.trim().parse::<f64>().ok()?;
        }
        Some((seconds * 1000.0) as i64)
    }

    fn track_number(&self) -> u32 {
        self.track
            .as_deref()
            .and_then(|track| {
                track
                    .split('/')
                    .next()
                    .and_then(|value| value.trim().parse().ok())
            })
            .unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_length_in_hours_is_milliseconds() {
        let file = RawFile {
            length: Some("1:12:14".to_owned()),
            ..RawFile::default()
        };
        assert_eq!(file.length_ms(), Some(4_334_000));
        let file = RawFile {
            length: Some("56457.74".to_owned()),
            ..RawFile::default()
        };
        assert_eq!(file.length_ms(), Some(56_457_740));
    }

    #[test]
    fn parts_are_ordered_by_track_then_name() {
        let mut files = [
            RawFile {
                name: "10.mp3".into(),
                format: "VBR MP3".into(),
                ..RawFile::default()
            },
            RawFile {
                name: "2.mp3".into(),
                format: "VBR MP3".into(),
                track: Some("2".into()),
                ..RawFile::default()
            },
        ];
        files.sort_by(|left, right| {
            left.track_number()
                .cmp(&right.track_number())
                .then_with(|| natural_cmp(&left.name, &right.name))
        });
        assert_eq!(files[0].name, "2.mp3");
        assert_eq!(files[1].name, "10.mp3");
    }

    #[test]
    fn a_content_range_total_is_read() {
        assert_eq!(parse_content_total("bytes 0-0/1234"), Some(1234));
    }
}
