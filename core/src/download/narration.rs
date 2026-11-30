//! Landing a narration download: a direct single file, a folder of parts, or
//! the staged output of the torrent engine seam.
//!
//! Both entry points write through the same [`DownloadSink`](super::DownloadSink)
//! and call the same `land_audio_download` service path as any other import.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::acquisition::torrent::TorrentFile;
use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};
use crate::identity;
use crate::metadata;
use crate::models::{BookFormat, Download, DownloadPhase, Landing};
use crate::service::LandedAudioFile;

use super::audio;
use super::filename::{audio_filename, part_filename, unique_filename};
use super::torrent::{TorrentOptions, TorrentPlan, TorrentSource, assert_no_upload};
use super::{
    DownloadManager, DownloadSink, FIRST_BYTE_TIMEOUT, MIRROR_BACKOFF, MIRROR_PASSES,
    ProgressCursor, mirror_host, sleep_unless_cancelled, validate_magic,
};

impl DownloadManager {
    /// Fetch a single file or a folder set, write it through the sink, and land
    /// it as one narration. Parts resume independently: a failure on part 5
    /// never re-fetches parts 1–4.
    pub(super) async fn fetch_audio_and_land(
        &self,
        download: &Download,
        cancel: &AtomicBool,
        sink: &dyn DownloadSink,
    ) -> Result<()> {
        self.ensure_temp_dir()?;
        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Resolving);
        let plan = audio::resolve_plan(&self.file_client, download).await?;
        let total = plan.total_bytes();
        if let Some(total) = total {
            let _ = self.service.update_download_progress(
                download.id,
                0,
                Some(total),
                DownloadPhase::Connecting,
            );
        }

        let parts_dir = self.temp_dir.join(format!("{}.parts", download.id));
        fs::create_dir_all(&parts_dir).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        let mut completed = 0u64;
        let part_count = plan.parts.len();

