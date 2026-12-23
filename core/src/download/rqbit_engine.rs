//! The real BitTorrent engine: one `librqbit` session behind the seam.
//!
//! ADR 0010's no-upload posture is a conjunction, not a switch: the
//! `disable-upload` cargo feature, `SessionOptions::disable_upload`, and
//! `listen: None` so there is no inbound TCP/uTP socket and no UPnP forward.
//! The seam adds two more guards: [`TorrentOptions`](super::torrent::TorrentOptions)
//! has no uploading constructor, and [`start`](TorrentEngine::start) re-checks
//! [`assert_no_upload`] before it touches the session.
//!
//! The engine deliberately compiles no TLS feature. The `.torrent` arrives as
//! bytes from the app's own HTTPS client, so the engine only needs DHT and the
//! torrent's `udp://`/`http://` trackers; HTTPS trackers fail with an error
//! instead of the Android platform-verifier panic (upstream `ikatson/rqbit#722`).
//! Everything the session persists lives under the download data directory,
//! because `ProjectDirs` returns `None` on Android.
//!
//! `TorrentEngine::start` is synchronous while `Session::new_with_opts` is not.
//! The queue calls `start` from its async worker, so the engine captures that
//! runtime's handle and spawns the session and transfer work instead of blocking
//! the worker. A session that cannot be created is reported through the
//! transfer's [`TorrentProgress::failure`], which the queue turns into
//! `torrent_engine_unavailable`; the synchronous refusals are an unusable data
//! directory and a runtime the engine cannot hash on.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use librqbit::api::TorrentIdOrHash;
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig,
    ListOnlyResponse, ManagedTorrent, PeerConnectionOptions, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStats, TorrentStatsState,
};
use tokio::sync::OnceCell;

use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};

use super::torrent::{
    TorrentEngine, TorrentFailure, TorrentPhase, TorrentPlan, TorrentPreviewTransfer,
    TorrentProgress, TorrentSource, TorrentTransfer, assert_no_upload,
};

/// Mobile radios need longer than a wired peer for a TCP handshake, and a
/// shorter bound than the engine's default keeps a dead swarm from parking the
/// queue for minutes.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a magnet may spend asking the swarm for the torrent's file list.
/// Metadata usually arrives in seconds; without a bound a magnet whose peers
/// never answer would sit in `Initializing` until the app is killed.
const METADATA_TIMEOUT: Duration = Duration::from_secs(300);
/// Enough peers to keep a slow audiobook swarm moving without opening hundreds
/// of sockets on a phone.
const PEER_LIMIT: usize = 50;
/// Bytes per second. A torrent is one of up to two concurrent downloads and the
/// shelf stays usable while it runs; an uncapped swarm soaks the whole radio.
const DOWNLOAD_BPS: u32 = 1_500_000;
/// How often the transfer task samples the engine. The queue polls every
/// 250 ms, so sampling faster only burns wakeups.
const POLL: Duration = Duration::from_millis(250);
/// Everything the session persists, and the fallback output folder, sit here.
const ENGINE_DIR: &str = "torrent";
/// One `librqbit` session, created on the first torrent download and reused.
pub struct RqbitEngine {
    data_dir: PathBuf,
    session: Arc<OnceCell<Arc<Session>>>,
}

impl RqbitEngine {
    /// The engine's data directory, for the preview worker's own session.
    pub(super) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// `data_dir` is the download working directory (`<app data>/downloads`),
    /// not the library folder: pieces never touch the picked tree.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            session: Arc::new(OnceCell::new()),
        }
    }

    pub(super) fn prepare(&self) -> Result<()> {
        let engine_dir = self.data_dir.join(ENGINE_DIR);
        for dir in [&engine_dir, &engine_dir.join("session")] {
            fs::create_dir_all(dir).map_err(|error| Error::TorrentEngineUnavailable {
                message: format!(
                    "the torrent data directory {} is unusable: {error}",
                    dir.display()
                ),
            })?;
        }
        Ok(())
    }
}

