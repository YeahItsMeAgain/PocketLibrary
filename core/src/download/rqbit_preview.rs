//! The preview worker: a disposable `librqbit` session for one audition.
//!
//! It is deliberately separate from [`super::rqbit_engine`]'s long-lived
//! download session. A sample gets no persistence, its own output directory,
//! its own peer/rate bounds, and is stopped and deleted as soon as the clip is
//! in memory. The container arithmetic lives in [`super::torrent_preview`];
//! this module is the network and session half.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use librqbit::api::TorrentIdOrHash;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig,
    PeerConnectionOptions, Session, SessionOptions,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::diagnostics::{Level, log_event};
use crate::error::Result;

use super::rqbit_engine::{RqbitEngine, add_list_only};
use super::torrent::{
    TorrentPlan, TorrentPreviewClip, TorrentPreviewFailure, TorrentPreviewPhase,
    TorrentPreviewProgress, TorrentPreviewTransfer, assert_no_upload,
};
use super::torrent_preview::{
    ByteRange, PREVIEW_SECONDS, assemble_mp4, id3_len, is_fragmented, looks_like_mp3, media_window,
    parse_box_header, plan_mp4,
};

/// A sample should feel like a tap, not a background job. The deadline is
/// generous enough for a slow mobile swarm and short enough that a dead one
/// fails while the sheet is still open.
const PREVIEW_DEADLINE: Duration = Duration::from_secs(75);
/// A magnet's metadata is the one wait before any bytes can be chosen; a
/// preview should give up sooner than a full download would.
const PREVIEW_METADATA_TIMEOUT: Duration = Duration::from_secs(25);
/// Enough peers to find the first pieces, without competing with a running
/// download for the whole radio.
const PREVIEW_PEERS: usize = 30;
/// A preview is a short read; a rate cap keeps it from starving the queue.
const PREVIEW_BPS: u32 = 4_000_000;
/// Preview sessions live under their own directory and never share the download
/// session's persistence or output folder.
const PREVIEW_DIR: &str = "previews";
/// A peer handshake on a mobile radio needs a bound shorter than the engine's.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Validate the posture, then start a disposable session for one sample.
pub(super) fn start(
    engine: &RqbitEngine,
    plan: &TorrentPlan,
    seconds: u32,
    bitrate_kbps: Option<u32>,
) -> Result<Arc<dyn TorrentPreviewTransfer>> {
    assert_no_upload(plan)?;
    engine.prepare()?;
    let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
        crate::error::Error::TorrentEngineUnavailable {
            message: "the torrent engine needs a running async runtime".to_owned(),
        }
    })?;
    if runtime.runtime_flavor() == tokio::runtime::RuntimeFlavor::CurrentThread {
        return Err(crate::error::Error::TorrentEngineUnavailable {
            message: "the torrent engine needs a multi-thread async runtime".to_owned(),
        });
    }
    let preview = Arc::new(RqbitPreview::new(runtime.clone()));
    runtime.spawn(drive_preview(
        plan.clone(),
        engine.data_dir().to_path_buf(),
        Arc::clone(&preview),
        seconds,
        bitrate_kbps,
    ));
    Ok(preview)
}

