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
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::align::{ALIGN_WINDOW_WALL_RATE, AlignWindow};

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

/// One chapter or one bounded window still to align.
///
/// `window` is absent for a genuinely chaptered narration, where the chapter is
/// the unit. It is present for a long unmarked file, so a job carries the exact
/// audio slice instead of the whole book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignWorkItem {
    pub book_id: i64,
    pub chapter_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<AlignWindow>,
}

impl AlignWorkItem {
    pub fn chapter(book_id: i64, chapter_index: usize) -> Self {
        Self {
            book_id,
            chapter_index,
            window: None,
        }
    }

    pub fn window(book_id: i64, chapter_index: usize, window: AlignWindow) -> Self {
        Self {
            book_id,
            chapter_index,
            window: Some(window),
        }
    }
}

/// What the room can say about the current window.
///
/// `aligned_ms` is an estimate derived from the conservative wall rate, not a
/// pretend percentage; `eta_ms` is the part the UI shows as "/ ~40s".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignWindowProgress {
    pub start_ms: i64,
    pub duration_ms: i64,
    pub aligned_ms: i64,
    pub eta_ms: i64,
}

/// The full queue state sent as `align://queue`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignQueueState {
    pub running: bool,
    pub paused: bool,
    pub stopped: bool,
    pub pending: usize,
    /// Playhead windows that jump ahead of the rest of the queue.
    pub priority: usize,
    pub completed: u64,
    pub failed: u64,
    pub current_book_id: Option<i64>,
    pub current_chapter: Option<usize>,
    /// "preparing" | "transcribing" | "matching" | null
    pub stage: Option<String>,
    /// The bounded window in flight, with its honest time estimate.
    pub window: Option<AlignWindowProgress>,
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

/// Count a window's progress from the wall-clock time already spent on it.
///
/// The aligner reports phases, not per-frame progress, so the honest thing to
/// show is time: the audio the conservative rate says is behind us and the time
/// the same rate says is still to come. It is a countdown, never a percentage.
pub fn estimate_window_progress(window: AlignWindow, elapsed_wall_ms: i64) -> AlignWindowProgress {
    let elapsed = elapsed_wall_ms.max(0);
    let budget = (window.duration_ms.max(0) as f64 * ALIGN_WINDOW_WALL_RATE).round() as i64;
    let aligned =
        ((elapsed as f64 / ALIGN_WINDOW_WALL_RATE).round() as i64).min(window.duration_ms.max(0));
    AlignWindowProgress {
        start_ms: window.start_ms,
        duration_ms: window.duration_ms,
        aligned_ms: aligned,
        eta_ms: budget.saturating_sub(elapsed).max(0),
    }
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
    /// Playhead windows first; older queue files simply have none.
    #[serde(default)]
    priority: Vec<AlignWorkItem>,
    #[serde(default)]
    pending: Vec<AlignWorkItem>,
}

/// Pure queue state. Exactly one item runs at a time.
///
/// `priority` holds the window at the playhead; `pending` is background work
/// (the other chapters of a genuinely chaptered book). The worker may take a
/// priority item while the player is running and leaves background work until
/// it pauses, so Follow can stay ahead of the voice without aligning the world.
#[derive(Default)]
pub struct QueueCore {
    priority: VecDeque<AlignWorkItem>,
    pending: VecDeque<AlignWorkItem>,
    current: Option<AlignWorkItem>,
    /// Whether `current` came from `priority`, so a pause puts it back where a
    /// resume will find it at the same rank.
    current_priority: bool,
    paused: bool,
    running: bool,
    stopped: bool,
    completed: u64,
    failed: u64,
    stage: Option<AlignStage>,
    waiting: bool,
    error: Option<String>,
    item_started_at: Option<Instant>,
}

impl QueueCore {
    /// Idempotently append this book's chapters, preserving the given order.
    ///
    /// The caller supplies `listening_order`, so the core never has to know
    /// where the player is. An explicit enqueue clears a previous `stop`.
    pub fn enqueue(&mut self, book_id: i64, chapters: impl IntoIterator<Item = usize>) -> usize {
        let mut added = 0;
        for chapter_index in chapters {
            if self.enqueue_item(AlignWorkItem::chapter(book_id, chapter_index)) {
                added += 1;
            }
        }
        added
    }