        for (index, part) in plan.parts.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                let _ = fs::remove_dir_all(&parts_dir);
                return Ok(());
            }
            let path = parts_dir.join(format!("{index:04}.part"));
            let _ = self.service.update_download_part(
                download.id,
                (index + 1) as u32,
                part_count as u32,
            );
            let _ =
                self.service
                    .update_download_attempt(download.id, &mirror_host(&part.url), None);
            let mut urls = Vec::with_capacity(1 + part.mirrors.len());
            urls.push(part.url.clone());
            urls.extend(part.mirrors.iter().cloned());
            let mut last_error = None;
            let mut done = false;
            for pass in 0..MIRROR_PASSES {
                if pass > 0 {
                    let delay = MIRROR_BACKOFF[(pass - 1).min(MIRROR_BACKOFF.len() - 1)];
                    if !sleep_unless_cancelled(cancel, delay).await {
                        let _ = fs::remove_dir_all(&parts_dir);
                        return Ok(());
                    }
                }
                for url in &urls {
                    match self
                        .fetch_to_path(
                            download,
                            url,
                            &path,
                            cancel,
                            ProgressCursor { completed, total },
                            part.bytes,
                        )
                        .await
                    {
                        Ok(()) => {
                            if cancel.load(Ordering::SeqCst) {
                                let _ = fs::remove_dir_all(&parts_dir);
                                return Ok(());
                            }
                            done = true;
                            break;
                        }
                        Err(error @ Error::DownloadDisk { .. }) => return Err(error),
                        Err(error) => last_error = Some(error),
                    }
                }
                if done {
                    break;
                }
            }
            if !done {
                // A mirror that served HTML or another book is a bad mirror, not
                // a bad set: the loop above already tried the next URL with a
                // clean part file. Only when every mirror is wrong do we report
                // the wrong-magic reason itself.
                return Err(match last_error {
                    Some(error @ Error::DownloadWrongMagic { .. }) => error,
                    other => Error::AudioPartUnavailable {
                        part: index + 1,
                        message: other
                            .map(|error| error.to_string())
                            .unwrap_or_else(|| "every mirror refused".to_owned()),
                    },
                });
            }
            completed =
                completed.saturating_add(fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0));
        }

        if cancel.load(Ordering::SeqCst) {
            let _ = fs::remove_dir_all(&parts_dir);
            return Ok(());
        }

        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Verifying);
        for index in 0..plan.parts.len() {
            let path = parts_dir.join(format!("{index:04}.part"));
            let mut head = [0u8; 8];
            let mut file = fs::File::open(&path).map_err(|error| Error::DownloadDisk {
                message: error.to_string(),
            })?;
            let read = file.read(&mut head).unwrap_or(0);
            if let Err(error) = validate_magic(BookFormat::Audio, &head[..read]) {
                let _ = fs::remove_dir_all(&parts_dir);
                return Err(error);
            }
        }

        let pattern = self.service.download_naming()?;
        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Landing);
        let mut landed = Vec::with_capacity(plan.parts.len());
        let (landing_folder, landed_name);
        {
            let _guard = self.write_lock.lock().map_err(|_| Error::LockPoisoned)?;
            let folder = self.service.audio_download_folder(download)?;
            let mut taken = sink.list_dir(&folder).unwrap_or_default();
            for (index, part) in plan.parts.iter().enumerate() {
                let path = parts_dir.join(format!("{index:04}.part"));
                let base = if plan.is_set {
                    part_filename(part.title.as_deref(), index, &plan.extension)
                } else {
                    audio_filename(download, &pattern, &plan.extension)
                };
                let name = unique_filename(taken.clone(), &base);
                taken.push(name.clone());
                let sink_name = crate::library_layout::join(&folder, &name);
                let bytes = fs::read(&path).map_err(|error| Error::DownloadDisk {
                    message: error.to_string(),
                })?;
                let parsed = metadata::extract(BookFormat::Audio, &bytes, &name)
                    .map_err(|_| Error::DownloadInvalidBook)?;
                let actual = sink.write_file_at(&sink_name, &bytes)?;
                landed.push(LandedAudioFile {
                    name: crate::library_layout::basename(&actual).to_owned(),
                    path: actual,
                    content_hash: identity::content_hash(&bytes),
                    quick_key: identity::quick_key(&bytes),
                    bytes: bytes.len() as u64,
                    duration_ms: parsed.duration_ms,
                    title: parsed.title,
                });
                drop(bytes);
            }
            landing_folder = landed
                .first()
                .map(|file| crate::library_layout::folder_of(&file.path).to_owned())
                .unwrap_or_default();
            landed_name = if plan.is_set {
                landing_folder.clone()
            } else {
                landed
                    .first()
                    .map(|file| file.path.clone())
                    .unwrap_or_default()
            };
        }

        let cover = self.acquisition_cover(download).await;
        let landing = match self.service.land_audio_download(
            download,
            Some(landing_folder.as_str()),
            &landed,
            cover.as_deref(),
        ) {
            Ok(landing) => landing,
            Err(error) => {
                let _ = fs::remove_dir_all(&parts_dir);
                return Err(error);
            }
        };
        match landing {
            Landing::Added { book_id, .. } => {
                self.service
                    .complete_download(download.id, book_id, &landed_name, false)?;
            }
            Landing::Duplicate { book_id } => {
                self.service
                    .complete_download(download.id, book_id, &landed_name, true)?;
            }
        }
        let _ = fs::remove_dir_all(&parts_dir);
        Ok(())
    }

    /// Fetch the jacket a torrent result printed, once, while its download is
    /// landing. A missing or broken image is simply absent: the import still
    /// lands and the shelf gets the generated plate.
    async fn acquisition_cover(&self, download: &Download) -> Option<Vec<u8>> {
        if download.source != "torrent" {
            return None;
        }
        let url = self
            .service
            .download_cover_url(download.id)
            .ok()
            .flatten()?;
        let parsed = url::Url::parse(url.trim()).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        // The file client follows a CDN's redirects; the page client does not.
        let response = self
            .file_client
            .get(parsed.as_str())
            .header(
                wreq::header::ACCEPT,
                "image/avif,image/webp,image/apng,image/*,*/*;q=0.8",
            )
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let content_type = response
            .headers()
            .get(wreq::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !content_type.is_empty() && !content_type.starts_with("image/") {
            return None;
        }
        if response
            .content_length()
            .is_some_and(|length| length > crate::cover::MAX_ONLINE_COVER_BYTES as u64)
        {
            return None;
        }
        let bytes = response.bytes().await.ok()?;
        if bytes.is_empty() || bytes.len() > crate::cover::MAX_ONLINE_COVER_BYTES {
            return None;
        }
        Some(bytes.to_vec())
    }

    /// Resolve a torrent's metadata, stage its directory and hand it to the
    /// engine seam. A build without the engine fails the row with a plain
    /// reason after the `.torrent` has been fetched, parsed and recorded.
    ///
    /// The `.torrent` cache is best effort: when it refuses, a row that carries
    /// a magnet built from the page's hash and trackers still downloads, and the
    /// engine resolves the file list from the swarm (ADR 0010).
    pub(super) async fn fetch_torrent_and_land(
        &self,
        download: &Download,
        cancel: &AtomicBool,
        sink: &dyn DownloadSink,
    ) -> Result<()> {
        let hash = download
            .md5
            .strip_prefix("torrent:")
            .unwrap_or_default()
            .to_owned();
        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Resolving);
        // The row carries what the page knew: the cache URL, and a magnet the
        // page parser built from the hash and trackers it printed.
        let cache_url = download
            .mirror_urls
            .iter()
            .find(|url| !crate::acquisition::torrent::is_magnet(url))
            .cloned()
            .unwrap_or_else(|| {
                format!(
                    "{}/torrent/{hash}.torrent",
                    crate::acquisition::torrent::TORRENT_BASE
                )
            });
        let magnet = download
            .mirror_urls
            .iter()
            .find(|url| crate::acquisition::torrent::is_magnet(url))
            .cloned();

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
                // No magnet means the cache was the only route; keep the
                // failure up front, exactly as before.
                let Some(link) = magnet else {
                    return Err(error);
                };
                log_event(
                    Level::Warn,
                    "torrent.cache",
                    &format!(
                        "torrent {hash}: the .torrent cache refused ({error}); resolving the file list from the swarm through the page's magnet"
                    ),
                );
                let _ = self.service.update_download_attempt(
                    download.id,
                    "magnet",
                    Some("The .torrent cache refused; asking the swarm for the file list."),
                );
                (
                    TorrentSource::magnet(&link, &hash)?,
                    download.title.clone(),
                    Vec::new(),
                    0,
                    crate::acquisition::torrent::magnet_trackers(&link),
                )
            }
        };

        let staging = self.temp_dir.join("torrents").join(download.id.to_string());
        fs::create_dir_all(&staging).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        let plan = TorrentPlan {
            info_hash: hash.clone(),
            name,
            save_dir: staging.clone(),
            trackers,
            files,
            total_bytes,
            source,
            options: TorrentOptions::new(),
        };
        assert_no_upload(&plan)?;
        if let Some(total) = Some(plan.total_bytes).filter(|total| *total > 0) {
            let _ = self.service.update_download_progress(
                download.id,
                0,
                Some(total),
                DownloadPhase::Downloading,
            );
        }
        let origin = if plan.source.magnet_link().is_some() {
            "the page's magnet (the file list comes from the swarm)"
        } else {
            "the cached .torrent"
        };
        log_event(
            Level::Info,
            "torrent.announce",
            &format!(
                "torrent {}: {} files, {} bytes, {} trackers from {origin}; upload disabled, no seeding{}",
                plan.info_hash,
                plan.files.len(),
                plan.total_bytes,
                plan.trackers.len(),
                if self.torrent_engine.is_some() {
                    ""
                } else {
                    "; this build has no engine, so no announce was sent"
                }
            ),
        );

        let Some(engine) = &self.torrent_engine else {
            return Err(Error::TorrentEngineUnavailable {
                message: format!(
                    "the torrent for {} was resolved and staging is ready at {}; the BitTorrent engine is not included in this build",
                    plan.info_hash,
                    staging.display()
                ),
            });
        };
        let transfer = engine.start(&plan)?;
        loop {
            if cancel.load(Ordering::SeqCst) {
                transfer.cancel();
                return Ok(());
            }
            let progress = transfer.progress();
            // A session that never starts, or a swarm that gives up, must fail
            // the row with an existing code instead of leaving it queued
            // forever. Pieces already staged stay for the retry.
            if let Some(failure) = progress.failure {
                return Err(failure.error());
            }
            let _ = self.service.update_download_progress(
                download.id,
                progress.bytes,
                Some(progress.total_bytes.max(plan.total_bytes)),
                DownloadPhase::Downloading,
            );
            if progress.finished {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Landing);
        // The transfer is the only thing that knows what finished, so its list
        // is the set the queue lands. Only an engine that reports no list at
        // all falls back to the `.torrent`'s own audio extension rule, and then
        // still only to files that exist in staging.
        let mut finished = transfer.finished_files();
        if finished.is_empty() {
            finished = staged_audio_files(&staging, &plan.files);
        }
        if finished.is_empty() {
            return Err(Error::DownloadInvalidBook);
        }
        let mut landed = Vec::with_capacity(finished.len());
        let folder_name;
        {
            let _guard = self.write_lock.lock().map_err(|_| Error::LockPoisoned)?;
            let folder = self.service.audio_download_folder(download)?;
            let mut taken = sink.list_dir(&folder).unwrap_or_default();
            for (index, staged) in finished.iter().enumerate() {
                let relative = staged
                    .strip_prefix(&staging)
                    .unwrap_or(staged)
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let extension = relative
                    .rsplit_once('.')
                    .map(|(_, extension)| extension)
                    .unwrap_or("mp3");
                let base = part_filename(Some(&relative), index, extension);
                let name = unique_filename(taken.clone(), &base);
                taken.push(name.clone());
                let sink_name = crate::library_layout::join(&folder, &name);
                let bytes = fs::metadata(staged)
                    .map(|meta| meta.len())
                    .map_err(|error| Error::DownloadDisk {
                        message: error.to_string(),
                    })?;
                let parsed = staged_audio_metadata(staged, &name, bytes)?;
                // The narration itself never goes through a slice: the sink
                // copies the staged file in bounded chunks, which is what lets
                // a 900 MB M4B land on a phone.
                let actual = sink.write_file_from_path_at(&sink_name, staged)?;
                landed.push(LandedAudioFile {
                    name: crate::library_layout::basename(&actual).to_owned(),
                    path: actual,
                    content_hash: identity::content_hash_path(staged).map_err(|error| {
                        Error::DownloadDisk {
                            message: error.to_string(),
                        }
                    })?,
                    quick_key: identity::quick_key_path(staged).map_err(|error| {
                        Error::DownloadDisk {
                            message: error.to_string(),
                        }
                    })?,
                    bytes,
                    duration_ms: parsed.as_ref().and_then(|parsed| parsed.duration_ms),
                    title: parsed.and_then(|parsed| parsed.title),
                });
            }
            folder_name = landed
                .first()
                .map(|file| crate::library_layout::folder_of(&file.path).to_owned())
                .unwrap_or_default();
        }
        let cover = self.acquisition_cover(download).await;
        let landing = self.service.land_audio_download(
            download,
            Some(folder_name.as_str()),
            &landed,
            cover.as_deref(),
        )?;
        match landing {
            Landing::Added { book_id, .. } => {
                self.service
                    .complete_download(download.id, book_id, &folder_name, false)?;
            }
            Landing::Duplicate { book_id } => {
                self.service
                    .complete_download(download.id, book_id, &folder_name, true)?;
            }
        }
        let _ = fs::remove_dir_all(&staging);
        Ok(())
    }

    /// Fetch the `.torrent` from the row's cache and verify it describes
    /// `hash`. Any failure — a refusal, an HTML challenge, unreadable bencode —
    /// is what the magnet fallback is for, so the error is returned as-is.
    pub(super) async fn fetch_cached_torrent(
        &self,
        url: &str,
        hash: &str,
    ) -> Result<(Vec<u8>, crate::acquisition::torrent::TorrentMeta)> {
        let response = self
            .page_client
            .get(url)
            .timeout(FIRST_BYTE_TIMEOUT)
            .send()
            .await
            .map_err(|error| Error::TorrentUnavailable {
                message: error.to_string(),
            })?;
        if !response.status().is_success() {
            return Err(Error::TorrentUnavailable {
                message: format!("the cache answered HTTP {}", response.status().as_u16()),
            });
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| Error::TorrentUnavailable {
                message: error.to_string(),
            })?;
        let meta = crate::acquisition::torrent::parse_torrent(&bytes)?;
        if meta.info_hash != hash {
            return Err(Error::TorrentFormatChanged {
                message: "the .torrent describes a different info hash".to_owned(),
            });
        }
        Ok((bytes.to_vec(), meta))
    }
}

