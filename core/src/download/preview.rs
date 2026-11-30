//! Audio preview: a bounded byte range from the first playable part.
//!
//! The desk lets someone hear the narrator before queueing a download. The
//! bytes are cut by a Range request and held in memory for one data URL; they
//! never reach the download queue or the library, so a preview cannot become a
//! book. Torrents have no reachable URL before the payload lands, so they say
//! so instead of presenting a control that cannot work.

use std::time::Duration;

use base64::Engine as _;
use futures_util::StreamExt;
use wreq::header::{ACCEPT, ACCEPT_ENCODING, RANGE};

use crate::acquisition::{AudioPreview, LibgenResult, MediaKind};
use crate::error::{Error, Result};

use super::audio::first_part;

/// Long enough to judge a narrator, short enough to stay a range request.
pub const PREVIEW_SECONDS: u32 = 45;
const MIN_SECONDS: u32 = 30;
const MAX_SECONDS: u32 = 60;
/// A hard ceiling even when a source lies about its bitrate.
const MAX_PREVIEW_BYTES: u64 = 4_000_000;
const MIN_PREVIEW_BYTES: u64 = 192_000;

/// Clamp a requested window into the 30–60 second band.
pub fn clamp_window(seconds: u32) -> u32 {
    seconds.clamp(MIN_SECONDS, MAX_SECONDS)
}

/// How many bytes cover `seconds` at this bitrate, bounded both ways.
pub fn byte_window(bitrate_kbps: Option<u32>, seconds: u32) -> u64 {
    let rate = u64::from(bitrate_kbps.unwrap_or(128).clamp(32, 320));
    (rate * 125 * u64::from(clamp_window(seconds))).clamp(MIN_PREVIEW_BYTES, MAX_PREVIEW_BYTES)
}

fn mime_type(url: &str) -> &'static str {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let extension = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "m4a" | "m4b" | "mp4" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        _ => "audio/mpeg",
    }
}

/// Read at most `limit` bytes, even when the host ignores Range and starts a
/// full response. The rest of the body is dropped with the connection.
async fn read_capped(response: wreq::Response, limit: u64) -> Vec<u8> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while (body.len() as u64) < limit {
        let Some(next) = stream.next().await else {
            break;
        };
        let Ok(chunk) = next else {
            break;
        };
        let remaining = (limit - body.len() as u64) as usize;
        body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
    }
    body
}

/// Fetch the opening seconds of one row, or explain honestly why it cannot.
pub async fn fetch(
    client: &wreq::Client,
    result: &LibgenResult,
    seconds: u32,
) -> Result<AudioPreview> {
    if result.infohash.is_some()
        || result.media == MediaKind::Torrent
        || result.md5.starts_with("torrent:")
    {
        return Ok(AudioPreview::Unavailable {
            reason: "Torrent results carry no preview; download the set to listen.".to_owned(),
        });
    }
    if result.media == MediaKind::Book {
        return Ok(AudioPreview::Unavailable {
            reason: "This row is a reading file, not a recording.".to_owned(),
        });
    }

    let direct = result
        .parts
        .iter()
        .find(|part| !part.url.trim().is_empty())
        .map(|part| part.url.clone());
    let url = match direct {
        Some(url) => url,
        None => {
            let mirrors: Vec<String> = result.mirrors.iter().map(|link| link.url.clone()).collect();
            match first_part(client, &result.md5, &mirrors).await {
                Ok(part) => part.url,
                Err(Error::DownloadInvalidBook) => {
                    return Ok(AudioPreview::Unavailable {
                        reason: "This source offers no playable part for a preview.".to_owned(),
                    });
                }
                Err(error) => {
                    return Ok(AudioPreview::Unavailable {
                        reason: error.to_string(),
                    });
                }
            }
        }
    };

    let window = clamp_window(if seconds == 0 {
        PREVIEW_SECONDS
    } else {
        seconds
    });
    let limit = byte_window(result.bitrate_kbps, window);
    let request = client
        .get(&url)
        .header(RANGE, format!("bytes=0-{}", limit.saturating_sub(1)))
        .header(ACCEPT_ENCODING, "identity")
        .header(ACCEPT, "audio/*, */*;q=0.5")
        .timeout(Duration::from_secs(20));
    let response = request.send().await.map_err(|_| Error::Offline)?;
    let status = response.status();
    if !status.is_success() {
        return Ok(AudioPreview::Unavailable {
            reason: format!(
                "The host answered HTTP {} instead of a preview range.",
                status.as_u16()
            ),
        });
    }
    let bytes = read_capped(response, limit).await;
    if bytes.is_empty() {
        return Ok(AudioPreview::Unavailable {
            reason: "The host sent no audio bytes for the preview.".to_owned(),
        });
    }
    let mime_type = mime_type(&url);
    Ok(AudioPreview::Ready {
        data_url: format!(
            "data:{mime_type};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        ),
        mime_type: mime_type.to_owned(),
        seconds: window,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_stays_between_thirty_and_sixty_seconds() {
        assert_eq!(clamp_window(5), 30);
        assert_eq!(clamp_window(45), 45);
        assert_eq!(clamp_window(600), 60);
    }

    #[test]
    fn the_byte_window_is_a_range_not_a_file() {
        // 128 kbps for 45 seconds is about 720 KB.
        assert_eq!(byte_window(Some(128), 45), 720_000);
        // A low bitrate still gets a usable floor.
        assert_eq!(byte_window(Some(16), 45), MIN_PREVIEW_BYTES);
        // A lying bitrate is clamped to 320 kbps, still inside the ceiling.
        let high = byte_window(Some(9_999), 60);
        assert_eq!(high, 320 * 125 * 60);
        assert!(high <= MAX_PREVIEW_BYTES);
    }

    #[test]
    fn mime_types_follow_the_part_extension() {
        assert_eq!(mime_type("https://x/01.mp3?token=1"), "audio/mpeg");
        assert_eq!(mime_type("https://x/book.m4b"), "audio/mp4");
        assert_eq!(mime_type("https://x/book.ogg"), "audio/ogg");
    }
}