    /// Add one item to the background queue unless it is already known.
    pub fn enqueue_item(&mut self, item: AlignWorkItem) -> bool {
        if self.current.as_ref() == Some(&item)
            || self.priority.contains(&item)
            || self.pending.contains(&item)
        {
            return false;
        }
        self.pending.push_back(item);
        self.stopped = false;
        self.waiting = false;
        self.error = None;
        true
    }

    /// Queue a playhead window ahead of background work, in listening order.
    ///
    /// The first window is taken first; a later window queued for the same
    /// Book follows it, so a seek never puts the next window ahead of the one
    /// that covers the listener. [`Self::clear_windows`] is what drops a stale
    /// playhead after a jump.
    pub fn enqueue_priority(&mut self, item: AlignWorkItem) -> bool {
        self.enqueue_priority_side(item, false)
    }

    /// Put the window that covers the current playhead at the very front.
    ///
    /// This is how the Book being listened to outranks a window another Book
    /// queued earlier; its own extension windows stay in behind it.
    pub fn enqueue_playhead(&mut self, item: AlignWorkItem) -> bool {
        self.enqueue_priority_side(item, true)
    }

    fn enqueue_priority_side(&mut self, item: AlignWorkItem, front: bool) -> bool {
        if self.current.as_ref() == Some(&item) {
            return false;
        }
        self.pending.retain(|queued| queued != &item);
        if self.priority.contains(&item) {
            return false;
        }
        if front {
            self.priority.push_front(item);
        } else {
            self.priority.push_back(item);
        }
        self.stopped = false;
        self.waiting = false;
        self.error = None;
        true
    }

    /// Drop this Book's queued windows without touching the one in flight.
    ///
    /// A seek makes every window queued for the old position stale; a running
    /// window is left to finish because its work is already paid for.
    pub fn clear_windows(&mut self, book_id: i64) -> usize {
        let before = self.priority.len() + self.pending.len();
        self.priority
            .retain(|item| item.book_id != book_id || item.window.is_none());
        self.pending
            .retain(|item| item.book_id != book_id || item.window.is_none());
        before - (self.priority.len() + self.pending.len())
    }

    /// Append a whole book in listening order.
    pub fn enqueue_in_order(&mut self, book_id: i64, chapter_count: usize, anchor: usize) -> usize {
        self.enqueue(book_id, listening_order(chapter_count, anchor))
    }

    /// Drop this book's pending work. A running item finishes normally.
    pub fn remove_book(&mut self, book_id: i64) -> bool {
        let before = self.priority.len() + self.pending.len();
        self.priority.retain(|item| item.book_id != book_id);
        self.pending.retain(|item| item.book_id != book_id);
        before != self.priority.len() + self.pending.len()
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
        self.priority.clear();
        self.pending.clear();
        self.stopped = true;
        self.waiting = false;
        self.stage = None;
    }

    /// Pause and put the item in flight back at the front of its own rank.
    ///
    /// A pause from the shade has to stop the computation, because the wake
    /// lock went with the service; but the chapter already half-aligned must
    /// not be thrown away, so it is re-queued where a resume takes it next. A
    /// background chapter returns to the background queue, so a playing Book
    /// still does not have to wait for it.
    pub fn pause_and_requeue(&mut self) -> bool {
        self.paused = true;
        self.waiting = false;
        self.stage = None;
        let Some(item) = self.current.take() else {
            self.finish_in_flight();
            return false;
        };
        if self.current_priority {
            self.priority.push_front(item);
        } else {
            self.pending.push_front(item);
        }
        self.finish_in_flight();
        true
    }

    /// The worker may run after an explicit stop.
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// Whether work exists now. Background work waits while the player runs.
    pub fn has_work(&self, allow_background: bool) -> bool {
        !self.paused
            && !self.stopped
            && !self.running
            && self.current.is_none()
            && (!self.priority.is_empty() || (allow_background && !self.pending.is_empty()))
    }

