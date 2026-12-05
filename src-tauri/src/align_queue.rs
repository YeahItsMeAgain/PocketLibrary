//! One alignment worker and its events.
//!
//! The order and restart contract live in `pocketlibrary_core::align_queue`.
//! This module owns the single worker, the playback pause, the model download
//! and `align://queue` / `align://progress`. Completed chapters are written to
//! the artifact before the next one starts, so `stop` or a kill keeps them.

mod emitter;
#[cfg(test)]
mod tests;
mod worker;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use pocketlibrary_core::align::{
    ALIGN_WINDOW_AHEAD_MS, ALIGN_WINDOW_MS, AlignWindow, AlignmentSource, extension_cursor,
    first_window_at, window_at,
};
use pocketlibrary_core::align_cache::{AlignmentArtifact, ChapterAlignment};
use pocketlibrary_core::align_queue::AlignWorkItem;
use pocketlibrary_core::align_queue::{
    self, AlignProgress, AlignQueueState, AlignStage, QueueCore,
};

use crate::align_assets::{self, AlignModelStatus};
use crate::align_service::AlignService;
use crate::audio::{PlaybackBridge, PlaybackStatus};

use emitter::queue_facts;
use worker::{ALIGNMENT_SHIPPED, now_ms, run_worker};

pub const QUEUE_EVENT: &str = "align://queue";
pub const PROGRESS_EVENT: &str = "align://progress";

/// How long a window's countdown may be unseen before the chip is refreshed.
///
/// The queue snapshot carries clock-derived fields (`alignedMs`, `etaMs` and a
/// retry's `dueInMs`) that change every second. Emitting for those is what
/// re-rendered the reader on every player tick; the countdown is a minutes
/// scale estimate, so two seconds is plenty and the fields are compared apart
/// from the facts.
const QUEUE_HEARTBEAT: Duration = Duration::from_secs(2);

/// The chip and Settings see both halves together.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignStatus {
    pub queue: AlignQueueState,
    pub model: AlignModelStatus,
}

pub struct AlignQueue {
    core: Mutex<QueueCore>,
    app_data_dir: PathBuf,
    app: AppHandle,
    worker_running: AtomicBool,
    cancel: AtomicBool,
    progress: AtomicU64,
    user_paused: AtomicBool,
    model: Mutex<AlignModelStatus>,
    /// The end of the last window queued for a Book, so the next one starts
    /// where the map ends instead of sliding with every playhead tick.
    window_cursor: Mutex<HashMap<i64, i64>>,
    /// The start of the earliest queued window, so a jump behind it is a seek
    /// rather than "still inside the queued region".
    window_floor: Mutex<HashMap<i64, i64>>,
    /// Keep the once-a-second player tick from hitting SQLite and the EPUB.
    last_playhead_check: Mutex<Option<Instant>>,
    /// The latest native report, copied on the JNI thread.
    ///
    /// The service calls `on_playback` on its main thread every second.
    /// Anything slow there stalls the player and the WebView's commands, so
    /// the report is mirrored into these atomics and the decision runs on the
    /// blocking pool where SQLite and the EPUB already belong.
    playback_status: AtomicU8,
    playhead_book: AtomicI64,
    playhead_ms: AtomicI64,
    /// One playback decision task at a time; a report that arrives while it
    /// runs only sets `decision_again` and the task picks up the newer state.
    decision_running: AtomicBool,
    decision_again: AtomicBool,
    /// What was last put on the wire, so a tick that changes nothing is not an
    /// event and the reader is not re-rendered for it.
    last_emitted: Mutex<Option<(Instant, AlignStatus)>>,
}

impl AlignQueue {
    pub fn new(app_data_dir: PathBuf, app: AppHandle) -> Self {
        let mut core = QueueCore::default();
        let restored = align_queue::load_queue(&align_queue::queue_path(&app_data_dir));
        for item in restored.priority {
            core.enqueue_priority(item);
        }
        for item in restored.background {
            core.enqueue_item(item);
        }
        for item in restored.gaps {
            core.restore_gap(item);
        }
        let model = align_assets::model_status(&app_data_dir);
        Self {
            core: Mutex::new(core),
            app_data_dir,
            app,
            worker_running: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            progress: AtomicU64::new(0),
            user_paused: AtomicBool::new(false),
            model: Mutex::new(model),
            window_cursor: Mutex::new(HashMap::new()),
            window_floor: Mutex::new(HashMap::new()),
            last_playhead_check: Mutex::new(None),
            playback_status: AtomicU8::new(PlaybackStatus::Idle.code()),
            playhead_book: AtomicI64::new(0),
            playhead_ms: AtomicI64::new(0),
            decision_running: AtomicBool::new(false),
            decision_again: AtomicBool::new(false),
            last_emitted: Mutex::new(None),
        }
    }

