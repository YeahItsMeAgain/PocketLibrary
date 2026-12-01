//! The download queue: resolve a Libgen result, fetch it over a resumable
//! HTTP/1.1 connection, validate the bytes, deduplicate and land the book.
//!
//! The network and the library folder are both seams. The HTTP side is a real
//! `wreq` client (browser-impersonated for the mirror pages, HTTP/1.1 for the
//! CDN); tests point it at a local fake server. The destination is
//! [`DownloadSink`], implemented by SAF on Android and by an in-memory fake in
//! tests. Nothing here needs Tauri.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use scraper::{Html, Selector};
use url::Url;
use wreq::header::{ACCEPT_ENCODING, CONTENT_RANGE, LOCATION, RANGE};
use wreq_util::Emulation;

use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};
use crate::models::{BookFormat, Download, DownloadPhase, DownloadRequest, Landing};
use crate::service::Service;

mod audio;
mod filename;
mod narration;
mod preview;
mod preview_queue;
mod rqbit_engine;
mod rqbit_preview;
mod sink;
mod torrent;
mod torrent_preview;

pub use filename::{proposed_filename, unique_filename};
pub use rqbit_engine::RqbitEngine;
pub use sink::{COPY_CHUNK, DownloadSink, copy_in_chunks};
pub use torrent::{
    TorrentEngine, TorrentFailure, TorrentPhase, TorrentPlan, TorrentPreviewClip,
    TorrentPreviewFailure, TorrentPreviewPhase, TorrentPreviewProgress, TorrentPreviewTransfer,
    TorrentProgress, TorrentSource, TorrentTransfer,
};

/// How many times the whole mirror list is walked for a transient failure.
///
/// The first pass is the attempt. The rest exist for the phone, not the host:
/// a screen going off puts the radio down for a moment, and a transfer that
/// treated that as fatal failed in the background while the same file
/// downloaded fine in the foreground. Four waits add up to under a minute,
/// which outlasts a doze dip without pretending a dead connection will heal.
const MIRROR_PASSES: usize = 5;
/// Waits between mirror-list passes: a flicker is retried at once, a radio
/// that went down with the screen gets time to come back.
const MIRROR_BACKOFF: [Duration; 4] = [
    Duration::from_millis(400),
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(25),
];
/// How often a backoff checks the cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(25);
/// Longest a running body may go without a byte before the mirror is treated
/// as stalled. A healthy slow mirror still reports chunks more often than this;
/// a dead one fails over in half a minute instead of hanging for the whole
/// client timeout.
const STREAM_STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest wait for response headers after the connection is accepted. A
/// Cloudflare-protected host can hold a socket open without ever answering;
/// without this bound the queue sits in `connecting` for the whole client
/// timeout and never reaches the next mirror.
const FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(12);
/// Throttle persisted progress to something a phone can poll without writing
/// SQLite for every 16 KiB chunk. The first byte and the final byte are always
/// written, so the bar never starts from a stale zero or stops short.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Where a part's bytes sit in the whole narration's bar.
#[derive(Debug, Clone, Copy)]
struct ProgressCursor {
    completed: u64,
    total: Option<u64>,
}

/// The persisted queue plus the two-client resolver/downloader.
pub struct DownloadManager {
    service: Arc<Service>,
    temp_dir: PathBuf,
    page_client: wreq::Client,
    file_client: wreq::Client,
    cancel: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    /// In-flight torrent samples, keyed by the row's md5. Cancelling one stops
    /// its disposable session; it never touches the download queue.
    previews: Mutex<HashMap<String, Arc<AtomicBool>>>,
    processing: AtomicBool,
    write_lock: Mutex<()>,
    torrent_engine: Option<Arc<dyn TorrentEngine>>,
}

