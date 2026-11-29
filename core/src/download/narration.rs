//! Landing a narration download: a direct single file, a folder of parts, or
//! the staged output of the torrent engine seam.
//!
//! Both entry points write through the same [`DownloadSink`](super::DownloadSink)
//! and call the same `land_audio_download` service path as any other import.

use std::fs;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};
use crate::identity;
use crate::metadata;
use crate::models::{BookFormat, Download, DownloadPhase, Landing};
use crate::service::LandedAudioFile;

use super::audio;
use super::filename::{audio_filename, audio_folder, part_filename, unique_filename};
use super::torrent::{TorrentOptions, TorrentPlan, assert_no_upload};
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
        let landed_name;
        {
            let _guard = self.write_lock.lock().map_err(|_| Error::LockPoisoned)?;
            let root = sink.list_root()?;
            let folder = plan
                .is_set
                .then(|| audio_folder(root.clone(), download, &pattern));
            let mut taken: Vec<String> = Vec::new();
            for (index, part) in plan.parts.iter().enumerate() {
                let path = parts_dir.join(format!("{index:04}.part"));
                let name = if folder.is_some() {
                    let base = part_filename(part.title.as_deref(), index, &plan.extension);
                    unique_filename(taken.clone(), &base)
                } else {
                    unique_filename(
                        root.clone(),
                        &audio_filename(download, &pattern, &plan.extension),
                    )
                };
                taken.push(name.clone());
                let sink_name = folder
                    .as_ref()
                    .map(|folder| format!("{folder}/{name}"))
                    .unwrap_or_else(|| name.clone());
                let bytes = fs::read(&path).map_err(|error| Error::DownloadDisk {
                    message: error.to_string(),
                })?;
                let parsed = metadata::extract(BookFormat::Audio, &bytes, &name)
                    .map_err(|_| Error::DownloadInvalidBook)?;
                sink.write_file(&sink_name, &bytes)?;
                landed.push(LandedAudioFile {
                    name: sink_name.clone(),
                    path: sink_name,
                    content_hash: identity::content_hash(&bytes),
                    quick_key: identity::quick_key(&bytes),
                    bytes: bytes.len() as u64,
                    duration_ms: parsed.duration_ms,
                    title: parsed.title,
                });
                drop(bytes);
            }
            landed_name = folder.unwrap_or_else(|| {
                landed
                    .first()
                    .map(|file| file.name.clone())
                    .unwrap_or_default()
            });
        }

        let landing = match self.service.land_audio_download(
            download,
            plan.is_set.then_some(landed_name.as_str()),
            &landed,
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

    /// Resolve a torrent's metadata, stage its directory and hand it to the
    /// engine seam. A build without the engine fails the row with a plain
    /// reason after the `.torrent` has been fetched, parsed and recorded.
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
        let url = download.mirror_urls.first().cloned().unwrap_or_else(|| {
            format!(
                "{}/torrent/{hash}.torrent",
                crate::acquisition::torrent::TORRENT_BASE
            )
        });
        let response = self
            .page_client
            .get(&url)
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

        let staging = self.temp_dir.join("torrents").join(download.id.to_string());
        fs::create_dir_all(&staging).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        let plan = TorrentPlan {
            info_hash: meta.info_hash.clone(),
            name: meta.name.clone(),
            save_dir: staging.clone(),
            trackers: meta.trackers.clone(),
            files: meta.files.clone(),
            total_bytes: meta.total_bytes,
            torrent_bytes: bytes.to_vec(),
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
        log_event(
            Level::Info,
            "torrent.announce",
            &format!(
                "torrent {}: {} files, {} bytes, {} trackers; upload disabled, no seeding{}",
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
                    "the .torrent for {} was fetched and staging is ready at {}; the BitTorrent engine is not included in this build",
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
        let audio_files: Vec<_> = meta
            .files
            .iter()
            .filter(|file| {
                matches!(
                    file.path
                        .rsplit_once('.')
                        .map(|(_, extension)| extension.to_ascii_lowercase())
                        .as_deref(),
                    Some("m4b" | "m4a" | "mp3")
                )
            })
            .collect();
        if audio_files.is_empty() {
            return Err(Error::DownloadInvalidBook);
        }
        let pattern = self.service.download_naming()?;
        let mut landed = Vec::with_capacity(audio_files.len());
        let folder_name;
        {
            let _guard = self.write_lock.lock().map_err(|_| Error::LockPoisoned)?;
            let root = sink.list_root()?;
            let folder = audio_folder(root, download, &pattern);
            let mut taken: Vec<String> = Vec::new();
            for (index, file) in audio_files.iter().enumerate() {
                let staged = staging.join(&file.path);
                let bytes = fs::read(&staged).map_err(|error| Error::DownloadDisk {
                    message: error.to_string(),
                })?;
                let extension = file
                    .path
                    .rsplit_once('.')
                    .map(|(_, extension)| extension)
                    .unwrap_or("mp3");
                let base = part_filename(Some(&file.path), index, extension);
                let name = unique_filename(taken.clone(), &base);
                taken.push(name.clone());
                let sink_name = format!("{folder}/{name}");
                let parsed = metadata::extract(BookFormat::Audio, &bytes, &name)
                    .map_err(|_| Error::DownloadInvalidBook)?;
                sink.write_file(&sink_name, &bytes)?;
                landed.push(LandedAudioFile {
                    name: sink_name.clone(),
                    path: sink_name,
                    content_hash: identity::content_hash(&bytes),
                    quick_key: identity::quick_key(&bytes),
                    bytes: bytes.len() as u64,
                    duration_ms: parsed.duration_ms,
                    title: parsed.title,
                });
            }
            folder_name = folder;
        }
        let landing =
            self.service
                .land_audio_download(download, Some(folder_name.as_str()), &landed)?;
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
        let _ = folder_name;
        Ok(())
    }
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
