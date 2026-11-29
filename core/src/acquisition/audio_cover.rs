//! Jackets for the two audio catalogues.
//!
//! The audio providers do not use Libgen's cover paths: an Internet Archive
//! row points at `/services/img/<identifier>` and an ipaudio page embeds the
//! publisher's JPEG. This module fetches either into the same data-URL contract
//! the book previews use, with a small in-memory cache per provider.
//!
//! Two rules mirror the book path: a missing image is `none`, never an error,
//! and a transport failure is `unavailable` so the reader may retry. Catalogue
//! artwork is often smaller than a printed jacket (165x257 on ipaudio, 180x45
//! for an Archive item with no art), so both preview sizes use the thumbnail
//! gate: the shop window should show the provider's own image rather than
//! refuse it for being under a book-cover floor.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::cover::gate;

use super::{CoverSize, ResultCover};

const COVER_CACHE_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const COVER_CACHE_MAX: usize = 128;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const UNAVAILABLE_MESSAGE: &str =
    "The catalogue did not answer for this jacket. Search still works; try the cover again.";

/// A per-provider, in-memory cover cache keyed by result key and size.
#[derive(Debug, Default)]
pub(crate) struct AudioCoverCache {
    entries: Mutex<HashMap<String, (Instant, ResultCover)>>,
}

impl AudioCoverCache {
    pub(crate) fn get(&self, key: &str) -> Option<ResultCover> {
        let mut cache = self.entries.lock().ok()?;
        match cache.get(key) {
            Some((at, answer)) if at.elapsed() < COVER_CACHE_TTL => Some(answer.clone()),
            Some(_) => {
                cache.remove(key);
                None
            }
            None => None,
        }
    }

    pub(crate) fn put(&self, key: String, answer: &ResultCover) {
        let Ok(mut cache) = self.entries.lock() else {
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

/// A cache key for one provider result at one size.
pub(crate) fn cache_key(result_key: &str, size: CoverSize) -> String {
    let label = match size {
        CoverSize::Thumb => "thumb",
        CoverSize::Full => "full",
    };
    format!("{result_key}\u{0}{label}")
}

/// Fetch one catalogue image as the typed cover answer.
pub(crate) async fn fetch(client: &wreq::Client, url: &str, source: &str) -> ResultCover {
    let request = client
        .get(url)
        .header(wreq::header::ACCEPT, "image/*")
        .timeout(REQUEST_TIMEOUT);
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
        // A challenge page is not a jacket, but it is not proof of absence.
        return ResultCover::Unavailable {
            message: UNAVAILABLE_MESSAGE.to_owned(),
        };
    }
    let Ok(bytes) = response.bytes().await else {
        return ResultCover::Unavailable {
            message: UNAVAILABLE_MESSAGE.to_owned(),
        };
    };
    // Both sizes use the thumbnail floor: provider artwork is often smaller
    // than a printed book jacket, and `AsIs` keeps the provider's own image.
    let policy = gate::Policy::Preview(gate::PreviewSize::Thumb);
    match gate::admit(&bytes, policy, content_type.as_deref()) {
        Ok(jacket) => ResultCover::Found {
            data_url: gate::data_url(&jacket.bytes),
            source: source.to_owned(),
            width: jacket.width,
            height: jacket.height,
        },
        Err(gate::CoverRejection::Incomplete | gate::CoverRejection::UnsupportedFormat) => {
            ResultCover::Unavailable {
                message: UNAVAILABLE_MESSAGE.to_owned(),
            }
        }
        Err(_) => ResultCover::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_result_has_one_entry_per_size() {
        let cache = AudioCoverCache::default();
        assert!(cache.get(&cache_key("ia:book", CoverSize::Thumb)).is_none());
        let found = ResultCover::Found {
            data_url: "data:image/jpeg;base64,AA==".to_owned(),
            source: "archive.org".to_owned(),
            width: 180,
            height: 45,
        };
        cache.put(cache_key("ia:book", CoverSize::Thumb), &found);
        assert_eq!(
            cache.get(&cache_key("ia:book", CoverSize::Thumb)),
            Some(found.clone())
        );
        assert!(cache.get(&cache_key("ia:book", CoverSize::Full)).is_none());
        assert!(
            cache
                .get(&cache_key("ipaudio:host:1", CoverSize::Thumb))
                .is_none()
        );
    }
}