impl DownloadManager {
    pub(crate) fn new(service: Arc<Service>, temp_dir: PathBuf) -> Result<Self> {
        let page_client = wreq::Client::builder()
            .emulation(Emulation::Chrome136)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(12))
            .redirect(wreq::redirect::Policy::none())
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (download_page_client): {error}");
                Error::Offline
            })?;
        let file_client = wreq::Client::builder()
            .http1_only()
            .connect_timeout(Duration::from_secs(10))
            // A large book on a slow mirror can legitimately take minutes; a
            // dead stream is caught by STREAM_STALL_TIMEOUT instead.
            .timeout(Duration::from_secs(1800))
            .redirect(wreq::redirect::Policy::limited(8))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (download_file_client): {error}");
                Error::Offline
            })?;
        Ok(Self {
            service,
            temp_dir,
            page_client,
            file_client,
            cancel: Mutex::new(HashMap::new()),
            previews: Mutex::new(HashMap::new()),
            processing: AtomicBool::new(false),
            write_lock: Mutex::new(()),
            torrent_engine: None,
        })
    }

    /// Give the queue its BitTorrent engine. The engine is always handed
    /// upload-disabled options; a build without one fails torrent rows with
    /// `torrent_engine_unavailable` instead of pretending to download.
    pub fn with_torrent_engine(mut self, engine: Arc<dyn TorrentEngine>) -> Self {
        self.torrent_engine = Some(engine);
        self
    }

    /// Remove the engine again. Tests use this so a torrent row stops at the
    /// no-engine answer without opening a swarm; production installs one once.
    pub fn remove_torrent_engine(&mut self) {
        self.torrent_engine = None;
    }

    /// Queue a result. A completed md5 is answered from download history; an
    /// already-queued md5 is returned instead of being queued twice.
    pub fn enqueue(&self, request: DownloadRequest) -> Result<Download> {
        if let Some(completed) = self.service.completed_download_for_md5(&request.md5)? {
            log_event(
                Level::Info,
                "download.duplicate",
                &format!("{} is already complete", request.title),
            );
            return self.service.insert_duplicate_download(
                &request,
                completed.book_id,
                completed.filename.as_deref(),
            );
        }
        let download = self.service.insert_download(&request)?;
        log_event(
            Level::Info,
            "download.queued",
            &format!(
                "{} ({:?} from {}) as download {}",
                request.title, request.format, request.source, download.id
            ),
        );
        Ok(download)
    }

    pub fn list(&self) -> Result<Vec<Download>> {
        self.service.list_downloads()
    }

    pub fn cancel(&self, id: i64) -> Result<()> {
        if let Some(flag) = self
            .cancel
            .lock()
            .map_err(|_| Error::LockPoisoned)?
            .get(&id)
        {
            flag.store(true, Ordering::SeqCst);
        }
        self.service.mark_download_cancelled(id)?;
        if let Ok(mut map) = self.cancel.lock() {
            map.remove(&id);
        }
        log_event(
            Level::Info,
            "download.cancelled",
            &format!("download {id} cancelled"),
        );
        Ok(())
    }

    pub fn retry(&self, id: i64) -> Result<Download> {
        let download = self.service.retry_download(id)?;
        log_event(
            Level::Info,
            "download.retried",
            &format!("download {id} returned to the queue"),
        );
        Ok(download)
    }

    /// Run queued rows, at most two at a time, until the queue is empty.
    ///
    /// Only one loop runs per manager; a second call is a no-op. Interrupted
    /// rows are first returned to the queue so a relaunch resumes them.
    pub async fn process(&self, sink: &dyn DownloadSink) -> Result<()> {
        if self
            .processing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(());
        }
        let result = self.process_loop(sink).await;
        self.processing.store(false, Ordering::SeqCst);
        result
    }

    async fn process_loop(&self, sink: &dyn DownloadSink) -> Result<()> {
        self.service.recover_downloads()?;
        loop {
            let batch = self.service.claim_queued_downloads(2)?;
            if batch.is_empty() {
                break;
            }
            let work = batch.iter().map(|download| self.run_one(download, sink));
            futures_util::future::join_all(work).await;
        }
        Ok(())
    }

    async fn run_one(&self, download: &Download, sink: &dyn DownloadSink) {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.cancel.lock() {
            map.insert(download.id, Arc::clone(&flag));
        }
        let outcome = self.fetch_and_land(download, &flag, sink).await;
        if let Ok(mut map) = self.cancel.lock() {
            map.remove(&download.id);
        }
        if flag.load(Ordering::SeqCst) {
            // Keep the `.part`: a retry resumes from it with a Range request.
            let _ = self.service.mark_download_cancelled(download.id);
            log_event(
                Level::Info,
                "download.cancelled",
                &format!("{} ({}) cancelled", download.title, download.id),
            );
            return;
        }
        match outcome {
            Ok(()) => {
                log_event(
                    Level::Info,
                    "download.completed",
                    &format!("{} ({}) landed", download.title, download.id),
                );
            }
            Err(error) => {
                let code = error.code();
                eprintln!(
                    "pocketlibrary: download {} failed ({code}): {error}",
                    download.id
                );
                log_event(
                    Level::Error,
                    "download.failed",
                    &format!("{} ({}): {code}: {error}", download.title, download.id),
                );
                let _ =
                    self.service
                        .fail_download(download.id, code, &narration::message_for(&error));
            }
        }
    }

    async fn fetch_and_land(
        &self,
        download: &Download,
        cancel: &AtomicBool,
        sink: &dyn DownloadSink,
    ) -> Result<()> {
        if download.md5.starts_with("torrent:") {
            return self.fetch_torrent_and_land(download, cancel, sink).await;
        }
        if audio::is_audio_key(&download.md5) {
            return self.fetch_audio_and_land(download, cancel, sink).await;
        }
        self.ensure_temp_dir()?;
        let part = self.part_path(download.id);

        let mirrors = if download.mirror_urls.is_empty() {
            vec![String::new()]
        } else {
            download.mirror_urls.clone()
        };
        let mut last_error = None;
        let mut landed = false;
        // A 5xx from one owner can lift seconds later, and a radio that slept
        // with the screen comes back by itself, so the whole list is walked
        // again after bounded waits. Disk, truncated and wrong-magic failures
        // are about the bytes and stay terminal.
        for pass in 0..MIRROR_PASSES {
            if pass > 0 {
                let delay = MIRROR_BACKOFF[(pass - 1).min(MIRROR_BACKOFF.len() - 1)];
                if !sleep_unless_cancelled(cancel, delay).await {
                    return Ok(());
                }
                log_event(
                    Level::Info,
                    "download.mirror_retry",
                    &format!(
                        "download {} retrying the mirror list (pass {}/{MIRROR_PASSES})",
                        download.id,
                        pass + 1
                    ),
                );
            }
            for (index, mirror) in mirrors.iter().enumerate() {
                if cancel.load(Ordering::SeqCst) {
                    return Ok(());
                }
                let host = mirror_host(mirror);
                let note = (index > 0).then_some("Trying another mirror…");
                let _ = self
                    .service
                    .update_download_attempt(download.id, &host, note);
                // The key can expire between minting and fetching; one fresh
                // mint per mirror is enough before failing over.
                for _attempt in 0..2 {
                    if cancel.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    let _ = self
                        .service
                        .update_download_phase(download.id, DownloadPhase::Resolving);
                    let result = async {
                        let url = if direct_file_mirror(&download.md5, mirror) {
                            mirror.to_owned()
                        } else {
                            self.resolve(mirror).await?
                        };
                        self.fetch_to_part(download, &url, &part, cancel).await
                    }
                    .await;
                    match result {
                        Ok(()) => {
                            landed = true;
                            break;
                        }
                        Err(Error::DownloadExpiredKey) => {
                            last_error = Some(Error::DownloadExpiredKey);
                            continue;
                        }
                        Err(error) => {
                            last_error = Some(error);
                            break;
                        }
                    }
                }
                if landed {
                    break;
                }
            }
            if landed
                || !matches!(
                    last_error,
                    Some(Error::DownloadMirrorFailed { .. }) | Some(Error::Offline)
                )
            {
                break;
            }
        }
        if !landed {
            return Err(last_error.unwrap_or(Error::DownloadMirrorFailed {
                message: "no mirror could serve the file".to_owned(),
            }));
        }
        if cancel.load(Ordering::SeqCst) {
            return Ok(());
        }

        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Verifying);
        let bytes = fs::read(&part).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        if let Err(error) = self.validate_magic(download.format, &bytes) {
            // Never let a retry append to bytes that are not this book.
            self.remove_part(download.id);
            return Err(error);
        }

        if let Some(book_id) = self
            .service
            .find_book_by_hash(&crate::identity::content_hash(&bytes))?
        {
            // The book already exists; there is no new file to name. Never put
            // the library path on the download row: it is serialised to the UI.
            self.service
                .complete_download(download.id, book_id, "", true)?;
            self.remove_part(download.id);
            return Ok(());
        }

        let pattern = self.service.download_naming()?;
        let _ = self
            .service
            .update_download_phase(download.id, DownloadPhase::Landing);
        let path = {
            // Hold the lock across the write so two concurrent downloads
            // cannot both choose the same free name.
            let _guard = self.write_lock.lock().map_err(|_| Error::LockPoisoned)?;
            let folder = self
                .service
                .download_folder(&download.authors, &download.title)?;
            let taken = sink.list_dir(&folder).unwrap_or_default();
            let name = unique_filename(taken, &proposed_filename(download, &pattern));
            let path = crate::library_layout::join(&folder, &name);
            sink.write_file_at(&path, &bytes)?
        };

        let landing = match self.service.land_download(&path, &bytes) {
            Ok(landing) => landing,
            Err(error @ Error::DownloadInvalidBook) => {
                self.remove_part(download.id);
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        match landing {
            Landing::Added { book_id, .. } => {
                self.service
                    .complete_download(download.id, book_id, &path, false)?;
            }
            Landing::Duplicate { book_id } => {
                self.service
                    .complete_download(download.id, book_id, &path, true)?;
            }
        }
        self.remove_part(download.id);
        Ok(())
    }

    fn ensure_temp_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.temp_dir).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })
    }

    fn part_path(&self, id: i64) -> PathBuf {
        self.temp_dir.join(format!("{id}.part"))
    }

    fn remove_part(&self, id: i64) {
        let _ = fs::remove_file(self.part_path(id));
    }

    /// Resolve `ads.php` to the short-lived `get.php` link, then follow its
    /// redirect without downloading the CDN payload here.
    async fn resolve(&self, mirror_url: &str) -> Result<String> {
        let mut get_url = if is_get_url(mirror_url) {
            mirror_url.to_owned()
        } else {
            let mut current = mirror_url.to_owned();
            let mut found = None;
            for _ in 0..5 {
                let response = self
                    .page_client
                    .get(&current)
                    .send()
                    .await
                    .map_err(|_| Error::Offline)?;
                let status = response.status();
                if status.is_redirection() {
                    current = join_url(&current, &header(&response, LOCATION)?)?;
                    continue;
                }
                if !status.is_success() {
                    return Err(Error::DownloadMirrorFailed {
                        message: format!("ads page answered {status}"),
                    });
                }
                let body = response.text().await.map_err(|_| Error::Offline)?;
                found = extract_get_url(&body, &current);
                break;
            }
            found.ok_or_else(|| Error::DownloadMirrorFailed {
                message: "the ads page had no download link".to_owned(),
            })?
        };

        // Some mirrors redirect the ads link straight to get.php. Keep the
        // resolution bounded.
        for _ in 0..3 {
            let response = self
                .page_client
                .get(&get_url)
                .send()
                .await
                .map_err(|_| Error::Offline)?;
            let status = response.status();
            if status.is_redirection() {
                return join_url(&get_url, &header(&response, LOCATION)?);
            }
            if matches!(status.as_u16(), 401 | 403 | 404 | 410) {
                return Err(Error::DownloadExpiredKey);
            }
            if status.as_u16() == 416 {
                return Err(Error::DownloadExpiredKey);
            }
            if !status.is_success() {
                return Err(Error::DownloadMirrorFailed {
                    message: format!("get.php answered {status}"),
                });
            }
            let content_type = response
                .headers()
                .get(wreq::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            if content_type.contains("html") || content_type.is_empty() {
                let body = response.text().await.map_err(|_| Error::Offline)?;
                if let Some(next) = extract_get_url(&body, &get_url)
                    && next != get_url
                {
                    get_url = next;
                    continue;
                }
                return Err(Error::DownloadMirrorFailed {
                    message: "get.php did not redirect to a file".to_owned(),
                });
            }
            // A streaming get.php: let the file client fetch it.
            return Ok(get_url);
        }
        Err(Error::DownloadMirrorFailed {
            message: "too many download redirects".to_owned(),
        })
    }

    async fn fetch_to_part(
        &self,
        download: &Download,
        url: &str,
        part: &Path,
        cancel: &AtomicBool,
    ) -> Result<()> {
        self.fetch_to_path(
            download,
            url,
            part,
            cancel,
            ProgressCursor {
                completed: 0,
                total: None,
            },
            None,
        )
        .await
    }

    /// Fetch one URL into `part`, resuming from its current length. The cursor
    /// carries the bytes already complete in a set and the whole narration's
    /// size, so a set's bar moves across parts. `expected` is the part's planned
    /// size: when the file already holds it, the part is complete and no range
    /// request is made (a request from the end would answer 416).
    async fn fetch_to_path(
        &self,
        download: &Download,
        url: &str,
        part: &Path,
        cancel: &AtomicBool,
        cursor: ProgressCursor,
        expected: Option<u64>,
    ) -> Result<()> {
        let mut existing = fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
        if let Some(expected) = expected {
            if existing > expected {
                // A stale or oversized partial is not this part's resume point.
                let _ = fs::remove_file(part);
                existing = 0;
            } else if existing > 0 && existing == expected {
                if resume_is_playable(download.format, part) {
                    self.service.update_download_progress(
                        download.id,
                        cursor.completed + existing,
                        cursor.total.or(Some(cursor.completed + existing)),
                        DownloadPhase::Downloading,
                    )?;
                    return Ok(());
                }
                // Whole in size, but not the audio we expected: refetch it.
                let _ = fs::remove_file(part);
                existing = 0;
            }
        }
        let mut request = self
            .file_client
            .get(url)
            .header(ACCEPT_ENCODING, "identity");
        if existing > 0 {
            request = request.header(RANGE, format!("bytes={existing}-"));
        }
        self.service
            .update_download_phase(download.id, DownloadPhase::Connecting)?;
        let response = match tokio::time::timeout(FIRST_BYTE_TIMEOUT, request.send()).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) => return Err(Error::Offline),
            Err(_) => {
                return Err(Error::DownloadMirrorFailed {
                    message: format!(
                        "the mirror did not answer within {} seconds",
                        FIRST_BYTE_TIMEOUT.as_secs()
                    ),
                });
            }
        };
        let status = response.status();
        if status.as_u16() == 416 {
            // The resume point is at or past the end. A `Content-Range: bytes
            // */total` that matches the local file means the part is complete;
            // anything else is a changed file, so drop the partial and let the
            // next attempt start clean instead of appending to bad bytes.
            let full = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_content_total);
            if existing > 0 && full == Some(existing) {
                if resume_is_playable(download.format, part) {
                    self.service.update_download_progress(
                        download.id,
                        cursor.completed + existing,
                        cursor.total.or(Some(cursor.completed + existing)),
                        DownloadPhase::Downloading,
                    )?;
                    return Ok(());
                }
                let _ = fs::remove_file(part);
                return Err(Error::DownloadMirrorFailed {
                    message: "the complete file at the resume point is not this book".to_owned(),
                });
            }
            let _ = fs::remove_file(part);
            if existing == 0 {
                return Err(Error::DownloadExpiredKey);
            }
            return Err(Error::DownloadMirrorFailed {
                message: "the mirror rejected the resume point; the part will restart".to_owned(),
            });
        }
        if matches!(status.as_u16(), 401 | 403 | 404 | 410) {
            return Err(Error::DownloadExpiredKey);
        }
        if !(status.is_success() || status.as_u16() == 206) {
            return Err(Error::DownloadMirrorFailed {
                message: format!("file request answered {status}"),
            });
        }

        let content_range = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .map(parse_content_range);
        let total;
        if status.as_u16() == 206 {
            match content_range.flatten() {
                Some((start, length, full)) => {
                    if start != existing {
                        // The server ignored our offset; restart honestly.
                        existing = 0;
                        let _ = fs::remove_file(part);
                    }
                    total = full.unwrap_or(start + length);
                }
                None => {
                    return Err(Error::DownloadTruncated);
                }
            }
        } else {
            // A full response replaces any partial file. Without a declared
            // length we cannot distinguish a complete body from a truncated
            // one, so reject it rather than trusting the local file size.
            existing = 0;
            let Some(length) = response.content_length() else {
                return Err(Error::DownloadTruncated);
            };
            total = length;
        }

        self.service.update_download_progress(
            download.id,
            cursor.completed + existing,
            cursor.total.or(Some(cursor.completed + total)),
            DownloadPhase::Downloading,
        )?;
        if existing > 0 && existing == total {
            return Ok(());
        }

        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(existing > 0)
            .truncate(existing == 0)
            .open(part)
            .map_err(|error| Error::DownloadDisk {
                message: error.to_string(),
            })?;

        let mut written = existing;
        let mut last_progress = Instant::now();
        let narration_total = cursor.total.or(Some(cursor.completed + total));
        let mut stream = response.bytes_stream();
        loop {
            let next = match tokio::time::timeout(STREAM_STALL_TIMEOUT, stream.next()).await {
                Ok(next) => next,
                Err(_) => {
                    let _ = self.service.update_download_progress(
                        download.id,
                        cursor.completed + written,
                        narration_total,
                        DownloadPhase::Downloading,
                    );
                    return Err(Error::DownloadMirrorFailed {
                        message: format!(
                            "the mirror stopped sending after {written} of {total} bytes"
                        ),
                    });
                }
            };
            let Some(chunk) = next else { break };
            if cancel.load(Ordering::SeqCst) {
                let _ = self.service.update_download_progress(
                    download.id,
                    cursor.completed + written,
                    narration_total,
                    DownloadPhase::Downloading,
                );
                return Ok(());
            }
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(_) => {
                    // Keep the resume point even when the body dies mid-stream.
                    let _ = self.service.update_download_progress(
                        download.id,
                        cursor.completed + written,
                        narration_total,
                        DownloadPhase::Downloading,
                    );
                    return Err(Error::DownloadTruncated);
                }
            };
            file.write_all(&chunk)
                .map_err(|error| Error::DownloadDisk {
                    message: error.to_string(),
                })?;
            written += chunk.len() as u64;
            if last_progress.elapsed() >= PROGRESS_INTERVAL || written >= total {
                self.service.update_download_progress(
                    download.id,
                    cursor.completed + written,
                    narration_total,
                    DownloadPhase::Downloading,
                )?;
                last_progress = Instant::now();
            }
            if written > total {
                return Err(Error::DownloadTruncated);
            }
        }
        // The last chunk may have arrived inside the throttle window.
        self.service.update_download_progress(
            download.id,
            cursor.completed + written,
            narration_total,
            DownloadPhase::Downloading,
        )?;
        file.flush().map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        drop(file);

        if written != total {
            return Err(Error::DownloadTruncated);
        }

        // Check the first bytes while they are still on our side of the fence.
        let mut head = [0u8; 8];
        let mut head_file = fs::File::open(part).map_err(|error| Error::DownloadDisk {
            message: error.to_string(),
        })?;
        let read = head_file.read(&mut head).unwrap_or(0);
        if let Err(error) = validate_magic(download.format, &head[..read]) {
            // Wrong magic means HTML, a parked page, or another book. Drop the
            // partial so a retry cannot append a clean file to garbage.
            let _ = fs::remove_file(part);
            return Err(error);
        }
        Ok(())
    }

    fn validate_magic(&self, format: BookFormat, bytes: &[u8]) -> Result<()> {
        validate_magic(format, bytes)
    }
}