/// A preview's session options: ADR 0010's posture, no persistence, and its
/// own peer and rate bounds so a sample cannot crowd out the download queue.
fn preview_session_options() -> SessionOptions {
    SessionOptions {
        listen: None,
        connect: Some(ConnectionOptions {
            enable_tcp: true,
            peer_opts: Some(PeerConnectionOptions {
                connect_timeout: Some(CONNECT_TIMEOUT),
                ..Default::default()
            }),
            ..Default::default()
        }),
        dht: Some(DhtSessionConfig {
            persistence: None,
            ..Default::default()
        }),
        persistence: None,
        fastresume: false,
        disable_upload: true,
        disable_local_service_discovery: true,
        ratelimits: LimitsConfig {
            download_bps: NonZeroU32::new(PREVIEW_BPS),
            ..Default::default()
        },
        peer_limit: Some(PREVIEW_PEERS),
        client_name_and_version: Some(format!("PocketLibrary/{}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    }
}

#[derive(Default)]
struct PreviewState {
    phase: TorrentPreviewPhase,
    clip: Option<TorrentPreviewClip>,
    failure: Option<TorrentPreviewFailure>,
    session: Option<Arc<Session>>,
}

/// The handle the preview manager polls. The engine owns the session; `cancel`
/// stops it, which unblocks any read waiting for a piece.
struct RqbitPreview {
    runtime: tokio::runtime::Handle,
    cancel: AtomicBool,
    state: Mutex<PreviewState>,
}

impl RqbitPreview {
    fn new(runtime: tokio::runtime::Handle) -> Self {
        Self {
            runtime,
            cancel: AtomicBool::new(false),
            state: Mutex::new(PreviewState::default()),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn set_session(&self, session: Arc<Session>) {
        if let Ok(mut state) = self.state.lock() {
            state.session = Some(session);
        }
    }

    fn take_session(&self) -> Option<Arc<Session>> {
        self.state
            .lock()
            .ok()
            .and_then(|mut state| state.session.take())
    }

    fn ready(&self, clip: TorrentPreviewClip) {
        if let Ok(mut state) = self.state.lock() {
            state.phase = TorrentPreviewPhase::Ready;
            state.clip = Some(clip);
            state.failure = None;
        }
    }

    fn fail(&self, failure: TorrentPreviewFailure) {
        if let Ok(mut state) = self.state.lock() {
            state.phase = TorrentPreviewPhase::Failed;
            state.failure = Some(failure);
            state.clip = None;
        }
    }
}

impl TorrentPreviewTransfer for RqbitPreview {
    fn progress(&self) -> TorrentPreviewProgress {
        let Ok(state) = self.state.lock() else {
            return TorrentPreviewProgress::default();
        };
        TorrentPreviewProgress {
            phase: state.phase,
            clip: state.clip.clone(),
            failure: state.failure.clone(),
        }
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        // Keep the session in state: the worker's cleanup takes it and waits
        // for `stop()` before removing the directory, so a cancel cannot race
        // the deletion with a still-running storage task.
        let session = self
            .state
            .lock()
            .ok()
            .and_then(|state| state.session.clone());
        if let Some(session) = session {
            self.runtime.spawn(async move {
                session.stop().await;
            });
        }
    }
}

/// Read a sample, then stop the session and remove its temp data no matter
/// which way the read ended.
async fn drive_preview(
    plan: TorrentPlan,
    data_dir: PathBuf,
    preview: Arc<RqbitPreview>,
    seconds: u32,
    bitrate_kbps: Option<u32>,
) {
    let preview_dir = data_dir.join(PREVIEW_DIR).join(&plan.info_hash);
    // A prior run that was killed before cleanup must not make this read resume
    // someone else's half-written files.
    let _ = fs::remove_dir_all(&preview_dir);
    let seconds = if seconds == 0 {
        PREVIEW_SECONDS
    } else {
        seconds.clamp(30, 60)
    };
    log_event(
        Level::Info,
        "torrent.preview",
        &format!(
            "{}: reading a {seconds}-second sample from the first audio file; upload disabled, no seeding",
            plan.info_hash
        ),
    );
    let outcome = read_preview(
        &plan,
        &preview_dir,
        Arc::clone(&preview),
        seconds,
        bitrate_kbps,
    )
    .await;
    if let Some(session) = preview.take_session() {
        let _ = tokio::time::timeout(Duration::from_secs(5), session.stop()).await;
    }
    let _ = fs::remove_dir_all(&preview_dir);
    match outcome {
        Ok(clip) => {
            log_event(
                Level::Info,
                "torrent.preview",
                &format!(
                    "{}: {} byte sample in {} ms; {} bytes from the swarm, {} clip bytes",
                    plan.info_hash,
                    clip.seconds,
                    clip.elapsed_ms,
                    clip.fetched_bytes,
                    clip.bytes.len()
                ),
            );
            preview.ready(clip);
        }
        Err(failure) => {
            let detail = preview_failure_text(&failure);
            log_event(
                Level::Warn,
                "torrent.preview",
                &format!("{}: {detail}", plan.info_hash),
            );
            preview.fail(failure);
        }
    }
}

fn preview_failure_text(failure: &TorrentPreviewFailure) -> String {
    match failure {
        TorrentPreviewFailure::NoAudio => "the torrent has no audio file to sample".to_owned(),
        TorrentPreviewFailure::Unsupported(detail) => detail.clone(),
        TorrentPreviewFailure::Metadata(detail) => {
            format!("the file list could not be read: {detail}")
        }
        TorrentPreviewFailure::Swarm(detail) => detail.clone(),
        TorrentPreviewFailure::Cancelled => "the sample was stopped".to_owned(),
    }
}

async fn read_preview(
    plan: &TorrentPlan,
    preview_dir: &Path,
    preview: Arc<RqbitPreview>,
    seconds: u32,
    bitrate_kbps: Option<u32>,
) -> std::result::Result<TorrentPreviewClip, TorrentPreviewFailure> {
    let started = Instant::now();
    fs::create_dir_all(preview_dir.join("output")).map_err(|error| {
        TorrentPreviewFailure::Unsupported(format!(
            "the preview directory could not be created: {error}"
        ))
    })?;
    let session = Session::new_with_opts(preview_dir.join("output"), preview_session_options())
        .await
        .map_err(|error| {
            TorrentPreviewFailure::Swarm(format!("The preview session could not start: {error:#}"))
        })?;
    preview.set_session(Arc::clone(&session));
    if preview.cancelled() {
        return Err(TorrentPreviewFailure::Cancelled);
    }

    let listed = add_list_only(&session, plan, PREVIEW_METADATA_TIMEOUT)
        .await
        .map_err(TorrentPreviewFailure::Metadata)?;
    let relative: Vec<PathBuf> = listed
        .info
        .iter_file_details()
        .map(|file| file.filename.to_pathbuf())
        .collect();
    let file_id = first_audio_index(&relative).ok_or(TorrentPreviewFailure::NoAudio)?;
    let file_name = relative[file_id].to_string_lossy().replace('\\', "/");
    if preview.cancelled() {
        return Err(TorrentPreviewFailure::Cancelled);
    }

    let added = session
        .add_torrent(
            AddTorrent::TorrentFileBytes(listed.torrent_bytes),
            Some(AddTorrentOptions {
                // No file is "wanted" in the ordinary queue: the stream's
                // piece priority is the only thing that fetches bytes. That
                // keeps the sample from pulling the rest of the book in the
                // background while it reads.
                only_files: Some(Vec::new()),
                overwrite: true,
                output_folder: Some(plan.save_dir.to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await
        .map_err(|error| {
            TorrentPreviewFailure::Swarm(format!("The sample could not be added: {error:#}"))
        })?;
    let (id, torrent) = match added {
        AddTorrentResponse::Added(id, handle) | AddTorrentResponse::AlreadyManaged(id, handle) => {
            (id, handle)
        }
        AddTorrentResponse::ListOnly(_) => {
            return Err(TorrentPreviewFailure::Metadata(
                "a sample add returned only a file list".to_owned(),
            ));
        }
    };

    let mut stream = tokio::time::timeout(
        PREVIEW_DEADLINE.saturating_sub(started.elapsed()),
        torrent.clone().stream(file_id),
    )
    .await
    .map_err(|_| TorrentPreviewFailure::Swarm("The file list never became readable".to_owned()))?
    .map_err(|error| {
        TorrentPreviewFailure::Swarm(format!("The sample could not be opened: {error:#}"))
    })?;
    let file_len = stream.len();
    if file_len == 0 {
        return Err(TorrentPreviewFailure::Unsupported(
            "the audio file is empty".to_owned(),
        ));
    }
    let window = media_window(bitrate_kbps, seconds);

    let mut first = [0u8; 16];
    let head_len = usize::try_from(file_len.min(16)).unwrap_or(16);
    read_exact_or_cancel(&mut stream, 0, &mut first[..head_len], &preview, started).await?;

    let mut clip = if looks_like_mp3(&first[..head_len]) {
        let start = id3_len(&first[..head_len]);
        let len = window.min(file_len.saturating_sub(start));
        if len == 0 {
            return Err(TorrentPreviewFailure::Unsupported(
                "the audio file has no frames after its tag".to_owned(),
            ));
        }
        let bytes = read_range(&mut stream, ByteRange { start, len }, &preview, started).await?;
        PreviewClip::new(bytes, "audio/mpeg")
    } else {
        read_mp4_preview(&mut stream, file_len, window, &preview, started).await?
    };

    if clip.bytes.len() as u64 > super::torrent_preview::MAX_CLIP_BYTES {
        return Err(TorrentPreviewFailure::Unsupported(
            "the container's index is larger than a sample can carry".to_owned(),
        ));
    }
    if preview.cancelled() {
        return Err(TorrentPreviewFailure::Cancelled);
    }

    let stats = torrent.stats();
    // `progress_bytes` counts selected files, and this session selects none.
    // The live snapshot's `fetched_bytes` is what the swarm actually sent,
    // including whole pieces at the edges and the stream's prefetch window.
    let fetched_bytes = stats
        .live
        .as_ref()
        .map(|live| live.snapshot.fetched_bytes)
        .unwrap_or(stats.progress_bytes);
    let _ = session.delete(TorrentIdOrHash::Id(id), true).await;
    Ok(TorrentPreviewClip {
        bytes: std::mem::take(&mut clip.bytes),
        mime_type: clip.mime_type.to_owned(),
        seconds,
        file: file_name,
        fetched_bytes,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

struct PreviewClip {
    bytes: Vec<u8>,
    mime_type: &'static str,
}

impl PreviewClip {
    fn new(bytes: Vec<u8>, mime_type: &'static str) -> Self {
        Self { bytes, mime_type }
    }
}

async fn read_mp4_preview<R>(
    stream: &mut R,
    file_len: u64,
    window: u64,
    preview: &Arc<RqbitPreview>,
    started: Instant,
) -> std::result::Result<PreviewClip, TorrentPreviewFailure>
where
    R: AsyncReadExt + AsyncSeekExt + Unpin,
{
    let boxes = scan_top_level(stream, file_len, preview, started).await?;
    let ftyp = boxes
        .iter()
        .find(|b| &b.kind == b"ftyp")
        .copied()
        .ok_or_else(|| TorrentPreviewFailure::Unsupported("the file has no ftyp box".to_owned()))?;
    let moov = boxes
        .iter()
        .find(|b| &b.kind == b"moov")
        .copied()
        .ok_or_else(|| {
            TorrentPreviewFailure::Unsupported("the file has no moov index".to_owned())
        })?;
    let mdat = boxes
        .iter()
        .find(|b| &b.kind == b"mdat")
        .copied()
        .ok_or_else(|| {
            TorrentPreviewFailure::Unsupported("the file has no media data".to_owned())
        })?;

    if moov.len > super::torrent_preview::MAX_CLIP_BYTES {
        return Err(TorrentPreviewFailure::Unsupported(format!(
            "the container index is {} MB, over the preview ceiling",
            moov.len / (1024 * 1024)
        )));
    }
    let moov_bytes = read_range(
        stream,
        ByteRange {
            start: moov.start,
            len: moov.len,
        },
        preview,
        started,
    )
    .await?;

    if is_fragmented(&moov_bytes) {
        // A fragmented file keeps its sample offsets in `moof` boxes relative
        // to each fragment; relocating `moov` would be wrong. The opening
        // bytes are the only honest fallback, and they are capped.
        let end = mdat.data_start().saturating_add(window).min(file_len);
        if end > super::torrent_preview::MAX_CLIP_BYTES {
            return Err(TorrentPreviewFailure::Unsupported(
                "the fragmented container's opening bytes are over the preview ceiling".to_owned(),
            ));
        }
        let bytes = read_range(stream, ByteRange { start: 0, len: end }, preview, started).await?;
        return Ok(PreviewClip::new(bytes, "audio/mp4"));
    }

    let plan =
        plan_mp4(ftyp, moov, mdat, file_len, window).map_err(TorrentPreviewFailure::Unsupported)?;
    let ftyp_bytes = read_range(stream, plan.ftyp, preview, started).await?;
    let mdat_header = read_range(stream, plan.mdat_header, preview, started).await?;
    let media = read_range(stream, plan.media, preview, started).await?;
    let bytes = assemble_mp4(&plan, &ftyp_bytes, &moov_bytes, &mdat_header, &media)
        .map_err(TorrentPreviewFailure::Unsupported)?;
    Ok(PreviewClip::new(bytes, "audio/mp4"))
}

async fn scan_top_level<R>(
    stream: &mut R,
    file_len: u64,
    preview: &Arc<RqbitPreview>,
    started: Instant,
) -> std::result::Result<Vec<super::torrent_preview::BoxHeader>, TorrentPreviewFailure>
where
    R: AsyncReadExt + AsyncSeekExt + Unpin,
{
    let mut boxes = Vec::new();
    let mut offset = 0u64;
    for _ in 0..16 {
        if offset >= file_len {
            break;
        }
        let want = usize::try_from((file_len - offset).min(16)).unwrap_or(16);
        let mut header = [0u8; 16];
        read_exact_or_cancel(stream, offset, &mut header[..want], preview, started).await?;
        let parsed = parse_box_header(&header[..want], offset, file_len).ok_or_else(|| {
            TorrentPreviewFailure::Unsupported("the container's box chain is malformed".to_owned())
        })?;
        let next = parsed.end();
        boxes.push(parsed);
        if next <= offset {
            break;
        }
        offset = next;
        if boxes.iter().any(|b| &b.kind == b"moov") && boxes.iter().any(|b| &b.kind == b"mdat") {
            break;
        }
    }
    Ok(boxes)
}

/// Read `len` bytes at `start` with a poll that notices a cancelled preview.
async fn read_range<R>(
    stream: &mut R,
    range: ByteRange,
    preview: &Arc<RqbitPreview>,
    started: Instant,
) -> std::result::Result<Vec<u8>, TorrentPreviewFailure>
where
    R: AsyncReadExt + AsyncSeekExt + Unpin,
{
    let len = usize::try_from(range.len)
        .map_err(|_| TorrentPreviewFailure::Unsupported("a read range is too large".to_owned()))?;
    let mut bytes = vec![0u8; len];
    read_exact_or_cancel(stream, range.start, &mut bytes, preview, started).await?;
    Ok(bytes)
}

async fn read_exact_or_cancel<R>(
    stream: &mut R,
    start: u64,
    buffer: &mut [u8],
    preview: &Arc<RqbitPreview>,
    started: Instant,
) -> std::result::Result<(), TorrentPreviewFailure>
where
    R: AsyncReadExt + AsyncSeekExt + Unpin,
{
    stream
        .seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|error| {
            TorrentPreviewFailure::Swarm(format!("The sample could not be positioned: {error}"))
        })?;
    let mut filled = 0usize;
    while filled < buffer.len() {
        if preview.cancelled() {
            return Err(TorrentPreviewFailure::Cancelled);
        }
        if started.elapsed() > PREVIEW_DEADLINE {
            return Err(TorrentPreviewFailure::Swarm(format!(
                "The swarm did not deliver the needed pieces within {} seconds",
                PREVIEW_DEADLINE.as_secs()
            )));
        }
        // A piece that is not yet available parks the read. Waking every
        // 100 ms is what lets a sheet close stop the session promptly.
        match tokio::time::timeout(
            Duration::from_millis(100),
            stream.read(&mut buffer[filled..]),
        )
        .await
        {
            Err(_) => continue,
            Ok(Ok(0)) => {
                return Err(TorrentPreviewFailure::Swarm(
                    "the swarm stopped before the sample was complete".to_owned(),
                ));
            }
            Ok(Ok(n)) => filled += n,
            Ok(Err(error)) => {
                return Err(TorrentPreviewFailure::Swarm(format!(
                    "The sample read failed: {error}"
                )));
            }
        }
    }
    Ok(())
}

/// The first audio file in the torrent's own name order.
fn first_audio_index(files: &[PathBuf]) -> Option<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, path)| crate::acquisition::torrent::is_audio_path(&path.to_string_lossy()))
        .min_by(|(_, left), (_, right)| left.cmp(right))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_session_keeps_the_no_upload_posture() {
        let options = preview_session_options();
        assert!(options.listen.is_none(), "no listener, so no inbound holes");
        assert!(options.disable_upload, "the runtime refuses piece requests");
        assert!(options.disable_local_service_discovery);
        assert!(
            options.persistence.is_none(),
            "a sample leaves no session behind"
        );
        assert!(!options.fastresume);
        assert_eq!(options.peer_limit, Some(PREVIEW_PEERS));
        assert_eq!(
            options.ratelimits.download_bps.map(NonZeroU32::get),
            Some(PREVIEW_BPS)
        );
        let dht = options.dht.expect("dht enabled for peers");
        assert!(dht.persistence.is_none(), "the sample writes no DHT state");
    }
}
