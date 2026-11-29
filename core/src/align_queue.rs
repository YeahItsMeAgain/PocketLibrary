//! Ordering and persistence for the automatic alignment queue.
//!
//! Alignment runs in listening order: the chapter being listened to first, then
//! the ones ahead, then the rest. This state machine has no Tauri, audio or ONNX
//! dependency so the order and the crash-safe resume can be tested on a host.
//! The shell owns the one worker, the playback pause and the events.
//!
//! The queue persists chapter work, not sentences. Completed chapters are
//! already in the artifact cache before the next chapter begins, so a kill only
//! loses the chapter in flight; the restarted process queues that one again.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const QUEUE_FILE: &str = "queue.json";
/// Bump when an incompatible change makes old pending work unsafe to resume.
const ALIGN_QUEUE_VERSION: u32 = 1;

/// The stages the chip can show. They name real work, not a spinner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignStage {
    Preparing,
    Transcribing,
    Matching,
}

impl AlignStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Transcribing => "transcribing",
            Self::Matching => "matching",
        }
    }
}

/// One chapter still to align.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignWorkItem {
    pub book_id: i64,
    pub chapter_index: usize,
}

/// The full queue state sent as `align://queue`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignQueueState {
    pub running: bool,
    pub paused: bool,
    pub stopped: bool,
    pub pending: usize,
    pub completed: u64,
    pub failed: u64,
    pub current_book_id: Option<i64>,
    pub current_chapter: Option<usize>,
    /// "preparing" | "transcribing" | "matching" | null
    pub stage: Option<String>,
    pub error: Option<String>,
}

/// One stage event sent as `align://progress`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignProgress {
    pub book_id: i64,
    pub chapter_index: usize,
    pub stage: String,
    pub index: u64,
    pub total: u64,
}

/// Listening order for `chapter_count` chapters, starting at `anchor`.
///
/// The anchor chapter first, then everything ahead of it in play order, then
/// the chapters before it. Jumping chapters therefore moves the work with the
/// listener instead of leaving the queue at chapter one.
pub fn listening_order(chapter_count: usize, anchor: usize) -> Vec<usize> {
    if chapter_count == 0 {
        return Vec::new();
    }
    let anchor = anchor.min(chapter_count - 1);
    (0..chapter_count)
        .map(|offset| (anchor + offset) % chapter_count)
        .collect()
}

/// The queue payload written across process restarts.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedQueue {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    pending: Vec<AlignWorkItem>,
}

/// Pure queue state. Exactly one chapter runs at a time.
#[derive(Default)]
pub struct QueueCore {
    pending: VecDeque<AlignWorkItem>,
    current: Option<AlignWorkItem>,
    paused: bool,
    running: bool,
    stopped: bool,
    completed: u64,
    failed: u64,
    stage: Option<AlignStage>,
    waiting: bool,
    error: Option<String>,
}

impl QueueCore {
    /// Idempotently append this book's chapters, preserving the given order.
    ///
    /// The caller supplies `listening_order`, so the core never has to know
    /// where the player is. An explicit enqueue clears a previous `stop`.
    pub fn enqueue(&mut self, book_id: i64, chapters: impl IntoIterator<Item = usize>) -> usize {
        let mut added = 0;
        for chapter_index in chapters {
            let item = AlignWorkItem {
                book_id,
                chapter_index,
            };
            if self.current.as_ref() == Some(&item) || self.pending.contains(&item) {
                continue;
            }
            self.pending.push_back(item);
            added += 1;
        }
        if added > 0 {
            self.stopped = false;
            self.waiting = false;
            self.error = None;
        }
        added
    }

    /// Append a whole book in listening order.
    pub fn enqueue_in_order(&mut self, book_id: i64, chapter_count: usize, anchor: usize) -> usize {
        self.enqueue(book_id, listening_order(chapter_count, anchor))
    }

    /// Drop this book's pending work. A running chapter finishes normally.
    pub fn remove_book(&mut self, book_id: i64) -> bool {
        let before = self.pending.len();
        self.pending.retain(|item| item.book_id != book_id);
        before != self.pending.len()
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if !paused {
            self.waiting = false;
        }
    }

