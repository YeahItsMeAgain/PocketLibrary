//! The preview half of the download seam.
//!
//! A preview is deliberately not a download row: it never enters the queue,
//! never touches the library and never lands a Book. HTTP rows keep the bounded
//! range in [`super::preview`]; a torrent row asks its engine for a disposable
//! session, waits for the clip in memory, and stops that session before the
//! answer leaves this module.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;

use crate::acquisition::{AudioPreview, LibgenResult, MediaKind};
use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};

use super::DownloadManager;
use super::preview;
use super::torrent::{TorrentPlan, TorrentPreviewFailure, TorrentPreviewPhase, TorrentSource};

/// Whether a row is a torrent, by the three fields the providers use.
fn is_torrent_result(result: &LibgenResult) -> bool {
    result.infohash.is_some()
        || result.media == MediaKind::Torrent
        || result.md5.starts_with("torrent:")
}

fn preview_unavailable(reason: impl Into<String>) -> AudioPreview {
    AudioPreview::Unavailable {
        reason: reason.into(),
    }
}

fn preview_failure_reason(failure: Option<&TorrentPreviewFailure>) -> String {
    match failure {
        Some(TorrentPreviewFailure::NoAudio) => {
            "This torrent has no audio file to sample.".to_owned()
        }
        Some(TorrentPreviewFailure::Unsupported(detail)) => {
            format!("This torrent cannot be sampled: {detail}.")
        }
        Some(TorrentPreviewFailure::Metadata(detail)) => {
            format!("The torrent's file list could not be read: {detail}.")
        }
        Some(TorrentPreviewFailure::Swarm(detail)) => {
            if detail.ends_with('.') {
                detail.clone()
            } else {
                format!("{detail}.")
            }
        }
        Some(TorrentPreviewFailure::Cancelled) | None => "The sample was stopped.".to_owned(),
    }
}

impl DownloadManager {
    /// Fetch the opening seconds of an audio row over a bounded range.
    ///
    /// This bypasses the queue on purpose: a preview is not a download, is not
    /// written to disk, and can never be landed as a book.
    pub async fn preview_audio(&self, result: &LibgenResult, seconds: u32) -> Result<AudioPreview> {
        if is_torrent_result(result) {
            return self.preview_torrent_audio(result, seconds).await;
        }
        preview::fetch(&self.file_client, result, seconds).await
    }

    /// Stop an in-flight torrent sample. The HTTP preview is a bounded GET and
    /// needs none; a sample already in memory has already stopped its session.
    pub fn cancel_audio_preview(&self, key: &str) {
        let key = key.trim().to_ascii_lowercase();
        if let Ok(previews) = self.previews.lock()
            && let Some(flag) = previews.get(&key)
        {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Build a small sample from the swarm without touching the queue.
    async fn preview_torrent_audio(
        &self,
        result: &LibgenResult,
        seconds: u32,
    ) -> Result<AudioPreview> {
        let key = result.md5.trim().to_ascii_lowercase();
        let stop = Arc::new(AtomicBool::new(false));
        self.previews
            .lock()
            .map_err(|_| Error::LockPoisoned)?
            .insert(key.clone(), Arc::clone(&stop));

        let outcome = self
            .preview_torrent(result, seconds, Arc::clone(&stop))
            .await;
        if let Ok(mut previews) = self.previews.lock() {
            previews.remove(&key);
        }
        outcome
    }

    async fn preview_torrent(
        &self,
        result: &LibgenResult,
        seconds: u32,
        stop: Arc<AtomicBool>,
    ) -> Result<AudioPreview> {
        let Some(engine) = &self.torrent_engine else {
            return Ok(preview_unavailable(
                "This build cannot play a torrent sample.",
            ));
        };
        let hash = match result
            .infohash
            .as_deref()
            .or_else(|| result.md5.strip_prefix("torrent:"))
        {
            Some(hash) => match crate::acquisition::torrent::parse_infohash(hash) {
                Ok(hash) => hash,
                Err(error) => return Ok(preview_unavailable(error.to_string())),
            },
            None => return Ok(preview_unavailable("This row carries no torrent hash.")),
        };
        let cache_url = result
            .mirrors
            .iter()
            .map(|link| link.url.as_str())
            .find(|url| !crate::acquisition::torrent::is_magnet(url))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                format!(
                    "{}/torrent/{hash}.torrent",
                    crate::acquisition::torrent::TORRENT_BASE
                )
            });
        let magnet = result
            .mirrors
            .iter()
            .map(|link| link.url.as_str())
            .find(|url| crate::acquisition::torrent::is_magnet(url))
            .map(str::to_owned);

        let (source, name, files, total_bytes, trackers) = match self
            .fetch_cached_torrent(&cache_url, &hash)
            .await
        {
            Ok((bytes, meta)) => (
                TorrentSource::Bytes(bytes),
                meta.name,
                meta.files,
                meta.total_bytes,
                meta.trackers,
            ),
            Err(error) => {
                let Some(link) = magnet else {
                    return Ok(preview_unavailable(format!(
                        "The torrent file could not be fetched: {error}"
                    )));
                };
                log_event(
                    Level::Warn,
                    "torrent.preview",
                    &format!(
                        "torrent {hash}: the .torrent cache refused ({error}); resolving the sample's file list from the page's magnet"
                    ),
                );
                match TorrentSource::magnet(&link, &hash) {
                    Ok(source) => (
                        source,
                        result.title.clone(),
                        Vec::new(),
                        0,
                        crate::acquisition::torrent::magnet_trackers(&link),
                    ),
                    Err(error) => return Ok(preview_unavailable(error.to_string())),
                }
            }
        };

        let staging = self.temp_dir.join("previews").join(&hash);
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        let plan = TorrentPlan {
            info_hash: hash.clone(),
            name,
            save_dir: staging,
            trackers,
            files,
            total_bytes,
            source,
            options: crate::download::torrent::TorrentOptions::new(),
        };
        let transfer = match engine.preview(&plan, seconds, result.bitrate_kbps) {
            Ok(transfer) => transfer,
            Err(error) => return Ok(preview_unavailable(error.to_string())),
        };
        let deadline = Instant::now() + Duration::from_secs(85);
        loop {
            if stop.load(Ordering::SeqCst) {
                transfer.cancel();
                return Ok(preview_unavailable("The sample was stopped."));
            }
            let progress = transfer.progress();
            match progress.phase {
                TorrentPreviewPhase::Ready => {
                    let Some(clip) = progress.clip else {
                        return Ok(preview_unavailable(
                            "The sample finished without any audio.",
                        ));
                    };
                    return Ok(AudioPreview::Ready {
                        data_url: format!(
                            "data:{};base64,{}",
                            clip.mime_type,
                            base64::engine::general_purpose::STANDARD.encode(&clip.bytes)
                        ),
                        mime_type: clip.mime_type,
                        seconds: clip.seconds,
                    });
                }
                TorrentPreviewPhase::Failed => {
                    return Ok(preview_unavailable(preview_failure_reason(
                        progress.failure.as_ref(),
                    )));
                }
                TorrentPreviewPhase::Preparing => {}
            }
            if Instant::now() >= deadline {
                transfer.cancel();
                return Ok(preview_unavailable(
                    "The swarm did not deliver the sample in time.",
                ));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}