impl TorrentEngine for RqbitEngine {
    fn start(&self, plan: &TorrentPlan) -> Result<Arc<dyn TorrentTransfer>> {
        assert_no_upload(plan)?;
        self.prepare()?;
        let runtime =
            tokio::runtime::Handle::try_current().map_err(|_| Error::TorrentEngineUnavailable {
                message: "the torrent engine needs a running async runtime".to_owned(),
            })?;
        // The engine hashes pieces with `block_in_place`, which panics on a
        // current-thread runtime. Failing here is better than a task that dies
        // before it can report anything.
        if runtime.runtime_flavor() == tokio::runtime::RuntimeFlavor::CurrentThread {
            return Err(Error::TorrentEngineUnavailable {
                message: "the torrent engine needs a multi-thread async runtime".to_owned(),
            });
        }
        let transfer = Arc::new(RqbitTransfer::new(
            plan.save_dir.clone(),
            plan.total_bytes,
            runtime.clone(),
        ));
        runtime.spawn(drive(
            plan.clone(),
            self.data_dir.clone(),
            Arc::clone(&self.session),
            Arc::clone(&transfer),
        ));
        Ok(transfer)
    }

    /// Read a bounded sample from a **new, disposable session**.
    ///
    /// It never touches [`RqbitEngine::session`]: a preview cannot pause,
    /// reprioritise or persist over a running download. Upload stays off, the
    /// listener stays absent and the temp directory is removed when the sample
    /// is in memory, is cancelled, or fails.
    fn preview(
        &self,
        plan: &TorrentPlan,
        seconds: u32,
        bitrate_kbps: Option<u32>,
    ) -> Result<Arc<dyn TorrentPreviewTransfer>> {
        super::rqbit_preview::start(self, plan, seconds, bitrate_kbps)
    }
}

