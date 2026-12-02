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
//!
//! A job that fails is not the same as a job that is finished. A decode error
//! or a match that found nothing may pass on another attempt, so the job stays
//! owed with a bounded retry record ([`retry`]); a job the policy gives up on
//! becomes a reported hole rather than a silent one. Both survive a restart.

use std::collections::VecDeque;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::align::{ALIGN_WINDOW_WALL_RATE, AlignWindow};

mod retry;
mod store;
pub use retry::{ALIGN_RETRY_BACKOFF_MS, ALIGN_RETRY_LIMIT, AlignRetry, NextAttempt};
pub use store::{RestoredQueue, load_queue, queue_path, save_queue, save_queue_split};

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
    /// Present while this job is owed after a failure. The record travels with
    /// the job through `queue.json`, so a restart continues the same policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<AlignRetry>,
}

impl AlignWorkItem {
    pub fn chapter(book_id: i64, chapter_index: usize) -> Self {
        Self {
            book_id,
            chapter_index,
            window: None,
            retry: None,
        }
    }

    pub fn window(book_id: i64, chapter_index: usize, window: AlignWindow) -> Self {
        Self {
            book_id,
            chapter_index,
            window: Some(window),
            retry: None,
        }
    }

    /// Identity is the audio to align, never the retry bookkeeping.
    ///
    /// A playhead tick queues the same window again while it waits for a
    /// retry; comparing the whole value would let the second copy in and pay
    /// for the work twice.
    pub fn is_same_work(&self, other: &Self) -> bool {
        self.book_id == other.book_id
            && self.chapter_index == other.chapter_index
            && self.window == other.window
    }
}

/// One hole the map has, shown by the Flip so a Book cannot read as complete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignOwed {
    pub book_id: i64,
    pub chapter_index: usize,
    pub window: Option<AlignWindow>,
    /// Attempts already paid for.
    pub attempts: u32,
    /// Milliseconds until the next attempt; 0 when it is due now or given up.
    pub due_in_ms: i64,
    /// The failure that put the job back.
    pub code: String,
    /// True once the policy stopped trying: this is a hole, not a pending job.
    pub exhausted: bool,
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
    /// Jobs the queue owes: retrying now, or given up on and still a hole.
    pub owed: Vec<AlignOwed>,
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

/// A completed window that already covers most of `candidate`, if any.
///
/// A playhead window is derived from the player's position, so the same place
/// can ask for different bounds: the artifact holds `2672..602672`, a relaunch
/// at the very start derives `0..600000`, and only an exact-bounds lookup would
/// see them as the same ten minutes and encode them twice. Overlap of at least
/// half of the shorter window is treated as the same audio, and the completed
/// window is returned so the caller can reuse its bounds (or skip the work).
///
/// A small overlap is deliberately not enough: a seek near the end of completed
/// audio is better served by extending the map from its end than by pulling the
/// queued region back to audio that is already done. The furthest end wins when
/// a candidate spans more than one completed window, so the caller's cursor
/// moves past all of them.
pub fn covered_window(candidate: AlignWindow, completed: &[AlignWindow]) -> Option<AlignWindow> {
    let candidate_len = candidate.duration_ms.max(0);
    let mut best: Option<AlignWindow> = None;
    for window in completed {
        let overlap = candidate
            .end_ms()
            .min(window.end_ms())
            .saturating_sub(candidate.start_ms.max(window.start_ms));
        let shorter = window.duration_ms.max(0).min(candidate_len);
        if shorter <= 0 || overlap <= 0 || overlap.saturating_mul(2) < shorter {
            continue;
        }
        if best.is_none_or(|best| window.end_ms() > best.end_ms()) {
            best = Some(*window);
        }
    }
    best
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
    /// Jobs the policy gave up on. They are not work: a hole the Flip must be
    /// able to report, per Book, until the listener asks for it again.
    gaps: Vec<AlignWorkItem>,
    /// Wall-clock milliseconds for the retry backoff. The shell sets it from
    /// the device clock before it asks for work; a host test sets it by hand.
    now_ms: i64,
}