/// Bytes of a staged narration read for the container check and its duration.
///
/// A faststart `.m4b` keeps `moov` in the front, so the head is enough. A file
/// that keeps it at the end lands with an unknown duration instead of being
/// refused: the swarm already verified every piece against the torrent's own
/// hashes, so the only check that still matters here is that this is audio.
const STAGED_HEAD: u64 = 8 * 1024 * 1024;

/// Check a staged file is audio and read what its container says.
///
/// `length` is the file's complete size. When the head holds all of it, a
/// metadata failure is still a wrong-book failure, exactly as for an HTTP
/// download; when it does not, the head may simply be missing `moov`, so the
/// book lands without a duration rather than being thrown away. An MP3 is the
/// one format whose duration a head cannot describe, so its frames are counted
/// from the file instead.
fn staged_audio_metadata(
    path: &Path,
    name: &str,
    length: u64,
) -> Result<Option<metadata::ParsedMetadata>> {
    let mut file = fs::File::open(path).map_err(|error| Error::DownloadDisk {
        message: error.to_string(),
    })?;
    let mut head = Vec::new();
    file.by_ref()
        .take(STAGED_HEAD)
        .read_to_end(&mut head)
        .map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
    validate_magic(BookFormat::Audio, &head)?;
    let truncated = length > STAGED_HEAD;
    let mut parsed = if truncated {
        // A cut box chain is expected here, and an MP4's `moov` usually sits in
        // front of the cut; the prefix reader uses the duration it can see.
        metadata::extract_audio_prefix(&head, name)
    } else {
        metadata::extract(BookFormat::Audio, &head, name).map_err(|_| Error::DownloadInvalidBook)?
    };
    if truncated && metadata::is_mp3(&head) {
        // A frame count from the head is short; the file's own count is exact.
        parsed.duration_ms =
            metadata::mp3_duration_path(path).map_err(|error| Error::DownloadDisk {
                message: error.to_string(),
            })?;
    }
    Ok(Some(parsed))
}

