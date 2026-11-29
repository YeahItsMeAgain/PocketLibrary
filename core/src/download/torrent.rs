//! The BitTorrent engine seam.
//!
//! ADR 0010 chooses an in-process client that writes pieces into app-private
//! staging and never serves a piece. This module is the seam that decision
//! names: a plan (hash, staging directory, trackers, files), an engine that
//! starts it, and a handle the queue can poll and cancel. The real engine lives
//! in [`super::rqbit_engine`]; [`NoTorrentEngine`] is what a build without it
//! carries, so the queue can keep failing torrent rows with one clear code.
//!
//! Upload is not a runtime option at all: [`TorrentOptions`] has no constructor
//! that enables it, and asking to start an upload is an error.

use std::path::PathBuf;
use std::sync::Arc;

use crate::acquisition::torrent::TorrentFile;
use crate::error::{Error, Result};

/// The options a torrent download runs with.
///
/// There is exactly one value, and it never uploads. Keeping the field private
/// means no caller can construct an uploading session by accident.
#[derive(Debug, Clone, Copy, Default)]
pub struct TorrentOptions {
    upload: bool,
}

impl TorrentOptions {
    /// The only options this app ever uses.
    pub fn new() -> Self {
        Self { upload: false }
    }

    pub fn upload_enabled(&self) -> bool {
        self.upload
    }

    /// A test and a future engine both call this before opening a listen
    /// socket. It can only answer an error.
    pub fn start_upload(&self) -> Result<()> {
        if self.upload {
            return Err(Error::TorrentUploadDisabled);
        }
        Err(Error::TorrentUploadDisabled)
    }
}

/// Everything an engine needs to start one download.
#[derive(Debug, Clone)]
pub struct TorrentPlan {
    pub info_hash: String,
    pub name: String,
    /// App-private staging directory. The library folder is never handed to
    /// the engine.
    pub save_dir: PathBuf,
    pub trackers: Vec<String>,
    pub files: Vec<TorrentFile>,
    pub total_bytes: u64,
    /// The validated `.torrent` bytes. The metadata half already fetched and
    /// hashed them through the app's own HTTPS client, so the engine never has
    /// to speak HTTPS itself (ADR 0010) and never resolves a magnet.
    pub torrent_bytes: Vec<u8>,
    pub options: TorrentOptions,
}

impl TorrentPlan {
    pub fn upload_enabled(&self) -> bool {
        self.options.upload_enabled()
    }
}

/// A live download. The queue polls it and cancels it.
pub trait TorrentTransfer: Send + Sync {
    fn progress(&self) -> TorrentProgress;
    /// Stop the transfer and leave the staged pieces for a retry.
    fn cancel(&self);
    /// The files that finished, in staged form.
    fn finished_files(&self) -> Vec<PathBuf>;
}

/// How far a transfer has got. `Initializing` covers metadata resolution, which
/// for a `.torrent` hand-over is quick but still happens off the queue's thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TorrentPhase {
    #[default]
    Initializing,
    Downloading,
    Finished,
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct TorrentProgress {
    pub bytes: u64,
    pub total_bytes: u64,
    pub finished: bool,
    pub phase: TorrentPhase,
    /// Set once the transfer stopped short. The queue fails the row with
    /// [`TorrentFailure::error`] rather than inventing a second vocabulary.
    pub failure: Option<TorrentFailure>,
}

/// Why a transfer stopped short, in terms the queue already knows.
///
/// A torrent can fail in more places than an HTTP GET, but the download row
/// only needs to know which existing handler and message apply. Keeping this a
/// small closed set means the engine cannot leak a new wire code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentFailure {
    /// The session could not be created. This is the only case that means the
    /// build cannot run torrents at all.
    Engine,
    /// The `.torrent` bytes could not be read or its file list was unusable.
    Metadata,
    /// The swarm never delivered the selected files, or the engine gave up.
    Transfer,
    /// The torrent carries no audio file to land.
    NoAudio,
}