    pub fn snapshot(&self) -> AlignQueueState {
        match self.core.lock() {
            Ok(core) => core.snapshot_at(now_ms()),
            Err(_) => AlignQueueState {
                running: false,
                paused: true,
                stopped: true,
                pending: 0,
                priority: 0,
                completed: 0,
                failed: 0,
                owed: Vec::new(),
                current_book_id: None,
                current_chapter: None,
                stage: None,
                window: None,
                error: Some("The alignment queue lock is poisoned.".to_owned()),
            },
        }
    }

    pub fn status(&self) -> AlignStatus {
        let mut model = match self.model.lock() {
            Ok(model) => model.clone(),
            Err(_) => AlignModelStatus::missing(),
        };
        if align_assets::model_paths(&self.app_data_dir).is_some() {
            model = AlignModelStatus::ready();
        } else if model.state == "downloading" {
            // The download reports bytes into an atomic on every chunk; the
            // status field alone would freeze the percentage between stages.
            model.received_bytes = self.progress.load(Ordering::SeqCst);
        }
        AlignStatus {
            queue: self.snapshot(),
            model,
        }
    }

    /// Whether the one worker is between `kick` and its final cleanup.
    ///
    /// The foreground service follows this, not the WebView: a job is in
    /// flight exactly while the worker is, which is what the wake lock is for.
    pub fn worker_active(&self) -> bool {
        self.worker_running.load(Ordering::SeqCst)
    }

    /// Queue a paired Book at the chapter being listened to.
    ///
    /// A hole the policy gave up on stays until [`Self::retry_book`].
    pub fn enqueue_book(&self, book_id: i64) {
        self.enqueue_book_with(book_id, false);
    }

    /// The Flip's Try again: queue the Book and re-arm its reported holes.
    pub fn retry_book(&self, book_id: i64) {
        self.enqueue_book_with(book_id, true);
    }

    fn enqueue_book_with(&self, book_id: i64, retry_gaps: bool) {
        let Some(source) = self
            .app
            .state::<pocketlibrary_core::Api>()
            .alignment_source(book_id)
            .ok()
            .flatten()
        else {
            return;
        };
        let units = source.units();
        if units.is_empty() {
            return;
        }
        if source.needs_windows() {
            self.cancel.store(false, Ordering::SeqCst);
            // A queue file written before windowing may still hold the whole
            // book as one job; drop it for this Book before queuing the window.
            if let Ok(mut core) = self.core.lock() {
                core.clear_chapters(book_id);
            }
            let total = source
                .duration_ms
                .unwrap_or_else(|| units.iter().map(|unit| unit.duration_ms).sum());
            let position = self.playhead_position(book_id, total);
            let Some(unit) = source.unit_at(position) else {
                return;
            };
            self.enqueue_playhead_window(book_id, &source, &unit, None, true);
            // Re-armed after the playhead window, which replaces stale ones.
            let reopened = match self.core.lock() {
                Ok(mut core) if retry_gaps => core.reopen_gaps(book_id),
                _ => 0,
            };
            if reopened > 0 {
                self.persist();
                self.emit_queue();
                self.kick();
            }
            return;
        }
        let anchor = self.anchor_chapter(book_id, &source, units.len());
        self.cancel.store(false, Ordering::SeqCst);
        let added = match self.core.lock() {
            Ok(mut core) => {
                if retry_gaps {
                    core.reopen_gaps(book_id);
                }
                core.enqueue_in_order(book_id, units.len(), anchor)
            }
            Err(_) => 0,
        };
        if added > 0 {
            eprintln!(
                "pocketlibrary align: queued book {book_id} at chapter {anchor} ({} chapters)",
                units.len()
            );
            self.persist();
            self.emit_queue();
        }
        self.kick();
    }