    /// Stop the queue and keep completed chapters. The shell cancels the
    /// chapter in flight; the next enqueue starts again from the artifact.
    pub fn stop(&mut self) {
        self.pending.clear();
        self.stopped = true;
        self.waiting = false;
        self.stage = None;
    }

    /// The worker may run after an explicit stop.
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub fn can_start(&self) -> bool {
        !self.paused
            && !self.stopped
            && !self.running
            && self.current.is_none()
            && !self.pending.is_empty()
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting
    }

    pub fn peek(&self) -> Option<AlignWorkItem> {
        self.pending.front().cloned()
    }

    pub fn take_next(&mut self) -> Option<AlignWorkItem> {
        if !self.can_start() {
            return None;
        }
        let item = self.pending.pop_front()?;
        self.current = Some(item.clone());
        self.running = true;
        self.stage = None;
        self.waiting = false;
        self.error = None;
        Some(item)
    }

    pub fn set_stage(&mut self, item: &AlignWorkItem, stage: AlignStage) {
        if self.current.as_ref() == Some(item) {
            self.stage = Some(stage);
        }
    }

    /// Complete the chapter in flight.
    pub fn complete_current(&mut self) {
        if self.current.take().is_some() {
            self.completed += 1;
        }
        self.running = false;
        self.stage = None;
        self.waiting = false;
    }

    /// Abandon the chapter in flight after a stop or a crash.
    pub fn cancel_current(&mut self) {
        self.current = None;
        self.running = false;
        self.stage = None;
        self.waiting = false;
    }

    /// Record a chapter failure and move on. The artifact keeps other chapters.
    pub fn fail_current(&mut self, code: impl Into<String>) {
        if self.current.take().is_some() {
            self.failed += 1;
        }
        self.running = false;
        self.stage = None;
        self.waiting = false;
        self.error = Some(code.into());
    }

    /// Models or the player are not ready. Keep every pending chapter.
    pub fn mark_waiting(&mut self) {
        self.waiting = true;
        self.running = false;
        self.stage = None;
    }

    pub fn snapshot(&self) -> AlignQueueState {
        AlignQueueState {
            running: self.running,
            paused: self.paused,
            stopped: self.stopped,
            pending: self.pending.len(),
            completed: self.completed,
            failed: self.failed,
            current_book_id: self.current.as_ref().map(|item| item.book_id),
            current_chapter: self.current.as_ref().map(|item| item.chapter_index),
            stage: self.stage.map(|stage| stage.as_str().to_owned()),
            error: self.error.clone(),
        }
    }

    pub fn progress(&self, item: &AlignWorkItem, stage: AlignStage) -> AlignProgress {
        let index = self.completed + self.failed + 1;
        let total = index + self.pending.len() as u64;
        AlignProgress {
            book_id: item.book_id,
            chapter_index: item.chapter_index,
            stage: stage.as_str().to_owned(),
            index,
            total,
        }
    }

    /// Current first so a chapter interrupted by process death is retried
    /// before work that had not started.
    pub fn persist_items(&self) -> Vec<AlignWorkItem> {
        self.current
            .iter()
            .chain(self.pending.iter())
            .cloned()
            .collect()
    }
}

pub fn queue_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("align").join(QUEUE_FILE)
}

/// Load pending chapter work, current first.
pub fn load_queue(path: &Path) -> Vec<AlignWorkItem> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Some(queue) = serde_json::from_str::<PersistedQueue>(&text).ok() else {
        return Vec::new();
    };
    if queue.version != ALIGN_QUEUE_VERSION {
        return Vec::new();
    }
    queue
        .pending
        .into_iter()
        .filter(|item| item.book_id > 0)
        .collect()
}