/// Staged files for an engine that reports no finished list.
///
/// The `.torrent` file list is the only remaining answer, filtered by the audio
/// extension rule and by what actually exists: the engine creates every file it
/// is told about, so a cover or a notes file must never be landed.
fn staged_audio_files(staging: &Path, files: &[TorrentFile]) -> Vec<PathBuf> {
    let mut staged: Vec<PathBuf> = files
        .iter()
        .filter(|file| crate::acquisition::torrent::is_audio_path(&file.path))
        .map(|file| staging.join(&file.path))
        .filter(|path| path.is_file())
        .collect();
    staged.sort();
    staged
}

pub(super) fn message_for(error: &Error) -> String {
    match error {
        Error::DownloadMirrorFailed { .. } => {
            "Trying another mirror failed. Try again in a moment.".to_owned()
        }
        Error::DownloadExpiredKey => {
            "The download key expired. Retry to mint a new one.".to_owned()
        }
        Error::DownloadTruncated => {
            "The file arrived incomplete. Retry to resume where it stopped.".to_owned()
        }
        Error::DownloadWrongMagic { .. } => {
            "The mirror sent a file that is not the requested book.".to_owned()
        }
        Error::DownloadDisk { .. } => {
            "The book could not be written to the library folder.".to_owned()
        }
        Error::Offline => "The network is unavailable. Your shelf is unaffected.".to_owned(),
        Error::AudioSourceUnavailable { .. } => {
            "The audiobook catalogue did not answer. Try again in a moment.".to_owned()
        }
        Error::AudioPartUnavailable { part, .. } => format!(
            "Part {part} could not be fetched. Retry; the parts already downloaded are kept."
        ),
        Error::TorrentInvalidHash { .. } => {
            "Paste a 40-character info hash or a magnet link.".to_owned()
        }
        Error::TorrentFormatChanged { .. } => {
            "That .torrent could not be read. The hash may be incomplete.".to_owned()
        }
        Error::TorrentUnavailable { .. } => {
            "The .torrent for that hash could not be fetched. Try again.".to_owned()
        }
        Error::TorrentEngineUnavailable { .. } => {
            "The .torrent was fetched and staged, but this build has no BitTorrent engine yet."
                .to_owned()
        }
        Error::TorrentUploadDisabled => "Torrent downloads never upload or seed.".to_owned(),
        other => other.to_string(),
    }
}