    /// The listener's position, from the player first and the saved Position
    /// second. It is a place in the whole narration, like every other Position.
    fn playhead_position(&self, book_id: i64, total_ms: i64) -> i64 {
        let playback = self.app.state::<PlaybackBridge>().snapshot();
        if playback.book_id == Some(book_id) && playback.position_ms > 0 {
            return playback.position_ms.max(0);
        }
        self.app
            .state::<pocketlibrary_core::Api>()
            .reading_state(book_id)
            .ok()
            .map(|state| (state.progress.clamp(0.0, 1.0) * total_ms.max(1) as f64) as i64)
            .filter(|position| *position > 0)
            .unwrap_or(0)
    }

    /// The window the map already completed around `position`, if any.
    ///
    /// The queue's cursor is process memory, so a relaunch (or a Stop) forgets
    /// which audio is done; the artifact is the durable record. Asking it
    /// before deriving a playhead window is what keeps a listener from paying
    /// for the same ten minutes twice.
    fn completed_window(&self, book_id: i64, position: i64) -> Option<AlignWindow> {
        // The service caches the parsed text and the artifact read per Book,
        // so this is a lookup rather than another EPUB parse (see
        // `AlignService::completed_window`).
        self.app
            .state::<AlignService>()
            .completed_window(&self.app, book_id, position)
            .ok()
            .flatten()
    }

    /// The completed window that mostly covers `candidate`, if any.
    fn covering_window(&self, book_id: i64, candidate: AlignWindow) -> Option<AlignWindow> {
        self.app
            .state::<AlignService>()
            .covering_window(&self.app, book_id, candidate)
            .ok()
            .flatten()
    }

    /// The audio region the queue already covers for this Book: earliest
    /// queued start and latest queued end.
    fn queued_region(&self, book_id: i64) -> (Option<i64>, Option<i64>) {
        let cursor = self
            .window_cursor
            .lock()
            .ok()
            .and_then(|cursor| cursor.get(&book_id).copied());
        let floor = self
            .window_floor
            .lock()
            .ok()
            .and_then(|floor| floor.get(&book_id).copied());
        (cursor, floor)
    }

    /// Mark `window` as covered, and the playhead's own start as inside the
    /// region.
    ///
    /// The region normally starts at the completed window; a candidate that
    /// begins a little before it (32 s of front matter) would otherwise read
    /// as a jump out of the region on every tick and derive the same covered
    /// window again.
    fn seed_region(&self, book_id: i64, window: AlignWindow, from_ms: i64) {
        self.seed_cursor(book_id, window);
        if let Ok(mut floor) = self.window_floor.lock() {
            floor
                .entry(book_id)
                .and_modify(|start| *start = (*start).min(from_ms))
                .or_insert(from_ms);
        }
    }

    /// Treat a completed window as part of the region already queued, so the
    /// next window starts at the map's edge instead of sliding back with the
    /// playhead.
    fn seed_cursor(&self, book_id: i64, window: AlignWindow) {
        if let Ok(mut cursor) = self.window_cursor.lock() {
            cursor
                .entry(book_id)
                .and_modify(|end| *end = (*end).max(window.end_ms()))
                .or_insert(window.end_ms());
        }
        if let Ok(mut floor) = self.window_floor.lock() {
            floor
                .entry(book_id)
                .and_modify(|start| *start = (*start).min(window.start_ms))
                .or_insert(window.start_ms);
        }
    }