/// Persist pending work atomically so a kill cannot leave half a queue.
pub fn save_queue(path: &Path, items: &[AlignWorkItem]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&PersistedQueue {
        version: ALIGN_QUEUE_VERSION,
        pending: items.to_vec(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listening_order_starts_at_the_anchor_then_wraps() {
        assert_eq!(listening_order(5, 2), vec![2, 3, 4, 0, 1]);
        assert_eq!(listening_order(3, 0), vec![0, 1, 2]);
        assert_eq!(listening_order(3, 99), vec![2, 0, 1]);
        assert!(listening_order(0, 0).is_empty());
    }

    #[test]
    fn enqueue_dedupes_and_keeps_the_given_order() {
        let mut core = QueueCore::default();
        assert_eq!(core.enqueue_in_order(7, 4, 2), 4);
        assert_eq!(core.enqueue_in_order(7, 4, 2), 0, "already queued");
        let order: Vec<_> = core.pending.iter().map(|item| item.chapter_index).collect();
        assert_eq!(order, vec![2, 3, 0, 1]);

        let first = core.take_next().expect("first");
        assert_eq!(first.chapter_index, 2);
        assert_eq!(core.take_next(), None, "one chapter at a time");
        core.complete_current();
        assert_eq!(core.take_next().expect("second").chapter_index, 3);
    }

    #[test]
    fn pause_stops_new_chapters_until_resumed() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(1, 2, 0);
        core.set_paused(true);
        assert!(!core.can_start());
        assert_eq!(core.take_next(), None);

        core.set_paused(false);
        assert_eq!(core.take_next().expect("chapter").chapter_index, 0);
        core.complete_current();
        assert_eq!(core.snapshot().completed, 1);
        assert_eq!(core.take_next().expect("next").chapter_index, 1);
    }

    #[test]
    fn waiting_keeps_every_pending_chapter() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(3, 3, 1);
        core.mark_waiting();
        let state = core.snapshot();
        assert_eq!(state.pending, 3);
        assert!(!state.running);
        core.set_paused(false);
        assert_eq!(core.take_next().expect("first").chapter_index, 1);
    }

    #[test]
    fn stop_clears_pending_but_completed_work_is_already_on_disk() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(4, 3, 0);
        let item = core.take_next().expect("first");
        core.complete_current();
        core.enqueue_in_order(4, 3, 0);
        assert_eq!(core.snapshot().completed, 1);

        core.stop();
        let state = core.snapshot();
        assert!(state.stopped);
        assert_eq!(state.pending, 0);
        assert!(!core.can_start());

        // A later explicit enqueue starts again; the worker skips chapters the
        // artifact already holds.
        core.enqueue_in_order(4, 3, 2);
        assert!(!core.is_stopped());
        assert_eq!(core.take_next().expect("restart").chapter_index, 2);
        let _ = item;
    }

    #[test]
    fn the_current_chapter_persists_first() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("align").join(QUEUE_FILE);
        let mut core = QueueCore::default();
        core.enqueue_in_order(9, 3, 1);
        let current = core.take_next().expect("current");
        assert_eq!(current.chapter_index, 1);

        save_queue(&path, &core.persist_items()).expect("save");
        let restored = load_queue(&path);
        assert_eq!(
            restored,
            vec![
                AlignWorkItem {
                    book_id: 9,
                    chapter_index: 1
                },
                AlignWorkItem {
                    book_id: 9,
                    chapter_index: 2
                },
                AlignWorkItem {
                    book_id: 9,
                    chapter_index: 0
                },
            ]
        );

        let mut reloaded = QueueCore::default();
        for item in restored {
            reloaded.enqueue(item.book_id, [item.chapter_index]);
        }
        assert_eq!(reloaded.take_next().expect("resume").chapter_index, 1);
    }

    #[test]
    fn a_failed_chapter_moves_on_without_losing_the_rest() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(5, 2, 0);
        let item = core.take_next().expect("first");
        core.fail_current("decode failed");
        let state = core.snapshot();
        assert_eq!(state.failed, 1);
        assert_eq!(state.error.as_deref(), Some("decode failed"));
        assert_eq!(state.pending, 1);
        assert_eq!(core.take_next().expect("second").chapter_index, 1);
        let _ = item;
    }
}
