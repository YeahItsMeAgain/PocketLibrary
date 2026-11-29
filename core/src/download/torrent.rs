//! The BitTorrent engine seam.
//!
//! ADR 0010 chooses an in-process client that writes pieces into app-private
//! staging and never serves a piece. This module is the seam that decision
//! names: a plan (hash, staging directory, trackers, files), an engine that
//! starts it, and a handle the queue can poll and cancel.
//!
//! The engine itself is not linked in this build. `DownloadManager` therefore
//! carries `None`, fetches and validates the `.torrent`, stages the directory,
//! records the tracker posture in diagnostics, and fails the row with
//! `torrent_engine_unavailable` before any piece is requested. Upload is not a
//! runtime option at all: [`TorrentOptions`] has no constructor that enables it,
//! and asking to start an upload is an error.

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

#[derive(Debug, Clone, Default)]
pub struct TorrentProgress {
    pub bytes: u64,
    pub total_bytes: u64,
    pub finished: bool,
}

/// An in-process BitTorrent client. The real implementation is the stub this
/// ticket leaves out; the trait is the landing seam for it.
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
            options: TorrentOptions::new(),
        };
        let error = match NoTorrentEngine.start(&plan) {
            Ok(_) => panic!("the stub engine must not start"),
            Err(error) => error,
        };
        assert_eq!(error.code(), "torrent_engine_unavailable");
    }
}