/// Wait for `delay`, waking regularly so a cancel is noticed within one poll
/// instead of after the whole backoff. Returns `false` when cancelled.
async fn sleep_unless_cancelled(cancel: &AtomicBool, delay: Duration) -> bool {
    let mut waited = Duration::ZERO;
    while waited < delay {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        let step = (delay - waited).min(CANCEL_POLL);
        tokio::time::sleep(step).await;
        waited += step;
    }
    !cancel.load(Ordering::SeqCst)
}

/// True when an already-complete part file starts like the format we asked for.
/// The full check still runs in the landing phase; this only keeps a resumed
/// set from trusting a truncated HTML page that happened to fill the size.
fn resume_is_playable(format: BookFormat, part: &Path) -> bool {
    let mut head = [0u8; 8];
    let read = fs::File::open(part)
        .and_then(|mut file| file.read(&mut head))
        .unwrap_or(0);
    validate_magic(format, &head[..read]).is_ok()
}

fn validate_magic(format: BookFormat, bytes: &[u8]) -> Result<()> {
    let matches = match format {
        BookFormat::Epub => bytes.starts_with(b"PK\x03\x04"),
        BookFormat::Pdf => bytes.starts_with(b"%PDF-"),
        BookFormat::Audio => {
            bytes.get(4..8) == Some(b"ftyp".as_slice())
                || bytes.starts_with(b"ID3")
                || (bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0)
        }
    };
    if matches {
        Ok(())
    } else {
        Err(Error::DownloadWrongMagic {
            format: match format {
                BookFormat::Epub => "EPUB".to_owned(),
                BookFormat::Pdf => "PDF".to_owned(),
                BookFormat::Audio => "AUDIOBOOK".to_owned(),
            },
        })
    }
}