    /// Queue one bounded window at `start`, or at the playhead when `None`.
    ///
    /// `replace` drops windows queued for an older position; an extension
    /// leaves the window that covers the listener ahead of the new one.
    fn enqueue_playhead_window(
        &self,
        book_id: i64,
        source: &AlignmentSource,
        unit: &pocketlibrary_core::align::AlignmentChapterSource,
        start_ms: Option<i64>,
        replace: bool,
    ) {
        let (candidate, from_ms) = match start_ms {
            Some(start) => {
                let start = start.max(unit.start_ms);
                let end = unit
                    .start_ms
                    .saturating_add(unit.duration_ms)
                    .min(start.saturating_add(ALIGN_WINDOW_MS));
                (
                    AlignWindow {
                        start_ms: start,
                        duration_ms: end.saturating_sub(start),
                    },
                    start,
                )
            }
            None => {
                let position =
                    self.playhead_position(book_id, source.duration_ms.unwrap_or(unit.duration_ms));
                let mapped = self.completed_window(book_id, position).is_some();
                let window = first_window_at(unit.start_ms, unit.duration_ms, position, mapped);
                (window, position)
            }
        };
        if candidate.duration_ms <= 0 {
            return;
        }
        // The map may already hold this audio under different bounds: a relaunch
        // at the start derives 0..600000 where the artifact recorded
        // 2672..602672, so an exact-bounds lookup misses and the same ten
        // minutes are encoded twice. Position first (a relaunch in the middle of
        // done audio), then overlap (a candidate that starts just before it).
        if let Some(done) = self
            .completed_window(book_id, from_ms)
            .or_else(|| self.covering_window(book_id, candidate))
        {
            self.absorb_covered(book_id, done, candidate.start_ms, replace);
            return;
        }
        self.queue_window(book_id, unit.index, candidate, replace);
    }

    /// Treat `done` as already covering this playhead and queue nothing.
    ///
    /// The map has the audio, so there is no work to do. A seek replaces the
    /// stale playhead windows it left behind, and the in-memory region then
    /// starts where the listener is so the next tick extends from the map's
    /// edge instead of deriving the same covered window again.
    fn absorb_covered(&self, book_id: i64, done: AlignWindow, from_ms: i64, replace: bool) {
        if replace && let Ok(mut core) = self.core.lock() {
            core.clear_windows(book_id);
        }
        self.seed_region(book_id, done, from_ms);
        // The Book asked for work; this playhead simply needs none. An explicit
        // stop or pause does not outlive that request, which is what the Flip
        // promises, and the cancel goes with it so a kicked worker can take the
        // work that follows.
        self.cancel.store(false, Ordering::SeqCst);
        if let Ok(mut core) = self.core.lock() {
            core.resume();
        }
        crate::log_diag(
            &self.app,
            pocketlibrary_core::diagnostics::Level::Info,
            "align.covered",
            &format!(
                "book {book_id} playhead {from_ms} window {}..{} already aligned; queued nothing",
                done.start_ms,
                done.end_ms()
            ),
        );
        self.persist();
        self.emit_queue();
    }

    fn queue_window(&self, book_id: i64, unit_index: usize, window: AlignWindow, replace: bool) {
        // A Stop set the flag, and the worker checks it before it takes
        // anything: queuing a playhead window is the person asking for work
        // again, so the flag belongs to the stop it came from, not to this.
        self.cancel.store(false, Ordering::SeqCst);
        let item = AlignWorkItem::window(book_id, unit_index, window);
        let queued = match self.core.lock() {
            Ok(mut core) => {
                if replace {
                    core.clear_windows(book_id);
                }
                let queued = if replace {
                    core.enqueue_playhead(item)
                } else {
                    core.enqueue_priority(item)
                };
                core.set_paused(self.user_paused.load(Ordering::SeqCst));
                queued
            }
            Err(_) => false,
        };
        if let Ok(mut cursor) = self.window_cursor.lock() {
            cursor.insert(book_id, window.end_ms());
        }
        if let Ok(mut floor) = self.window_floor.lock() {
            floor
                .entry(book_id)
                .and_modify(|start| {
                    if replace {
                        *start = window.start_ms;
                    }
                })
                .or_insert(window.start_ms);
        }
        eprintln!(
            "pocketlibrary align: queued book {book_id} window {}..{} ms (priority={queued})",
            window.start_ms,
            window.end_ms()
        );
        self.persist();
        self.emit_queue();
        self.kick();
    }