    pub fn can_start(&self) -> bool {
        self.has_work(true)
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting
    }

    pub fn peek(&self) -> Option<AlignWorkItem> {
        self.priority
            .front()
            .or_else(|| self.pending.front())
            .cloned()
    }

    pub fn take_next(&mut self) -> Option<AlignWorkItem> {
        self.take_next_work(true)
    }

    /// Take a priority item first, then background work when allowed.
    pub fn take_next_work(&mut self, allow_background: bool) -> Option<AlignWorkItem> {
        if !self.has_work(allow_background) {
            return None;
        }
        let (item, priority) = match self.priority.pop_front() {
            Some(item) => (item, true),
            None => (self.pending.pop_front()?, false),
        };
        self.current = Some(item.clone());
        self.current_priority = priority;
        self.running = true;
        self.stage = None;
        self.waiting = false;
        self.error = None;
        self.item_started_at = Some(Instant::now());
        Some(item)
    }

    pub fn set_stage(&mut self, item: &AlignWorkItem, stage: AlignStage) {
        if self.current.as_ref() == Some(item) {
            self.stage = Some(stage);
        }
    }

    /// Complete the item in flight.
    pub fn complete_current(&mut self) {
        if self.current.take().is_some() {
            self.completed += 1;
        }
        self.finish_in_flight();
    }

    /// Abandon the item in flight after a stop or a crash.
    pub fn cancel_current(&mut self) {
        self.current = None;
        self.finish_in_flight();
    }

    /// Record a failure and move on. The artifact keeps other chapters.
    pub fn fail_current(&mut self, code: impl Into<String>) {
        if self.current.take().is_some() {
            self.failed += 1;
        }
        self.finish_in_flight();
        self.error = Some(code.into());
    }

    fn finish_in_flight(&mut self) {
        self.running = false;
        self.current_priority = false;
        self.stage = None;
        self.waiting = false;
        self.item_started_at = None;
    }

    /// Models or the player are not ready. Keep every pending chapter.
    pub fn mark_waiting(&mut self) {
        self.waiting = true;
        self.running = false;
        self.stage = None;
        self.item_started_at = None;
    }

    pub fn snapshot(&self) -> AlignQueueState {
        let window = self.current.as_ref().and_then(|item| {
            item.window.map(|window| {
                let elapsed = self
                    .item_started_at
                    .map(|started| started.elapsed().as_millis() as i64)
                    .unwrap_or(0);
                estimate_window_progress(window, elapsed)
            })
        });
        AlignQueueState {
            running: self.running,
            paused: self.paused,
            stopped: self.stopped,
            pending: self.priority.len() + self.pending.len(),
            priority: self.priority.len(),
            completed: self.completed,
            failed: self.failed,
            current_book_id: self.current.as_ref().map(|item| item.book_id),
            current_chapter: self.current.as_ref().map(|item| item.chapter_index),
            stage: self.stage.map(|stage| stage.as_str().to_owned()),
            window,
            error: self.error.clone(),
        }
    }

    pub fn progress(&self, item: &AlignWorkItem, stage: AlignStage) -> AlignProgress {
        let index = self.completed + self.failed + 1;
        let total = index + self.priority.len() as u64 + self.pending.len() as u64;
        AlignProgress {
            book_id: item.book_id,
            chapter_index: item.chapter_index,
            stage: stage.as_str().to_owned(),
            index,
            total,
        }
    }

    /// Current first so an item interrupted by process death is retried
    /// before work that had not started; priority work stays ahead of it all.
    pub fn persist_items(&self) -> Vec<AlignWorkItem> {
        self.current
            .iter()
            .chain(self.priority.iter())
            .chain(self.pending.iter())
            .cloned()
            .collect()
    }

    /// Priority and pending work, for the persistence split.
    pub fn persist_priority(&self) -> Vec<AlignWorkItem> {
        self.current
            .iter()
            .chain(self.priority.iter())
            .cloned()
            .collect()
    }