fn is_get_url(url: &str) -> bool {
    url.contains("get.php")
}

/// Memory of the World rows carry the file URL itself (`/files/…`), not a
/// Libgen `ads.php` landing page. Running one through [`DownloadManager::resolve`]
/// would fetch the whole book with the page client looking for a `get.php`
/// link that is never there, then fail the row. The key prefix is what marks
/// the difference; the URL must still parse before it is trusted.
fn direct_file_mirror(md5: &str, mirror: &str) -> bool {
    (crate::acquisition::MotwProvider::is_result_key(md5) || audio::is_audio_key(md5))
        && Url::parse(mirror).is_ok()
}

fn mirror_host(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown mirror".to_owned())
}

fn header(response: &wreq::Response, name: wreq::header::HeaderName) -> Result<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .ok_or_else(|| Error::DownloadMirrorFailed {
            message: "the mirror omitted a redirect location".to_owned(),
        })
}

fn join_url(base: &str, next: &str) -> Result<String> {
    if let Ok(absolute) = Url::parse(next) {
        return Ok(absolute.to_string());
    }
    Url::parse(base)
        .and_then(|base| base.join(next))
        .map(|url| url.to_string())
        .map_err(|_| Error::DownloadMirrorFailed {
            message: format!("bad redirect target {next}"),
        })
}