    /// Keep the map at the playhead: add the window that covers it, or extend
    /// when it nears the end of what is queued. Background chapters stay behind.
    fn ensure_playhead(&self) {
        let Some((book_id, position)) = self.playhead() else {
            return;
        };
        let Ok(Some(source)) = self
            .app
            .state::<pocketlibrary_core::Api>()
            .alignment_source(book_id)
        else {
            return;
        };
        if !source.needs_windows() {
            return;
        }
        // The window belongs to the chapter the voice is in, not the first one.
        let Some(unit) = source.unit_at(position) else {
            return;
        };
        // The artifact is the durable record of what is done; the cursor is
        // process memory, so a relaunch or a Stop forgets it. Reading the map
        // costs an EPUB parse, so ask it only when the in-memory region cannot
        // answer: a fresh process, or a playhead that left the region.
        let (mut cursor, mut floor) = self.queued_region(book_id);
        let outside = match (cursor, floor) {
            (Some(cursor), Some(floor)) => position < floor || position >= cursor,
            _ => true,
        };
        if outside {
            if let Some(done) = self.completed_window(book_id, position) {
                self.seed_cursor(book_id, done);
                (cursor, floor) = self.queued_region(book_id);
            }
        }
        let (start, replace) = match (cursor, floor) {
            (Some(cursor), Some(floor)) if position < floor || position >= cursor => {
                // The listener jumped out of the queued region.
                (
                    window_at(unit.start_ms, unit.duration_ms, position, ALIGN_WINDOW_MS).start_ms,
                    true,
                )
            }
            (Some(cursor), _) => {
                // Never extend more than half a short window early; a 20-second
                // unit must not queue window after window from its first tick.
                let ahead = ALIGN_WINDOW_AHEAD_MS.min(unit.duration_ms / 2).max(1_000);
                if position + ahead < cursor {
                    return; // comfortably inside the queued window
                }
                (cursor, false) // extend contiguously
            }
            _ => (
                window_at(unit.start_ms, unit.duration_ms, position, ALIGN_WINDOW_MS).start_ms,
                true,
            ),
        };
        self.enqueue_playhead_window(book_id, &source, &unit, Some(start), replace);
    }

    /// The player ticks once a second; the database and EPUB only need a
    /// decision when the status changes or a few seconds have passed.
    fn ensure_playhead_soon(&self) {
        let now = Instant::now();
        if let Ok(mut last) = self.last_playhead_check.lock() {
            if last.is_some_and(|at| now.duration_since(at) < Duration::from_secs(5)) {
                return;
            }
            *last = Some(now);
        }
        self.ensure_playhead();
    }

    /// Queue every paired Book. A scan calls this after auto-pairing, so a
    /// narration that joined its EPUB without the Flip still starts aligning.
    pub fn enqueue_paired(&self, api: &pocketlibrary_core::Api) {
        let Ok(books) = api.list_books() else {
            return;
        };
        for book in books {
            if api
                .narration(book.id)
                .ok()
                .flatten()
                .is_some_and(|narration| !narration.missing)
            {
                // A windowed Book is queued at the playhead when it is played;
                // there is no whole-book background pass to start from a scan.
                if api
                    .alignment_source(book.id)
                    .ok()
                    .flatten()
                    .is_some_and(|source| source.needs_windows())
                {
                    continue;
                }
                self.enqueue_book(book.id);
            }
        }
    }

    /// The current chapter comes from the player, then the saved Position.
    fn anchor_chapter(
        &self,
        book_id: i64,
        source: &pocketlibrary_core::align::AlignmentSource,
        count: usize,
    ) -> usize {
        let playback = self.app.state::<PlaybackBridge>().snapshot();
        let total = source
            .duration_ms
            .unwrap_or_else(|| source.units().iter().map(|unit| unit.duration_ms).sum())
            .max(1);
        let position = if playback.book_id == Some(book_id) && playback.position_ms > 0 {
            Some(playback.position_ms)
        } else {
            self.app
                .state::<pocketlibrary_core::Api>()
                .reading_state(book_id)
                .ok()
                .map(|state| (state.progress.clamp(0.0, 1.0) * total as f64) as i64)
                .filter(|position| *position > 0)
        };
        let position = position.unwrap_or(0);
        source
            .units()
            .iter()
            .position(|unit| {
                position >= unit.start_ms && position < unit.start_ms + unit.duration_ms.max(1)
            })
            .unwrap_or(0)
            .min(count.saturating_sub(1))
    }