impl QueueCore {
    /// Point the retry policy at the wall clock.
    pub fn set_now_ms(&mut self, now_ms: i64) {
        self.now_ms = now_ms;
    }

    /// Whether a job is due. Work that never failed is always due.
    fn is_due(item: &AlignWorkItem, now_ms: i64) -> bool {
        item.retry.as_ref().is_none_or(|retry| retry.is_due(now_ms))
    }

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
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.is_same_work(&item))
            || self
                .priority
                .iter()
                .any(|queued| queued.is_same_work(&item))
            || self.pending.iter().any(|queued| queued.is_same_work(&item))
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
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.is_same_work(&item))
        {
            return false;
        }
        self.pending.retain(|queued| !queued.is_same_work(&item));
        if self
            .priority
            .iter()
            .any(|queued| queued.is_same_work(&item))
        {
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
    /// window is left to finish because its work is already paid for. A window
    /// that already failed stays: the hole is owed wherever the listener went,
    /// and dropping it here is how it vanished before.
    pub fn clear_windows(&mut self, book_id: i64) -> usize {
        let before = self.priority.len() + self.pending.len();
        let stale = |item: &AlignWorkItem| {
            item.book_id == book_id && item.window.is_some() && item.retry.is_none()
        };
        self.priority.retain(|item| !stale(item));
        self.pending.retain(|item| !stale(item));
        before - (self.priority.len() + self.pending.len())
    }

    /// Append a whole book in listening order.
    pub fn enqueue_in_order(&mut self, book_id: i64, chapter_count: usize, anchor: usize) -> usize {
        self.enqueue(book_id, listening_order(chapter_count, anchor))
    }

    /// Drop this book's pending work. A running item finishes normally.
    ///
    /// The reported holes stay: they are a fact about the Book, not pending
    /// work, and only [`Self::forget_book`] or [`Self::reopen_gaps`] should
    /// change them.
    pub fn remove_book(&mut self, book_id: i64) -> bool {
        let before = self.priority.len() + self.pending.len();
        self.priority.retain(|item| item.book_id != book_id);
        self.pending.retain(|item| item.book_id != book_id);
        before != self.priority.len() + self.pending.len()
    }

    /// Drop a Book's holes as well as its pending work, for an unpair.
    pub fn forget_book(&mut self, book_id: i64) {
        self.remove_book(book_id);
        self.gaps.retain(|item| item.book_id != book_id);
    }

    /// Drop whole-book jobs left by a queue file from before windowing.
    ///
    /// The windowed Book's owed work is left alone; only the impossible job is
    /// stale.
    pub fn clear_chapters(&mut self, book_id: i64) -> usize {
        let before = self.priority.len() + self.pending.len();
        let whole_book = |item: &AlignWorkItem| item.book_id == book_id && item.window.is_none();
        self.priority.retain(|item| !whole_book(item));
        self.pending.retain(|item| !whole_book(item));
        before - (self.priority.len() + self.pending.len())
    }

    /// Re-arm the holes the policy gave up on, because the listener asked.
    ///
    /// This is the one path that resets the attempt count: an explicit "Try
    /// again" is a decision, not the automatic loop the cap exists to stop.
    /// The reopened job keeps a retry record with no failure code, so it reads
    /// as owed (and survives a seek) while its first attempt starts a fresh
    /// policy. A window goes back to the priority rank (a windowed Book is
    /// listened to); a chapter goes back to the background queue.
    pub fn reopen_gaps(&mut self, book_id: i64) -> usize {
        let mut reopened = 0;
        let mut kept = Vec::with_capacity(self.gaps.len());
        for mut item in std::mem::take(&mut self.gaps) {
            if item.book_id != book_id {
                kept.push(item);
                continue;
            }
            item.retry = Some(AlignRetry {
                attempts: 0,
                due_at_ms: self.now_ms,
                code: String::new(),
            });
            let known = self
                .current
                .as_ref()
                .is_some_and(|current| current.is_same_work(&item))
                || self
                    .priority
                    .iter()
                    .any(|queued| queued.is_same_work(&item))
                || self.pending.iter().any(|queued| queued.is_same_work(&item));
            if known {
                continue;
            }
            if item.window.is_some() {
                self.priority.push_back(item);
            } else {
                self.pending.push_back(item);
            }
            reopened += 1;
        }
        self.gaps = kept;
        if reopened > 0 {
            self.stopped = false;
            self.waiting = false;
            self.error = None;
        }
        reopened
    }

    /// Put a hole back from a queue file, without adding it as work.
    pub fn restore_gap(&mut self, item: AlignWorkItem) {
        if item.book_id > 0 {
            self.gaps.push(item);
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if !paused {
            self.waiting = false;
        }
    }

    /// Stop the queue and keep completed chapters. The shell cancels the
    /// chapter in flight; the next enqueue starts again from the artifact.
    ///
    /// Owed jobs become reported holes rather than disappearing: stopping the
    /// worker does not align a window, so the map still has the gap.
    pub fn stop(&mut self) {
        let owed: Vec<AlignWorkItem> = self
            .priority
            .drain(..)
            .chain(self.pending.drain(..))
            .filter(|item| item.retry.is_some())
            .collect();
        self.gaps.extend(owed);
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

    /// Clear an explicit stop because the person asked for the work again.
    ///
    /// Playing a Book is that request: the Flip says a stopped queue starts
    /// with playback. The work itself is queued separately, so a book whose
    /// playhead is already covered clears the stop without adding a job.
    pub fn resume(&mut self) {
        self.stopped = false;
        self.waiting = false;
        self.error = None;
    }

    /// Whether work exists now. Background work waits while the player runs.
    ///
    /// A job waiting out its retry backoff is not work yet. Reporting it as
    /// work would keep the worker (and the foreground service) awake on a
    /// timer for a window that is not due.
    pub fn has_work(&self, allow_background: bool) -> bool {
        !self.paused
            && !self.stopped
            && !self.running
            && self.current.is_none()
            && (self
                .priority
                .iter()
                .any(|item| Self::is_due(item, self.now_ms))
                || (allow_background
                    && self
                        .pending
                        .iter()
                        .any(|item| Self::is_due(item, self.now_ms))))
    }

    pub fn can_start(&self) -> bool {
        self.has_work(true)
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting
    }

    pub fn peek(&self) -> Option<AlignWorkItem> {
        self.priority
            .iter()
            .find(|item| Self::is_due(item, self.now_ms))
            .or_else(|| {
                self.pending
                    .iter()
                    .find(|item| Self::is_due(item, self.now_ms))
            })
            .cloned()
    }

    pub fn take_next(&mut self) -> Option<AlignWorkItem> {
        self.take_next_work(true)
    }

    /// Take a priority item first, then background work when allowed.
    ///
    /// The first *due* item is taken, so a failed window waiting out its
    /// backoff never blocks the next window behind it.
    pub fn take_next_work(&mut self, allow_background: bool) -> Option<AlignWorkItem> {
        if !self.has_work(allow_background) {
            return None;
        }
        let (item, priority) = match self
            .priority
            .iter()
            .position(|item| Self::is_due(item, self.now_ms))
        {
            Some(index) => (self.priority.remove(index)?, true),
            None => (
                self.pending
                    .iter()
                    .position(|item| Self::is_due(item, self.now_ms))
                    .and_then(|index| self.pending.remove(index))?,
                false,
            ),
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
    ///
    /// A completed window also closes any hole recorded for the same audio: a
    /// later seek may have queued it again, and a map that now covers it must
    /// not keep claiming it is missing.
    pub fn complete_current(&mut self) {
        if let Some(item) = self.current.take() {
            self.completed += 1;
            self.gaps.retain(|gap| !gap.is_same_work(&item));
        }
        self.finish_in_flight();
    }

    /// Abandon the item in flight after a stop or a crash.
    ///
    /// An owed job is kept as a hole: its retry was interrupted, not answered,
    /// and the Flip must not forget that it exists.
    pub fn cancel_current(&mut self) {
        if let Some(item) = self.current.take()
            && item.retry.is_some()
        {
            self.gaps.push(item);
        }
        self.finish_in_flight();
    }

    /// Record a failure that may pass and keep the job owed.
    ///
    /// The job goes back to the front of its own rank with a bounded retry
    /// record; the cap and the identical-failure rule live in [`retry`]. When
    /// the policy gives up, the job becomes a reported hole instead.
    pub fn fail_current(&mut self, code: impl Into<String>) {
        let code = code.into();
        let Some(mut item) = self.current.take() else {
            self.finish_in_flight();
            return;
        };
        match retry::next_attempt(item.retry.as_ref(), &code, self.now_ms) {
            NextAttempt::Retry(retry) => {
                item.retry = Some(retry);
                if self.current_priority {
                    self.priority.push_front(item);
                } else {
                    self.pending.push_front(item);
                }
            }
            NextAttempt::GiveUp => self.give_up(item, &code),
        }
        self.finish_in_flight();
        self.error = Some(code);
    }

    /// Record a failure that will not pass, such as a pairing mismatch.
    ///
    /// Different from [`Self::fail_current`]: a verdict must stay terminal
    /// instead of buying the same answer three times.
    pub fn abandon_current(&mut self, code: impl Into<String>) {
        if self.current.take().is_some() {
            self.failed += 1;
        }
        self.finish_in_flight();
        self.error = Some(code.into());
    }

    /// Turn a job the policy gave up on into a reported hole.
    fn give_up(&mut self, mut item: AlignWorkItem, code: &str) {
        let attempts = item
            .retry
            .as_ref()
            .map_or(1, |retry| retry.attempts.saturating_add(1));
        item.retry = Some(AlignRetry {
            attempts,
            due_at_ms: 0,
            code: code.to_owned(),
        });
        self.failed += 1;
        self.gaps.push(item);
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
        self.snapshot_at(self.now_ms)
    }

    /// The queue state as of `now_ms`, which keeps the retry countdown live
    /// even when nothing else about the queue has changed.
    pub fn snapshot_at(&self, now_ms: i64) -> AlignQueueState {
        let window = self.current.as_ref().and_then(|item| {
            item.window.map(|window| {
                let elapsed = self
                    .item_started_at
                    .map(|started| started.elapsed().as_millis() as i64)
                    .unwrap_or(0);
                estimate_window_progress(window, elapsed)
            })
        });
        let owed = self
            .current
            .iter()
            .chain(self.priority.iter())
            .chain(self.pending.iter())
            .filter_map(|item| owed_entry(item, now_ms, false))
            .chain(
                self.gaps
                    .iter()
                    .filter_map(|item| owed_entry(item, now_ms, true)),
            )
            .collect();
        AlignQueueState {
            running: self.running,
            paused: self.paused,
            stopped: self.stopped,
            pending: self.priority.len() + self.pending.len(),
            priority: self.priority.len(),
            completed: self.completed,
            failed: self.failed,
            owed,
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

    /// The reported holes, for the persistence split.
    pub fn persist_gaps(&self) -> Vec<AlignWorkItem> {
        self.gaps.to_vec()
    }
}

/// One owed job as the Flip sees it.
fn owed_entry(item: &AlignWorkItem, now_ms: i64, exhausted: bool) -> Option<AlignOwed> {
    let retry = item.retry.as_ref()?;
    Some(AlignOwed {
        book_id: item.book_id,
        chapter_index: item.chapter_index,
        window: item.window,
        attempts: retry.attempts,
        due_in_ms: if exhausted {
            0
        } else {
            retry.due_at_ms.saturating_sub(now_ms).max(0)
        },
        code: retry.code.clone(),
        exhausted,
    })
}

#[cfg(test)]
mod tests;