    pub fn persist_background(&self) -> Vec<AlignWorkItem> {
        self.pending.iter().cloned().collect()
    }
}

pub fn queue_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("align").join(QUEUE_FILE)
}

/// Load pending chapter work, priority first.
pub fn load_queue(path: &Path) -> Vec<AlignWorkItem> {
    let (priority, background) = load_queue_split(path);
    priority.into_iter().chain(background).collect()
}

/// Load the playhead windows and the background work separately.
pub fn load_queue_split(path: &Path) -> (Vec<AlignWorkItem>, Vec<AlignWorkItem>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (Vec::new(), Vec::new());
    };
    let Some(queue) = serde_json::from_str::<PersistedQueue>(&text).ok() else {
        return (Vec::new(), Vec::new());
    };
    if queue.version != ALIGN_QUEUE_VERSION {
        return (Vec::new(), Vec::new());
    }
    let usable = |item: &AlignWorkItem| item.book_id > 0;
    (
        queue
            .priority
            .iter()
            .filter(|item| usable(item))
            .cloned()
            .collect(),
        queue
            .pending
            .iter()
            .filter(|item| usable(item))
            .cloned()
            .collect(),
    )
}

/// Persist pending work atomically so a kill cannot leave half a queue.
pub fn save_queue(path: &Path, items: &[AlignWorkItem]) -> std::io::Result<()> {
    save_queue_split(path, &[], items)
}