fn extract_get_url(html: &str, base: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let selector = Selector::parse("a[href]").ok()?;
    for element in document.select(&selector) {
        let href = element.value().attr("href")?;
        if href.contains("get.php") && href.contains("md5=") {
            return join_url(base, href).ok();
        }
    }
    None
}

/// Parse `bytes */500` into `500`; `*` means the total is unknown.
fn parse_content_total(value: &str) -> Option<u64> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (_, total) = rest.split_once('/')?;
    let total = total.trim();
    if total == "*" {
        return None;
    }
    total.parse().ok()
}

/// Parse `bytes 100-199/500` into `(start, length, total)`.
fn parse_content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    let total = if total.trim() == "*" {
        None
    } else {
        Some(total.trim().parse::<u64>().ok()?)
    };
    Some((start, end.saturating_sub(start) + 1, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DownloadState;

    fn download(title: &str, author: Option<&str>, year: Option<u16>) -> Download {
        Download {
            id: 1,
            md5: "x".into(),
            title: title.into(),
            authors: author.map(str::to_owned).into_iter().collect(),
            year,
            format: BookFormat::Epub,
            source: "libgen.li".into(),
            mirror_urls: vec!["https://libgen.li/ads.php?md5=x".into()],
            state: DownloadState::Queued,
            mirror: None,
            phase: None,
            bytes: 0,
            total_bytes: None,
            part_number: None,
            part_count: None,
            error: None,
            error_code: None,
            book_id: None,
            filename: None,
            created_at: 0,
            finished_at: None,
        }
    }

    #[test]
    fn default_pattern_is_author_dash_title_and_year() {
        assert_eq!(
            proposed_filename(
                &download("Rock Paper Scissors", Some("Alice Feeney"), Some(2021)),
                crate::service::DEFAULT_DOWNLOAD_NAMING
            ),
            "Alice Feeney - Rock Paper Scissors (2021).epub"
        );
    }

    #[test]
    fn a_custom_pattern_reorders_and_omits_fields() {
        assert_eq!(
            proposed_filename(
                &download("Dune", Some("Frank Herbert"), Some(1965)),
                "{title} - {author}"
            ),
            "Dune - Frank Herbert.epub"
        );
        assert_eq!(
            proposed_filename(
                &download("Dune", Some("Frank Herbert"), Some(1965)),
                "{year}/{author}/{title}"
            ),
            "1965 Frank Herbert Dune.epub",
            "path separators are sanitised, not preserved"
        );
    }

    #[test]
    fn missing_year_drops_the_empty_brackets_and_missing_author_is_named() {
        assert_eq!(
            proposed_filename(
                &download("Untitled Draft", Some("An Author"), None),
                crate::service::DEFAULT_DOWNLOAD_NAMING
            ),
            "An Author - Untitled Draft.epub"
        );
        assert_eq!(
            proposed_filename(
                &download("Loose Book", None, None),
                crate::service::DEFAULT_DOWNLOAD_NAMING
            ),
            "Unknown author - Loose Book.epub"
        );
    }

    #[test]
    fn filename_is_sanitised_and_year_is_optional() {
        assert_eq!(
            proposed_filename(
                &download("A/B: C?", Some("Ada Lovelace"), Some(1843)),
                crate::service::DEFAULT_DOWNLOAD_NAMING
            ),
            "Ada Lovelace - A B C (1843).epub"
        );
    }

    #[test]
    fn collisions_get_a_number_before_the_extension() {
        assert_eq!(
            unique_filename(vec!["A - B (2020).epub".into()], "A - B (2020).epub"),
            "A - B (2020) (2).epub"
        );
        assert_eq!(
            unique_filename(
                vec!["a - b (2020).epub".into(), "A - B (2020) (2).epub".into()],
                "A - B (2020).epub"
            ),
            "A - B (2020) (3).epub"
        );
    }

    #[test]
    fn content_range_is_parsed() {
        assert_eq!(
            parse_content_range("bytes 100-199/500"),
            Some((100, 100, Some(500)))
        );
        assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, 10, None)));
    }
}
