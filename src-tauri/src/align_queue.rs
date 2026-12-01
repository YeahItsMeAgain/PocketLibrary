//! One alignment worker and its events.
//!
//! The order and restart contract live in `pocketlibrary_core::align_queue`.
//! This module owns the single worker, the playback pause, the model download
//! and `align://queue` / `align://progress`. Completed chapters are written to
//! the artifact before the next one starts, so `stop` or a kill keeps them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use pocketlibrary_core::align::{
    ALIGN_WINDOW_AHEAD_MS, ALIGN_WINDOW_MS, AlignWindow, AlignmentSource, window_at,
};
use pocketlibrary_core::align_cache::AlignmentArtifact;
use pocketlibrary_core::align_queue::AlignWorkItem;
use pocketlibrary_core::align_queue::{
    self, AlignProgress, AlignQueueState, AlignStage, QueueCore,
};
use pocketlibrary_spine::align::AlignPhase;

use crate::align_assets::{self, AlignModelStatus};
use crate::align_service::AlignService;
use crate::audio::{PlaybackBridge, PlaybackStatus};

pub const QUEUE_EVENT: &str = "align://queue";
pub const PROGRESS_EVENT: &str = "align://progress";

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
}

impl AlignQueue {
    pub fn new(app_data_dir: PathBuf, app: AppHandle) -> Self {
        let mut core = QueueCore::default();
        let (priority, background) =
            align_queue::load_queue_split(&align_queue::queue_path(&app_data_dir));
        for item in priority {
            core.enqueue_priority(item);
        }
        for item in background {
            core.enqueue_item(item);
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
        }
    }

