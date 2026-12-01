//! The queue file: `align/queue.json`, its version and its atomic write.
//!
//! Kept apart from the state machine so a kill-safety change is one file and
//! the policy in `super` never reads the disk.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::AlignWorkItem;

pub(super) const QUEUE_FILE: &str = "queue.json";
/// Bump when an incompatible change makes old pending work unsafe to resume.
///
/// 2 added the retry record and the reported holes. A version 1 file still
/// loads: its jobs are simply not owed anything, and its holes were never
/// recorded in the first place.
const ALIGN_QUEUE_VERSION: u32 = 2;

/// The queue payload written across process restarts.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedQueue {
    #[serde(default)]
    version: u32,
    /// Playhead windows first; older queue files simply have none.
    #[serde(default)]
    priority: Vec<AlignWorkItem>,
    #[serde(default)]
    pending: Vec<AlignWorkItem>,
    /// Windows the policy gave up on. Not work: a hole the Flip reports.
    #[serde(default)]
    gaps: Vec<AlignWorkItem>,
}

/// A queue file split into the two work ranks plus the reported holes.
#[derive(Debug, Default, PartialEq)]
pub struct RestoredQueue {
    pub priority: Vec<AlignWorkItem>,
    pub background: Vec<AlignWorkItem>,
    pub gaps: Vec<AlignWorkItem>,
}

pub fn queue_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("align").join(QUEUE_FILE)
}

/// Load the playhead windows, the background work and the reported holes.
///
/// A version 1 file loads: it has no retry records and no holes, and its jobs
/// were never owed anything the new fields would describe.
pub fn load_queue(path: &Path) -> RestoredQueue {
    let Ok(text) = fs::read_to_string(path) else {
        return RestoredQueue::default();
    };
    let Some(queue) = serde_json::from_str::<PersistedQueue>(&text).ok() else {
        return RestoredQueue::default();
    };
    if queue.version != ALIGN_QUEUE_VERSION && queue.version != 1 {
        return RestoredQueue::default();
    }
    let usable = |item: &AlignWorkItem| item.book_id > 0;
    RestoredQueue {
        priority: queue
            .priority
            .iter()
            .filter(|item| usable(item))
            .cloned()
            .collect(),
        background: queue
            .pending
            .iter()
            .filter(|item| usable(item))
            .cloned()
            .collect(),
        gaps: queue
            .gaps
            .iter()
            .filter(|item| usable(item))
            .cloned()
            .collect(),
    }
}

/// Persist pending work atomically so a kill cannot leave half a queue.
pub fn save_queue(path: &Path, items: &[AlignWorkItem]) -> std::io::Result<()> {
    save_queue_split(path, &[], items, &[])
}

/// Persist the priority, background and hole halves without losing their order.
pub fn save_queue_split(
    path: &Path,
    priority: &[AlignWorkItem],
    background: &[AlignWorkItem],
    gaps: &[AlignWorkItem],
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&PersistedQueue {
        version: ALIGN_QUEUE_VERSION,
        priority: priority.to_vec(),
        pending: background.to_vec(),
        gaps: gaps.to_vec(),
    })
    .map_err(std::io::Error::other)?;
    let staged = path.with_extension(format!("json.tmp-{}", std::process::id()));
    fs::write(&staged, text)?;
    match fs::rename(&staged, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&staged);
            Err(error)
        }
    }
}