/// The session options ADR 0010 pins. Pure, so the posture is asserted offline
/// without opening a socket.
fn session_options(data_dir: &Path) -> SessionOptions {
    let engine_dir = data_dir.join(ENGINE_DIR);
    SessionOptions {
        // No listener at all: no inbound TCP/uTP accept, no UPnP forward.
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
            // Persisting the DHT table avoids a cold bootstrap on every launch.
            persistence: Some(DhtPersistenceConfig {
                config_filename: Some(engine_dir.join("dht.json")),
                ..Default::default()
            }),
            ..Default::default()
        }),
        // Fastresume is what makes an interrupted multi-gigabyte pull cheap to
        // retry; it requires the filesystem storage and a real persistence path.
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(engine_dir.join("session")),
        }),
        fastresume: true,
        disable_upload: true,
        // LSD needs an Android MulticastLock anyway and is another announce.
        disable_local_service_discovery: true,
        ratelimits: LimitsConfig {
            download_bps: NonZeroU32::new(DOWNLOAD_BPS),
            ..Default::default()
        },
        peer_limit: Some(PEER_LIMIT),
        client_name_and_version: Some(format!("PocketLibrary/{}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    }
}

/// Add the selected files to the shared session, first clearing a restored
/// entry that the previous process left paused or errored.
///
/// The session persists every torrent it saw. A pause (notification stop,
/// retry, or an app kill while paused) is restored with `paused: true`, and a
/// disk or integrity failure stays in `Error`; `add_torrent` then returns the
/// existing handle without touching it. Failing on that handle would make
/// every retry fail identically, so resume a paused entry and reset an
/// errored one while keeping its staged pieces.
async fn acquire_torrent(
    session: &Arc<Session>,
    plan: &TorrentPlan,
    listed: &ListOnlyResponse,
    indices: &[usize],
) -> std::result::Result<(usize, Arc<ManagedTorrent>), TorrentFailure> {
    let info_hash = listed.info_hash;
    if let Some(existing) = session.get(TorrentIdOrHash::Hash(info_hash)) {
        if existing.output_folder() != plan.save_dir.as_path() {
            let _ = session
                .delete(TorrentIdOrHash::Id(existing.id()), false)
                .await;
        } else {
            let stats = existing.stats();
            match stats.state {
                TorrentStatsState::Paused | TorrentStatsState::Initializing { paused: true } => {
                    log_event(
                        Level::Info,
                        "torrent.resume",
                        &format!(
                            "{}: resuming the shared session entry after it was paused",
                            plan.info_hash
                        ),
                    );
                    if let Err(error) = session.unpause(&existing).await {
                        log_event(
                            Level::Warn,
                            "torrent.resume",
                            &format!(
                                "{}: the paused session entry could not resume ({error:#}); starting it fresh",
                                plan.info_hash
                            ),
                        );
                        if let Err(error) = session
                            .delete(TorrentIdOrHash::Id(existing.id()), false)
                            .await
                        {
                            log_event(
                                Level::Warn,
                                "torrent.reset",
                                &format!(
                                    "{}: the paused session entry could not be dropped: {error:#}",
                                    plan.info_hash
                                ),
                            );
                        }
                    }
                }
                TorrentStatsState::Error => {
                    log_event(
                        Level::Warn,
                        "torrent.reset",
                        &format!(
                            "{}: the shared session entry stopped in error ({}); starting it fresh",
                            plan.info_hash,
                            stats
                                .error
                                .as_deref()
                                .unwrap_or("the engine gave no detail")
                        ),
                    );
                    if let Err(error) = session
                        .delete(TorrentIdOrHash::Id(existing.id()), false)
                        .await
                    {
                        log_event(
                            Level::Warn,
                            "torrent.reset",
                            &format!(
                                "{}: the errored session entry could not be dropped: {error:#}",
                                plan.info_hash
                            ),
                        );
                    }
                }
                TorrentStatsState::Live | TorrentStatsState::Initializing { paused: false } => {}
            }
        }
    }

    // `overwrite: true` is mandatory for a resumed directory: without it the
    // filesystem storage fails on the first existing file.
    let added = session
        .add_torrent(
            AddTorrent::TorrentFileBytes(listed.torrent_bytes.clone()),
            Some(AddTorrentOptions {
                only_files: Some(indices.to_vec()),
                overwrite: true,
                output_folder: Some(plan.save_dir.to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await;
    match added {
        Ok(AddTorrentResponse::Added(id, handle))
        | Ok(AddTorrentResponse::AlreadyManaged(id, handle)) => Ok((id, handle)),
        Ok(AddTorrentResponse::ListOnly(_)) => Err(TorrentFailure::Metadata),
        Err(error) => {
            log_event(
                Level::Error,
                "torrent.add",
                &format!(
                    "{}: the torrent could not be added: {error:#}",
                    plan.info_hash
                ),
            );
            Err(TorrentFailure::Transfer)
        }
    }
}

/// The transfer task: create or reuse the session, read the torrent's own file
/// list, add only the audio files, then report progress until done, cancelled or
/// failed.
async fn drive(
    plan: TorrentPlan,
    data_dir: PathBuf,
    cell: Arc<OnceCell<Arc<Session>>>,
    transfer: Arc<RqbitTransfer>,
) {
    if transfer.cancelled() {
        return;
    }

    let session = match cell
        .get_or_try_init(|| async move {
            let options = session_options(&data_dir);
            let output = data_dir.join(ENGINE_DIR).join("output");
            Session::new_with_opts(output, options).await
        })
        .await
    {
        Ok(session) => Arc::clone(session),
        Err(error) => {
            log_event(
                Level::Error,
                "torrent.session",
                &format!("{}: the session could not start: {error:#}", plan.info_hash),
            );
            transfer.fail(TorrentFailure::Engine);
            return;
        }
    };

    let listed = match add_list_only(&session, &plan, METADATA_TIMEOUT).await {
        Ok(listed) => listed,
        Err(error) => {
            log_event(
                Level::Error,
                "torrent.list",
                &format!(
                    "{}: the file list could not be read: {error:#}",
                    plan.info_hash
                ),
            );
            transfer.fail(TorrentFailure::Metadata);
            return;
        }
    };

    // The indices come from the engine's own view of the torrent, in the order
    // `only_files` expects. The plan's file list is only used to name them.
    let relative: Vec<PathBuf> = listed
        .info
        .iter_file_details()
        .map(|file| file.filename.to_pathbuf())
        .collect();
    let indices = audio_indices(&relative);
    if plan.source.magnet_link().is_some() {
        // A magnet had no file list when the plan was built, so this is the
        // first moment the selection can be checked. The index rule is the
        // same one a `.torrent` uses.
        log_event(
            Level::Info,
            "torrent.resolved",
            &format!(
                "{}: the swarm delivered the file list; {} files, {} of them audio",
                plan.info_hash,
                relative.len(),
                indices.len()
            ),
        );
    }
    if indices.is_empty() {
        transfer.fail(TorrentFailure::NoAudio);
        return;
    }
    transfer.set_selected(
        indices
            .iter()
            .map(|index| relative[*index].clone())
            .collect(),
    );
    log_event(
        Level::Info,
        "torrent.selected",
        &format!(
            "{}: {} of {} files selected for download",
            plan.info_hash,
            indices.len(),
            relative.len()
        ),
    );
    if transfer.cancelled() {
        return;
    }

    // A restart restores persisted torrents before the queue re-adds its rows.
    // If that entry points at another row's staging directory, this add would
    // silently write there; drop the entry (keeping its files) so this plan owns
    // its own folder.
    let (id, torrent) = match acquire_torrent(&session, &plan, &listed, &indices).await {
        Ok(torrent) => torrent,
        Err(failure) => {
            transfer.fail(failure);
            return;
        }
    };
    transfer.set_started(Arc::clone(&session), torrent.clone());

    if transfer.cancelled() {
        let _ = session.pause(&torrent).await;
        return;
    }

    loop {
        if transfer.cancelled() {
            let _ = session.pause(&torrent).await;
            return;
        }
        let stats = torrent.stats();
        if matches!(stats.state, TorrentStatsState::Error) {
            log_event(
                Level::Error,
                "torrent.failed",
                &format!(
                    "{}: {}",
                    plan.info_hash,
                    stats
                        .error
                        .as_deref()
                        .unwrap_or("the engine reported an error")
                ),
            );
            transfer.fail(TorrentFailure::Transfer);
            return;
        }
        if matches!(stats.state, TorrentStatsState::Paused) {
            // Cancel sets its flag before pausing, so this transfer's own
            // cancel returned above. A pause arriving here came from the
            // shared session (a raced cancel, or a restored entry): resume it
            // rather than failing a handle that can still make progress.
            log_event(
                Level::Warn,
                "torrent.paused",
                &format!(
                    "{}: the shared session entry paused during the download; resuming it",
                    plan.info_hash
                ),
            );
            if let Err(error) = session.unpause(&torrent).await {
                log_event(
                    Level::Error,
                    "torrent.paused",
                    &format!(
                        "{}: the paused torrent could not resume: {error:#}",
                        plan.info_hash
                    ),
                );
                transfer.fail(TorrentFailure::Transfer);
                return;
            }
            tokio::time::sleep(POLL).await;
            continue;
        }
        transfer.update(&stats);
        if stats.finished {
            transfer.finish();
            // Forget the torrent but keep its pieces: the queue is about to
            // land them and remove staging, and a relaunch must not resume a
            // download whose files are gone.
            if let Err(error) = session.delete(TorrentIdOrHash::Id(id), false).await {
                log_event(
                    Level::Warn,
                    "torrent.delete",
                    &format!(
                        "{}: the finished torrent stayed in the session: {error:#}",
                        plan.info_hash
                    ),
                );
            }
            return;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Ask the engine for a torrent's file list without transferring pieces.
///
/// A `.torrent` is read straight from its bytes. A magnet has no list yet, so
/// this is the one place the engine meets the swarm without a torrent file, and
/// the wait is bounded: metadata resolution parks until a peer answers or the
/// peer stream closes, and neither is guaranteed. The error is a plain string
/// so this stays the only module that knows about `librqbit`'s error type.
pub(super) async fn add_list_only(
    session: &Arc<Session>,
    plan: &TorrentPlan,
    metadata_timeout: Duration,
) -> std::result::Result<ListOnlyResponse, String> {
    let options = || {
        Some(AddTorrentOptions {
            list_only: true,
            ..Default::default()
        })
    };
    match &plan.source {
        TorrentSource::Bytes(bytes) => match session
            .add_torrent(AddTorrent::from_bytes(bytes.clone()), options())
            .await
            .map_err(|error| format!("{error:#}"))?
        {
            AddTorrentResponse::ListOnly(listed) => Ok(listed),
            _ => Err("a list-only add returned a torrent handle".to_owned()),
        },
        TorrentSource::Magnet(link) => {
            // `from_url` is only ever a magnet: `TorrentSource` has no other
            // variant that holds a link, and the plan builder refuses anything
            // that does not start with `magnet:?`.
            let adding = session.add_torrent(AddTorrent::from_url(link.as_str()), options());
            match tokio::time::timeout(metadata_timeout, adding).await {
                Ok(Ok(AddTorrentResponse::ListOnly(listed))) => Ok(listed),
                Ok(Ok(_)) => Err("a list-only add returned a torrent handle".to_owned()),
                Ok(Err(error)) => Err(format!("{error:#}")),
                Err(_) => Err(format!(
                    "no peer delivered the torrent metadata within {} seconds",
                    metadata_timeout.as_secs()
                )),
            }
        }
    }
}

/// Audio indices in the torrent's own file order, by the one extension rule in
/// [`crate::acquisition::torrent::is_audio_path`]. The indices are what
/// `only_files` expects, whether the list came from a `.torrent` or from a
/// magnet the swarm resolved.
fn audio_indices(files: &[PathBuf]) -> Vec<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, path)| crate::acquisition::torrent::is_audio_path(&path.to_string_lossy()))
        .map(|(index, _)| index)
        .collect()
}

/// Staged audio that actually exists. The engine creates every file in the
/// torrent, so the filter is what keeps the landing step from reading empty
/// placeholders for unselected files.
fn staged_files(save_dir: &Path, relative: &[PathBuf]) -> Vec<PathBuf> {
    let mut staged: Vec<PathBuf> = relative
        .iter()
        .map(|path| save_dir.join(path))
        .filter(|path| path.is_file())
        .collect();
    // The queue lands the files in this order, so it is the set's listening
    // order: a torrent usually lists chapters in order, but not always, and
    // `01 - Chapter One` must not follow `02`.
    staged.sort();
    staged
}

struct Started {
    session: Arc<Session>,
    torrent: Arc<ManagedTorrent>,
}

#[derive(Default)]
struct TransferState {
    phase: TorrentPhase,
    bytes: u64,
    total_bytes: u64,
    failure: Option<TorrentFailure>,
    selected: Vec<PathBuf>,
    started: Option<Started>,
}

/// The handle the queue polls. State is a small lock: the transfer task writes,
/// the queue thread reads, and neither holds it across an await.
struct RqbitTransfer {
    save_dir: PathBuf,
    planned_bytes: u64,
    runtime: tokio::runtime::Handle,
    cancel: AtomicBool,
    state: Mutex<TransferState>,
}

impl RqbitTransfer {
    fn new(save_dir: PathBuf, planned_bytes: u64, runtime: tokio::runtime::Handle) -> Self {
        Self {
            save_dir,
            planned_bytes,
            runtime,
            cancel: AtomicBool::new(false),
            state: Mutex::new(TransferState::default()),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn set_selected(&self, selected: Vec<PathBuf>) {
        if let Ok(mut state) = self.state.lock() {
            state.selected = selected;
        }
    }

    fn set_started(&self, session: Arc<Session>, torrent: Arc<ManagedTorrent>) {
        if let Ok(mut state) = self.state.lock() {
            state.started = Some(Started { session, torrent });
        }
    }

    fn update(&self, stats: &TorrentStats) {
        let phase = match stats.state {
            TorrentStatsState::Initializing { .. } => TorrentPhase::Initializing,
            TorrentStatsState::Live | TorrentStatsState::Paused => TorrentPhase::Downloading,
            TorrentStatsState::Error => TorrentPhase::Failed,
        };
        if let Ok(mut state) = self.state.lock() {
            state.phase = phase;
            state.bytes = stats.progress_bytes;
            // Before metadata is resolved the engine may not know the size yet;
            // the `.torrent` already told us.
            state.total_bytes = if stats.total_bytes > 0 {
                stats.total_bytes
            } else {
                self.planned_bytes
            };
        }
    }

    fn finish(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.phase = TorrentPhase::Finished;
            state.failure = None;
        }
    }

    fn fail(&self, failure: TorrentFailure) {
        if let Ok(mut state) = self.state.lock() {
            state.phase = TorrentPhase::Failed;
            state.failure = Some(failure);
        }
    }
}

impl TorrentTransfer for RqbitTransfer {
    fn progress(&self) -> TorrentProgress {
        let Ok(state) = self.state.lock() else {
            return TorrentProgress::default();
        };
        TorrentProgress {
            bytes: state.bytes,
            total_bytes: state.total_bytes.max(self.planned_bytes),
            finished: state.phase == TorrentPhase::Finished,
            phase: state.phase,
            failure: state.failure,
        }
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        // Pause, never delete: the pieces are the resume point for a retry.
        let started = self.state.lock().ok().and_then(|state| {
            state
                .started
                .as_ref()
                .map(|started| (Arc::clone(&started.session), started.torrent.clone()))
        });
        if let Some((session, torrent)) = started {
            self.runtime.spawn(async move {
                if let Err(error) = session.pause(&torrent).await {
                    log_event(
                        Level::Warn,
                        "torrent.cancel",
                        &format!("the torrent could not be paused: {error:#}"),
                    );
                }
            });
        }
    }

    fn finished_files(&self) -> Vec<PathBuf> {
        let selected = self
            .state
            .lock()
            .map(|state| state.selected.clone())
            .unwrap_or_default();
        staged_files(&self.save_dir, &selected)
    }
}

#[cfg(test)]
mod tests {
    use super::super::torrent::TorrentOptions;
    use super::*;
    use crate::acquisition::torrent::parse_torrent;

    fn plan(save_dir: PathBuf) -> TorrentPlan {
        TorrentPlan {
            info_hash: "a".repeat(40),
            name: "A Book".into(),
            save_dir,
            trackers: Vec::new(),
            files: Vec::new(),
            total_bytes: 10,
            source: TorrentSource::Bytes(Vec::new()),
            options: TorrentOptions::new(),
        }
    }

    #[test]
    fn the_session_options_keep_the_no_upload_posture() {
        let options = session_options(Path::new("/data/downloads"));
        assert!(options.listen.is_none(), "no listener, so no inbound holes");
        assert!(options.disable_upload, "the runtime refuses piece requests");
        assert!(options.disable_local_service_discovery);
        assert!(options.fastresume);
        assert_eq!(options.peer_limit, Some(PEER_LIMIT));
        assert_eq!(
            options.client_name_and_version.as_deref(),
            Some(format!("PocketLibrary/{}", env!("CARGO_PKG_VERSION")).as_str())
        );
        let peer = options
            .connect
            .as_ref()
            .and_then(|connect| connect.peer_opts.as_ref())
            .expect("peer options");
        assert_eq!(peer.connect_timeout, Some(CONNECT_TIMEOUT));
        assert_eq!(
            options.ratelimits.download_bps.map(NonZeroU32::get),
            Some(DOWNLOAD_BPS)
        );
    }

    #[test]
    fn persistence_paths_are_explicit_and_under_the_data_dir() {
        let options = session_options(Path::new("/data/downloads"));
        match options.persistence {
            Some(SessionPersistenceConfig::Json { folder }) => {
                assert_eq!(
                    folder.as_deref(),
                    Some(Path::new("/data/downloads/torrent/session"))
                );
            }
            _ => panic!("the session must persist to an explicit folder"),
        }
        let dht = options.dht.expect("dht enabled");
        let persistence = dht.persistence.expect("dht persistence");
        assert_eq!(
            persistence.config_filename.as_deref(),
            Some(Path::new("/data/downloads/torrent/dht.json"))
        );
    }

    #[test]
    fn audio_indices_come_from_the_torrents_own_file_list() {
        // A synthetic bencode torrent, not a download: two audio files around a
        // cover and a notes file, in the order the `.torrent` declares them.
        let bytes = bencode_torrent(&[
            "Book/cover.jpg",
            "Book/01 - Chapter One.mp3",
            "Book/notes.nfo",
            "Book/02 - Chapter Two.M4B",
        ]);
        let meta = parse_torrent(&bytes).expect("torrent");
        let relative: Vec<PathBuf> = meta
            .files
            .iter()
            .map(|file| PathBuf::from(file.path.replace('/', std::path::MAIN_SEPARATOR_STR)))
            .collect();
        assert_eq!(audio_indices(&relative), vec![1, 3]);
    }

    #[test]
    fn audio_selection_is_case_insensitive_and_ignores_other_files() {
        let files: Vec<PathBuf> = ["a.MP3", "b.m4a", "c.M4b", "d.jpg", "e", "f.mp3.part"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(audio_indices(&files), vec![0, 1, 2]);
    }

    #[test]
    fn finished_files_are_only_what_is_on_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let present = dir.path().join("Book/01.mp3");
        fs::create_dir_all(present.parent().expect("parent")).expect("dirs");
        fs::write(&present, b"ID3").expect("write");
        let relative = vec![PathBuf::from("Book/01.mp3"), PathBuf::from("Book/02.mp3")];
        assert_eq!(staged_files(dir.path(), &relative), vec![present]);
    }

    #[test]
    fn a_data_dir_that_cannot_be_prepared_is_an_unavailable_engine() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A file where the engine's directory belongs makes every session path
        // unusable, which is the one synchronous reason to refuse a start.
        fs::write(dir.path().join(ENGINE_DIR), b"not a directory").expect("blocker");
        let engine = RqbitEngine::new(dir.path());
        let error = expect_start_error(&engine, plan(dir.path().join("staging")));
        assert_eq!(error.code(), "torrent_engine_unavailable");
    }

    #[test]
    fn a_start_outside_a_runtime_is_an_unavailable_engine() {
        let dir = tempfile::tempdir().expect("tempdir");
        let engine = RqbitEngine::new(dir.path());
        let error = expect_start_error(&engine, plan(dir.path().join("staging")));
        assert_eq!(error.code(), "torrent_engine_unavailable");
    }

    #[tokio::test]
    async fn a_current_thread_runtime_is_an_unavailable_engine() {
        let dir = tempfile::tempdir().expect("tempdir");
        let engine = RqbitEngine::new(dir.path());
        let error = expect_start_error(&engine, plan(dir.path().join("staging")));
        assert_eq!(error.code(), "torrent_engine_unavailable");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stats_report_initializing_then_downloading() {
        let transfer = RqbitTransfer::new(
            PathBuf::from("/staging"),
            100,
            tokio::runtime::Handle::current(),
        );
        let stats = TorrentStats {
            state: TorrentStatsState::Initializing { paused: false },
            file_progress: Vec::new(),
            error: None,
            progress_bytes: 0,
            uploaded_bytes: 0,
            total_bytes: 100,
            finished: false,
            live: None,
        };
        transfer.update(&stats);
        let progress = transfer.progress();
        assert_eq!(progress.phase, TorrentPhase::Initializing);
        assert!(!progress.finished);

        let stats = TorrentStats {
            state: TorrentStatsState::Live,
            progress_bytes: 40,
            ..stats
        };
        transfer.update(&stats);
        let progress = transfer.progress();
        assert_eq!(progress.phase, TorrentPhase::Downloading);
        assert_eq!(progress.bytes, 40);
        assert_eq!(progress.total_bytes, 100);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_paused_shared_session_entry_is_resumed_instead_of_failing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bytes = bencode_torrent(&["Book/01 - Chapter One.mp3"]);
        let meta = parse_torrent(&bytes).expect("torrent");
        let save_dir = dir.path().join("staging");
        fs::create_dir_all(&save_dir).expect("staging");
        let plan = TorrentPlan {
            info_hash: meta.info_hash.clone(),
            name: meta.name,
            save_dir: save_dir.clone(),
            trackers: meta.trackers,
            files: meta.files,
            total_bytes: meta.total_bytes,
            source: TorrentSource::Bytes(bytes),
            options: TorrentOptions::new(),
        };
        let mut options = session_options(dir.path());
        options.dht = None;
        options.disable_trackers = true;
        let session = Session::new_with_opts(dir.path().join("output"), options)
            .await
            .expect("session");
        let listed = add_list_only(&session, &plan, Duration::from_secs(5))
            .await
            .expect("listed");
        let indices = audio_indices(&[PathBuf::from("Book/01 - Chapter One.mp3")]);
        let added = session
            .add_torrent(
                AddTorrent::TorrentFileBytes(listed.torrent_bytes.clone()),
                Some(AddTorrentOptions {
                    paused: true,
                    only_files: Some(indices.clone()),
                    overwrite: true,
                    output_folder: Some(plan.save_dir.to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .expect("add paused");
        let (_, handle) = match added {
            AddTorrentResponse::Added(id, handle)
            | AddTorrentResponse::AlreadyManaged(id, handle) => (id, handle),
            AddTorrentResponse::ListOnly(_) => panic!("expected a torrent handle"),
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if matches!(handle.stats().state, TorrentStatsState::Paused) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the paused torrent to finish its initial check");

        let (_, resumed) = acquire_torrent(&session, &plan, &listed, &indices)
            .await
            .expect("acquire must resume the paused entry");
        assert_eq!(resumed.id(), handle.id());
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let stats = resumed.stats();
                match stats.state {
                    TorrentStatsState::Live | TorrentStatsState::Initializing { paused: false } => {
                        break;
                    }
                    TorrentStatsState::Paused
                    | TorrentStatsState::Initializing { paused: true } => {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    TorrentStatsState::Error => panic!("unexpected error: {:?}", stats.error),
                }
            }
        })
        .await
        .expect("the resumed torrent to leave paused");
        let _ = session.pause(&resumed).await;
    }

    fn expect_start_error(engine: &RqbitEngine, plan: TorrentPlan) -> Error {
        match engine.start(&plan) {
            Ok(_) => panic!("the engine must not start"),
            Err(error) => error,
        }
    }

    /// Minimal single-file-per-entry torrent, enough for the file list and the
    /// info hash. Mirrors the shape `parse_torrent` accepts.
    fn bencode_torrent(paths: &[&str]) -> Vec<u8> {
        let mut files = String::from("l");
        for path in paths {
            let (directory, name) = path.split_once('/').unwrap_or(("", path));
            let mut components = String::from("l");
            if !directory.is_empty() {
                components.push_str(&format!("{}:{}", directory.len(), directory));
            }
            components.push_str(&format!("{}:{name}e", name.len()));
            files.push_str(&format!("d6:lengthi1e4:path{components}e"));
        }
        files.push('e');
        let info = format!(
            "d5:files{files}4:name4:Book12:piece lengthi16384e6:pieces20:01234567890123456789e"
        );
        let announce = "udp://tracker.example:1337/announce";
        format!(
            "d8:announce{}:{announce}13:announce-listll{}:{announce}ee4:info{info}e",
            announce.len(),
            announce.len()
        )
        .into_bytes()
    }
}