    pub fn snapshot(&self) -> AlignQueueState {
        match self.core.lock() {
            Ok(core) => core.snapshot(),
            Err(_) => AlignQueueState {
                running: false,
                paused: true,
                stopped: true,
                pending: 0,
                priority: 0,
                completed: 0,
                failed: 0,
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
    /// An unmarked single file is not queued whole. Its first bounded window is
    /// queued at the playhead; `ensure_playhead` adds the next when the listener
    /// nears the edge.
    pub fn enqueue_book(&self, book_id: i64) {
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
                core.remove_book(book_id);
            }
            let total = source
                .duration_ms
                .unwrap_or_else(|| units.iter().map(|unit| unit.duration_ms).sum());
            let position = self.playhead_position(book_id, total);
            let Some(unit) = source.unit_at(position) else {
                return;
            };
            self.enqueue_playhead_window(book_id, &source, &unit, None, true);
            return;
        }
        let anchor = self.anchor_chapter(book_id, &source, units.len());
        self.cancel.store(false, Ordering::SeqCst);
        let added = match self.core.lock() {
            Ok(mut core) => core.enqueue_in_order(book_id, units.len(), anchor),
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
        let window = match start_ms {
            Some(start) => {
                let start = start.max(unit.start_ms);
                let end = unit
                    .start_ms
                    .saturating_add(unit.duration_ms)
                    .min(start.saturating_add(ALIGN_WINDOW_MS));
                AlignWindow {
                    start_ms: start,
                    duration_ms: end.saturating_sub(start),
                }
            }
            None => {
                let position =
                    self.playhead_position(book_id, source.duration_ms.unwrap_or(unit.duration_ms));
                window_at(unit.start_ms, unit.duration_ms, position, ALIGN_WINDOW_MS)
            }
        };
        if window.duration_ms <= 0 {
            return;
        }
        self.queue_window(book_id, unit.index, window, replace);
    }

    fn queue_window(&self, book_id: i64, unit_index: usize, window: AlignWindow, replace: bool) {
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
        let playback = self.app.state::<PlaybackBridge>().snapshot();
        let Some(book_id) = playback.book_id else {
            return;
        };
        let position = playback.position_ms.max(0);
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

    /// The player moved. A playing listener still gets the playhead window
    /// aligned; only background chapters wait for a pause.
    pub fn on_playback(&self, _status: PlaybackStatus) {
        let paused = self.user_paused.load(Ordering::SeqCst);
        if let Ok(mut core) = self.core.lock() {
            core.set_paused(paused);
        }
        self.emit_queue();
        if paused {
            return;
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
            core.remove_book(book_id);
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
            core.remove_book(book_id);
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
            .map(|core| core.has_work(allow_background))
            .unwrap_or(false)
    }

    fn begin_next(&self, allow_background: bool) -> Option<AlignWorkItem> {
        let item = self.core.lock().ok()?.take_next_work(allow_background)?;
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

    fn complete_current(&self) {
        if let Ok(mut core) = self.core.lock() {
            core.complete_current();
        }
        self.persist();
        self.emit_queue();
    }

    fn fail_current(&self, message: &str) {
        eprintln!("pocketlibrary align: {message}");
        if let Ok(mut core) = self.core.lock() {
            core.fail_current(message);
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
        let (priority, background) = match self.core.lock() {
            Ok(core) => (core.persist_priority(), core.persist_background()),
            Err(_) => return,
        };
        if let Err(error) = align_queue::save_queue_split(
            &align_queue::queue_path(&self.app_data_dir),
            &priority,
            &background,
        ) {
            eprintln!("pocketlibrary align: queue persist failed: {error:?}");
        }
    }

    fn emit_queue(&self) {
        if let Err(error) = self.app.emit(QUEUE_EVENT, self.status()) {
            eprintln!("pocketlibrary align: emit {QUEUE_EVENT} failed: {error:?}");
        }
    }

    fn emit_progress(&self, progress: AlignProgress) {
        if let Err(error) = self.app.emit(PROGRESS_EVENT, progress) {
            eprintln!("pocketlibrary align: emit {PROGRESS_EVENT} failed: {error:?}");
        }
    }

    pub fn kick(&self) {
        if self.worker_running.swap(true, Ordering::SeqCst) {
            return;
        }
        let app = self.app.clone();
        tauri::async_runtime::spawn_blocking(move || run_worker(app));
    }

    fn worker_done(&self) {
        self.worker_running.store(false, Ordering::SeqCst);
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

fn run_worker(app: AppHandle) {
    // Alignment is minutes of inference; keep the interface ahead of it.
    let yielded = crate::priority::idle_this_thread();
    loop {
        let queue = app.state::<AlignQueue>();
        let playback = app.state::<PlaybackBridge>().snapshot();
        let allow_background = playback.status != PlaybackStatus::Playing;
        if queue.cancel.load(Ordering::SeqCst) {
            break;
        }
        if !queue.has_work(allow_background) {
            if !allow_background {
                queue.mark_waiting();
            }
            break;
        }
        let Some(item) = queue.begin_next(allow_background) else {
            break;
        };
        queue.stage_started(&item, AlignStage::Preparing);
        let service = app.state::<AlignService>();
        if align_assets::model_paths(&queue.app_data_dir).is_none() {
            queue.set_model(AlignModelStatus {
                state: "downloading".to_owned(),
                received_bytes: queue.progress.load(Ordering::SeqCst),
                total_bytes: align_assets::AlignModelStatus::missing().total_bytes,
                error: None,
            });
            if let Err(error) = service.ensure_models(&queue.cancel, &queue.progress) {
                if error.contains("cancelled") {
                    queue.set_model(align_assets::model_status(&queue.app_data_dir));
                    queue.cancel_current();
                    break;
                }
                queue.set_model(AlignModelStatus {
                    state: "error".to_owned(),
                    received_bytes: queue.progress.load(Ordering::SeqCst),
                    total_bytes: align_assets::AlignModelStatus::missing().total_bytes,
                    error: Some(error.clone()),
                });
                queue.fail_current(&format!("model download failed: {error}"));
                break;
            }
            queue.set_model(AlignModelStatus::ready());
        }
        queue.stage_started(&item, AlignStage::Transcribing);
        // A panic in decoding or inference must not take the app down or leave
        // the queue believing a worker is still running: turn it into a normal
        // failure the queue can report and retry later.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            service.align_chapter(
                &app,
                item.book_id,
                item.chapter_index,
                item.window,
                &queue.cancel,
                &mut |phase| {
                    let stage = match phase {
                        AlignPhase::Transcribing => AlignStage::Transcribing,
                        AlignPhase::Matching => AlignStage::Matching,
                    };
                    queue.stage_started(&item, stage);
                },
            )
        }))
        .unwrap_or_else(|_| Err("the aligner stopped unexpectedly".to_owned()));
        match result {
            Ok(_) => queue.complete_current(),
            Err(error) if error == "cancelled" => {
                queue.cancel_current();
                break;
            }
            Err(error) if error.starts_with(crate::align_service::MISMATCH_PREFIX) => {
                queue.fail_current(&error);
                // The pair is a verdict, not a retry: leave its artifact and
                // drop the chapters that would only repeat the same probe.
                queue.drop_pending(item.book_id);
            }
            Err(error) if error.starts_with(crate::align_service::WINDOWED_PREFIX) => {
                // A queue file from before windowing still holds the whole
                // book as one job. Drop it and queue the playhead window.
                queue.cancel_current();
                queue.drop_pending(item.book_id);
                queue.enqueue_book(item.book_id);
            }
            Err(error) => queue.fail_current(&error),
        }
    }
    // The window is done or there is nothing left to do: give the model's
    // memory back and hand the thread back to the blocking pool at its normal
    // class. A resident session would sit on a hundred megabytes between
    // listens and make the phone behave as if it were short of memory.
    app.state::<AlignService>().release_aligner();
    if yielded {
        crate::priority::restore_this_thread();
    }
    app.state::<AlignQueue>().worker_done();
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
    app.state::<AlignQueue>().enqueue_book(book_id);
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