    /// Pause or resume the queue.
    ///
    /// A pause has to stop the computation: the foreground service stops with
    /// it (ADR 0012), so the notification would otherwise disappear while the
    /// aligner kept burning battery behind it. The window in flight goes back
    /// at the front of the queue, so Resume continues that window rather than
    /// starting the chapter again. Completed chapters are already on disk.
    pub fn set_paused(&self, paused: bool) {
        self.user_paused.store(paused, Ordering::SeqCst);
        if paused {
            self.cancel.store(true, Ordering::SeqCst);
            if let Ok(mut core) = self.core.lock() {
                core.pause_and_requeue();
            }
        } else {
            // A resume is the person asking for the work again, so the pause's
            // cancel belongs to the pause. Leaving it set made every `kick`
            // below start a worker that broke before taking anything, and
            // `worker_done` kicked again: a spin that never did the work and
            // never stopped, which on a phone is playback stutter and heat.
            self.cancel.store(false, Ordering::SeqCst);
            if let Ok(mut core) = self.core.lock() {
                core.set_paused(false);
            }
        }
        self.persist();
        self.emit_queue();
        if !paused {
            self.kick();
        }
    }

    /// Stop the queue and keep every completed chapter. The worker cancels the
    /// chapter in flight; the artifact is untouched.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut core) = self.core.lock() {
            core.stop();
        }
        if let Ok(mut cursor) = self.window_cursor.lock() {
            cursor.clear();
        }
        if let Ok(mut floor) = self.window_floor.lock() {
            floor.clear();
        }
        self.persist();
        self.emit_queue();
    }

    /// The book and position of the latest native report, without a lock.
    fn playhead(&self) -> Option<(i64, i64)> {
        let book_id = self.playhead_book.load(Ordering::SeqCst);
        (book_id > 0).then(|| (book_id, self.playhead_ms.load(Ordering::SeqCst).max(0)))
    }

    /// The player moved. A playing listener still gets the playhead window
    /// aligned; only background chapters wait for a pause.
    ///
    /// Called on the media service's main thread, so it only copies the report
    /// and schedules the decision; see [`Self::decide_playback`].
    pub fn on_playback(&self, state: &crate::audio::PlaybackState) {
        self.playback_status
            .store(state.status.code(), Ordering::SeqCst);
        self.playhead_book
            .store(state.book_id.unwrap_or(0), Ordering::SeqCst);
        self.playhead_ms
            .store(state.position_ms.max(0), Ordering::SeqCst);
        self.schedule_playback_decision();
    }

    /// Run one decision on the blocking pool, deduplicated.
    ///
    /// A tick that arrives while a decision runs does not start a second one;
    /// it only asks the running task to look again, so two windows can never
    /// be queued from two threads for the same report.
    fn schedule_playback_decision(&self) {
        if self.decision_running.swap(true, Ordering::SeqCst) {
            self.decision_again.store(true, Ordering::SeqCst);
            return;
        }
        let app = self.app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let queue = app.state::<AlignQueue>();
            loop {
                queue.decision_again.store(false, Ordering::SeqCst);
                let status =
                    PlaybackStatus::from_code(queue.playback_status.load(Ordering::SeqCst));
                queue.decide_playback(status);
                if !queue.decision_again.swap(false, Ordering::SeqCst) {
                    break;
                }
            }
            // Clear the flag first: a report that lands after this check then
            // sees a free task and starts its own.
            queue.decision_running.store(false, Ordering::SeqCst);
            if queue.decision_again.swap(false, Ordering::SeqCst) {
                queue.schedule_playback_decision();
            }
        });
    }

    /// What the queue should do about one report, off the player's thread.
    fn decide_playback(&self, status: PlaybackStatus) {
        let paused = self.user_paused.load(Ordering::SeqCst);
        if paused && status == PlaybackStatus::Playing {
            // Pressing play is the person asking for the map here and now, and
            // the paused line promises the queue continues then. A Stop from
            // the shade (or a battery pause) would otherwise leave it asleep
            // for the rest of the process. The foreground service re-reads the
            // charge before it starts, so a phone still below the threshold
            // pauses again rather than running on.
            self.set_paused(false);
            return;
        }
        if let Ok(mut core) = self.core.lock() {
            core.set_paused(paused);
        }
        self.emit_queue();
        if paused {
            return;
        }
        if status == PlaybackStatus::Playing {
            let stopped = self.core.lock().is_ok_and(|core| core.is_stopped());
            if stopped {
                // A Stop dropped the pending work, so clearing the flag is not
                // enough: playing the Book queues it again from this playhead,
                // as the Flip's stopped line says it will. This parses the
                // EPUB and reads the catalogue, which is why it is here and not
                // on the player's thread.
                if let Some((book_id, _)) = self.playhead() {
                    self.enqueue_book(book_id);
                }
            }
        }
        self.ensure_playhead_soon();
        self.kick();
    }

    pub fn artifact(&self, book_id: i64) -> Result<Option<AlignmentArtifact>, String> {
        self.app
            .state::<AlignService>()
            .artifact(&self.app, book_id)
    }

    /// Forget a Book's pending work and completed artifact.
    pub fn remove_book(&self, book_id: i64) {
        if let Ok(mut core) = self.core.lock() {
            core.forget_book(book_id);
        }
        if let Ok(mut cursor) = self.window_cursor.lock() {
            cursor.remove(&book_id);
        }
        if let Ok(mut floor) = self.window_floor.lock() {
            floor.remove(&book_id);
        }
        self.app.state::<AlignService>().remove_book(book_id);
        self.persist();
        self.emit_queue();
    }

    /// Drop a Book's remaining chapters after a terminal verdict, keeping the
    /// artifact that records why.
    fn drop_pending(&self, book_id: i64) {
        if let Ok(mut core) = self.core.lock() {
            core.forget_book(book_id);
        }
        if let Ok(mut cursor) = self.window_cursor.lock() {
            cursor.remove(&book_id);
        }
        if let Ok(mut floor) = self.window_floor.lock() {
            floor.remove(&book_id);
        }
        self.persist();
        self.emit_queue();
    }

    fn has_work(&self, allow_background: bool) -> bool {
        self.core
            .lock()
            .map(|mut core| {
                core.set_now_ms(now_ms());
                core.has_work(allow_background)
            })
            .unwrap_or(false)
    }

    fn begin_next(&self, allow_background: bool) -> Option<AlignWorkItem> {
        let item = {
            let mut core = self.core.lock().ok()?;
            core.set_now_ms(now_ms());
            core.take_next_work(allow_background)?
        };
        self.persist();
        self.emit_queue();
        // The shade is driven from the queue, not from the page (ADR 0012).
        // Starting it here means a hydrated queue from the previous process
        // gets its wake lock without the WebView asking for anything.
        crate::align_foreground::watch(self.app.clone());
        Some(item)
    }

    fn stage_started(&self, item: &AlignWorkItem, stage: AlignStage) {
        if let Ok(mut core) = self.core.lock() {
            core.set_stage(item, stage);
        }
        let progress = self.core.lock().map(|core| core.progress(item, stage)).ok();
        if let Some(progress) = progress {
            self.emit_progress(progress);
        }
        self.emit_queue();
    }

    /// Complete the item and move the window cursor to the last kept
    /// sentence's end, so the next window re-covers the tail after it.
    /// Chapter jobs have no window and are untouched.
    fn complete_current(&self, item: &AlignWorkItem, entry: &ChapterAlignment) {
        if let Some(window) = item.window {
            let cursor = extension_cursor(
                window,
                entry.sentences.last().map(|sentence| sentence.end_ms),
            );
            if let Ok(mut cursors) = self.window_cursor.lock() {
                cursors.insert(item.book_id, cursor);
            }
        }
        if let Ok(mut core) = self.core.lock() {
            core.complete_current();
        }
        self.persist();
        self.emit_queue();
    }

    fn fail_current(&self, message: &str) {
        eprintln!("pocketlibrary align: {message}");
        if let Ok(mut core) = self.core.lock() {
            core.set_now_ms(now_ms());
            core.fail_current(message);
        }
        self.persist();
        self.emit_queue();
    }

    fn abandon_current(&self, message: &str) {
        eprintln!("pocketlibrary align: {message}");
        if let Ok(mut core) = self.core.lock() {
            core.abandon_current(message);
        }
        self.persist();
        self.emit_queue();
    }

    fn cancel_current(&self) {
        if let Ok(mut core) = self.core.lock() {
            core.cancel_current();
        }
        self.persist();
        self.emit_queue();
    }

    fn mark_waiting(&self) {
        if let Ok(mut core) = self.core.lock() {
            core.mark_waiting();
        }
        self.persist();
        self.emit_queue();
    }

    fn persist(&self) {
        let (priority, background, gaps) = match self.core.lock() {
            Ok(core) => (
                core.persist_priority(),
                core.persist_background(),
                core.persist_gaps(),
            ),
            Err(_) => return,
        };
        if let Err(error) = align_queue::save_queue_split(
            &align_queue::queue_path(&self.app_data_dir),
            &priority,
            &background,
            &gaps,
        ) {
            eprintln!("pocketlibrary align: queue persist failed: {error:?}");
        }
    }

    /// Put the queue on the wire, but only when that says something new.
    ///
    /// The native player reports once a second and the snapshot's countdown
    /// changes with it, so an unconditional emit re-rendered the whole reader
    /// once a second for no new information. Compare the facts apart from the
    /// clock-derived fields, repeat those no faster than [`QUEUE_HEARTBEAT`],
    /// and stay silent while nothing is counting down.
    fn emit_queue(&self) {
        let status = self.status();
        let now = Instant::now();
        let mut last = self
            .last_emitted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((at, previous)) = last.as_ref() {
            let counting_down = status.queue.window.is_some()
                || status
                    .queue
                    .owed
                    .iter()
                    .any(|owed| !owed.exhausted && owed.due_in_ms > 0);
            let changed = queue_facts(previous) != queue_facts(&status);
            if !changed && !(counting_down && now.duration_since(*at) >= QUEUE_HEARTBEAT) {
                return;
            }
        }
        *last = Some((now, status.clone()));
        drop(last);
        if let Err(error) = self.app.emit(QUEUE_EVENT, status) {
            eprintln!("pocketlibrary align: emit {QUEUE_EVENT} failed: {error:?}");
        }
    }

    fn emit_progress(&self, progress: AlignProgress) {
        if let Err(error) = self.app.emit(PROGRESS_EVENT, progress) {
            eprintln!("pocketlibrary align: emit {PROGRESS_EVENT} failed: {error:?}");
        }
    }

    pub fn kick(&self) {
        if !ALIGNMENT_SHIPPED {
            return;
        }
        if self.worker_running.swap(true, Ordering::SeqCst) {
            return;
        }
        let app = self.app.clone();
        tauri::async_runtime::spawn_blocking(move || run_worker(app));
    }

    fn worker_done(&self) {
        self.worker_running.store(false, Ordering::SeqCst);
        // A cancelled worker stopped by choice. Re-kicking it here would only
        // start another one that breaks on the same flag, which is a spin, not
        // work; the path that resumes or re-queues clears the flag first.
        if self.cancel.load(Ordering::SeqCst) {
            return;
        }
        let playing =
            self.app.state::<PlaybackBridge>().snapshot().status == PlaybackStatus::Playing;
        if self.has_work(!playing) {
            self.kick();
        }
    }

    fn set_model(&self, status: AlignModelStatus) {
        if let Ok(mut model) = self.model.lock() {
            *model = status;
        }
        self.emit_queue();
    }
}

/// Programmatic entry point used by pairing and by `align_book`.
pub(crate) fn enqueue(app: &AppHandle, book_id: i64) {
    app.state::<AlignQueue>().enqueue_book(book_id);
}

#[tauri::command]
pub fn align_status(app: AppHandle) -> AlignStatus {
    app.state::<AlignQueue>().status()
}

#[tauri::command]
pub fn align_pause(app: AppHandle, paused: bool) {
    app.state::<AlignQueue>().set_paused(paused);
}

#[tauri::command]
pub fn align_stop(app: AppHandle) {
    app.state::<AlignQueue>().stop();
}

#[tauri::command]
pub fn align_book(app: AppHandle, book_id: i64) {
    app.state::<AlignQueue>().retry_book(book_id);
}

#[tauri::command]
pub fn align_artifact(
    app: AppHandle,
    book_id: i64,
) -> Result<Option<AlignmentArtifact>, pocketlibrary_core::ApiError> {
    app.state::<AlignQueue>()
        .artifact(book_id)
        .map_err(|message| crate::api_error("align_failed", message))
}