impl TorrentFailure {
    /// Map onto an existing download error. Details belong in diagnostics, so
    /// each variant carries one stable, readable sentence.
    pub fn error(self) -> Error {
        match self {
            Self::Engine => Error::TorrentEngineUnavailable {
                message: "the BitTorrent session could not be created".to_owned(),
            },
            Self::Metadata => Error::TorrentFormatChanged {
                message: "the engine could not read the .torrent file list".to_owned(),
            },
            Self::Transfer => Error::DownloadMirrorFailed {
                message: "the torrent swarm stopped delivering pieces".to_owned(),
            },
            Self::NoAudio => Error::DownloadInvalidBook,
        }
    }
}

/// An in-process BitTorrent client. [`super::rqbit_engine::RqbitEngine`] is the
/// implementation this build installs; the trait is the landing seam for it.
pub trait TorrentEngine: Send + Sync {
    fn start(&self, plan: &TorrentPlan) -> Result<Arc<dyn TorrentTransfer>>;
}

/// The engine this build actually has: none.
#[allow(dead_code)]
pub struct NoTorrentEngine;

impl TorrentEngine for NoTorrentEngine {
    fn start(&self, _plan: &TorrentPlan) -> Result<Arc<dyn TorrentTransfer>> {
        Err(Error::TorrentEngineUnavailable {
            message: "no BitTorrent engine is linked in this build".to_owned(),
        })
    }
}

/// A plan is only started through [`TorrentEngine::start`], which receives the
/// upload-disabled options. This helper keeps the invariant testable in one
/// place.
pub fn assert_no_upload(plan: &TorrentPlan) -> Result<()> {
    if plan.upload_enabled() {
        return Err(Error::TorrentUploadDisabled);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upload_path_cannot_start() {
        let options = TorrentOptions::new();
        assert!(!options.upload_enabled());
        assert!(matches!(
            options.start_upload(),
            Err(Error::TorrentUploadDisabled)
        ));
    }

    #[test]
    fn a_plan_carries_upload_disabled_into_the_engine() {
        let plan = TorrentPlan {
            info_hash: "a".repeat(40),
            name: "A Book".into(),
            save_dir: PathBuf::from("/tmp/staging"),
            trackers: vec!["udp://tracker.example:1337/announce".into()],
            files: Vec::new(),
            total_bytes: 10,
            torrent_bytes: Vec::new(),
            options: TorrentOptions::new(),
        };
        assert!(!plan.upload_enabled());
        assert!(assert_no_upload(&plan).is_ok());
        assert!(matches!(
            plan.options.start_upload(),
            Err(Error::TorrentUploadDisabled)
        ));
    }

    #[test]
    fn the_stub_engine_refuses_to_start() {
        let plan = TorrentPlan {
            info_hash: "a".repeat(40),
            name: "A Book".into(),
            save_dir: PathBuf::from("/tmp/staging"),
            trackers: Vec::new(),
            files: Vec::new(),
            total_bytes: 0,
            torrent_bytes: Vec::new(),
            options: TorrentOptions::new(),
        };
        let error = match NoTorrentEngine.start(&plan) {
            Ok(_) => panic!("the stub engine must not start"),
            Err(error) => error,
        };
        assert_eq!(error.code(), "torrent_engine_unavailable");
    }

    #[test]
    fn a_transfer_failure_reuses_the_queue_vocabulary() {
        assert_eq!(
            TorrentFailure::Engine.error().code(),
            "torrent_engine_unavailable"
        );
        assert_eq!(
            TorrentFailure::Metadata.error().code(),
            "torrent_format_changed"
        );
        assert_eq!(TorrentFailure::Transfer.error().code(), "mirror_failed");
        assert_eq!(TorrentFailure::NoAudio.error().code(), "invalid_book");
    }

    #[test]
    fn progress_starts_initializing_with_no_failure() {
        let progress = TorrentProgress::default();
        assert_eq!(progress.phase, TorrentPhase::Initializing);
        assert!(progress.failure.is_none());
        assert!(!progress.finished);
    }
}