/// Persist the priority and background halves without losing their order.
pub fn save_queue_split(
    path: &Path,
    priority: &[AlignWorkItem],
    background: &[AlignWorkItem],
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&PersistedQueue {
        version: ALIGN_QUEUE_VERSION,
        priority: priority.to_vec(),
        pending: background.to_vec(),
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
                AlignWorkItem::chapter(9, 1),
                AlignWorkItem::chapter(9, 2),
                AlignWorkItem::chapter(9, 0),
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

    fn window(start_minutes: i64) -> AlignWindow {
        AlignWindow {
            start_ms: start_minutes * 60_000,
            duration_ms: 10 * 60_000,
        }
    }

    #[test]
    fn the_playing_books_window_jumps_another_books_queued_window() {
        let mut core = QueueCore::default();
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(10)));
        let playing = AlignWorkItem::window(2, 0, window(400));
        assert!(core.enqueue_playhead(playing.clone()));
        assert_eq!(core.take_next().expect("playing Book"), playing);
    }

    #[test]
    fn a_playhead_window_jumps_background_work() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(1, 5, 0);
        let playhead = AlignWorkItem::window(1, 0, window(120));
        assert!(core.enqueue_priority(playhead.clone()));

        assert_eq!(core.snapshot().priority, 1);
        assert_eq!(core.take_next().expect("first"), playhead);
        // The background chapters are still there, in listening order.
        core.complete_current();
        assert_eq!(core.take_next().expect("background").chapter_index, 0);
    }

    #[test]
    fn windows_are_taken_in_listening_order_and_a_seek_clears_stale_ones() {
        let mut core = QueueCore::default();
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(10)));
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(20)));
        assert_eq!(core.snapshot().priority, 2);
        assert_eq!(
            core.take_next().expect("current").window,
            Some(window(10)),
            "the window covering the listener is not overtaken by the next"
        );
        core.complete_current();

        // A jump back to minute 90 drops the stale minute-20 window.
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(20)));
        assert_eq!(core.clear_windows(1), 1);
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(90)));
        assert_eq!(core.take_next().expect("seek").window, Some(window(90)));
    }

    #[test]
    fn background_work_waits_while_playing_but_a_playhead_window_runs() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(1, 3, 0);
        assert!(!core.has_work(false), "only background work");
        assert_eq!(core.take_next_work(false), None);

        core.enqueue_priority(AlignWorkItem::window(1, 0, window(30)));
        assert!(core.has_work(false));
        assert_eq!(
            core.take_next_work(false).expect("priority").window,
            Some(window(30))
        );
    }

    #[test]
    fn a_pause_requeues_the_window_in_flight_at_the_front() {
        let mut core = QueueCore::default();
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(10)));
        core.enqueue_priority(AlignWorkItem::window(1, 0, window(20)));
        let current = core.take_next_work(false).expect("window");
        assert_eq!(current.window, Some(window(10)));

        assert!(core.pause_and_requeue());
        let state = core.snapshot();
        assert!(state.paused);
        assert!(!state.running);
        assert_eq!(state.pending, 2, "nothing was thrown away");
        assert_eq!(core.snapshot().current_book_id, None);

        // Resuming takes the same window first, then its extension.
        core.set_paused(false);
        assert_eq!(
            core.take_next().expect("same window").window,
            Some(window(10))
        );
    }

    #[test]
    fn a_pause_returns_a_background_chapter_to_the_background_queue() {
        let mut core = QueueCore::default();
        core.enqueue_in_order(2, 3, 0);
        let current = core.take_next_work(true).expect("chapter");
        assert_eq!(current.chapter_index, 0);

        core.pause_and_requeue();
        let state = core.snapshot();
        assert_eq!(state.priority, 0, "a background chapter stays background");
        assert_eq!(state.pending, 3);
        assert!(!core.has_work(false), "it still waits for the player");
        core.set_paused(false);
        assert_eq!(core.take_next_work(true).expect("resumed").chapter_index, 0);
    }

    #[test]
    fn a_window_counts_down_and_reports_aligned_audio() {
        let budget = (10.0 * 60.0 * ALIGN_WINDOW_WALL_RATE).round() as i64 * 1_000;
        let progress = estimate_window_progress(window(0), 0);
        assert_eq!(progress.aligned_ms, 0);
        assert_eq!(progress.eta_ms, budget, "ten minutes at the wall rate");

        let half_at = budget / 2;
        let half = estimate_window_progress(window(0), half_at);
        assert_eq!(
            half.aligned_ms,
            (half_at as f64 / ALIGN_WINDOW_WALL_RATE).round() as i64
        );
        assert_eq!(half.eta_ms, budget - half_at);

        let done = estimate_window_progress(window(0), 99 * 60_000);
        assert_eq!(done.aligned_ms, 10 * 60_000);
        assert_eq!(done.eta_ms, 0);
    }

    #[test]
    fn a_window_in_flight_appears_in_the_queue_state() {
        let mut core = QueueCore::default();
        core.enqueue_priority(AlignWorkItem::window(4, 0, window(60)));
        let item = core.take_next().expect("window");
        core.set_stage(&item, AlignStage::Transcribing);
        let state = core.snapshot();
        let progress = state.window.expect("window progress");
        assert_eq!(progress.start_ms, 60 * 60_000);
        assert_eq!(progress.duration_ms, 10 * 60_000);
        assert!(progress.eta_ms > 0);
        assert_eq!(state.stage.as_deref(), Some("transcribing"));
    }

    #[test]
    fn priority_and_background_survive_a_restart_in_their_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("align").join(QUEUE_FILE);
        let mut core = QueueCore::default();
        core.enqueue_in_order(2, 3, 1);
        let playhead = AlignWorkItem::window(2, 0, window(120));
        core.enqueue_priority(playhead.clone());
        save_queue_split(&path, &core.persist_priority(), &core.persist_background())
            .expect("save split");

        let (priority, background) = load_queue_split(&path);
        assert_eq!(priority, vec![playhead]);
        assert_eq!(background.len(), 3);

        let mut restored = QueueCore::default();
        for item in priority {
            restored.enqueue_priority(item);
        }
        for item in background {
            restored.enqueue(item.book_id, [item.chapter_index]);
        }
        assert_eq!(
            restored.take_next().expect("playhead").window,
            Some(window(120))
        );
    }

    #[test]
    fn an_old_queue_file_without_windows_still_loads() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.json");
        fs::write(
            &path,
            r#"{"version":1,"pending":[{"bookId":3,"chapterIndex":2}]}"#,
        )
        .expect("old queue");
        let (priority, background) = load_queue_split(&path);
        assert!(priority.is_empty());
        assert_eq!(background, vec![AlignWorkItem::chapter(3, 2)]);
    }
}
