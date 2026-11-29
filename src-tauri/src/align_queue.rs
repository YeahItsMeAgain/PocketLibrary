//! One alignment worker and its events.
//!
//! The order and restart contract live in `pocketlibrary_core::align_queue`.
//! This module owns the single worker, the playback pause, the model download
//! and `align://queue` / `align://progress`. Completed chapters are written to
//! the artifact before the next one starts, so `stop` or a kill keeps them.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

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
}

impl AlignQueue {
    pub fn new(app_data_dir: PathBuf, app: AppHandle) -> Self {
        let mut core = QueueCore::default();
        for item in align_queue::load_queue(&align_queue::queue_path(&app_data_dir)) {
            core.enqueue(item.book_id, [item.chapter_index]);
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
                completed: 0,
                failed: 0,
                current_book_id: None,
                current_chapter: None,
                stage: None,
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
        }
        AlignStatus {
            queue: self.snapshot(),
            model,
        }
    }

    /// Queue a paired Book at the chapter being listened to.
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

    pub fn set_paused(&self, paused: bool) {
        self.user_paused.store(paused, Ordering::SeqCst);
        if let Ok(mut core) = self.core.lock() {
            core.set_paused(paused);
        }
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
        self.persist();
        self.emit_queue();
    }

    /// The player started or stopped. Alignment pauses while it is playing.
    pub fn on_playback(&self, status: PlaybackStatus) {
        let playing = status == PlaybackStatus::Playing;
        if playing {
            if let Ok(mut core) = self.core.lock() {
                core.set_paused(true);
            }
            self.emit_queue();
        } else {
            let paused = self.user_paused.load(Ordering::SeqCst);
            if let Ok(mut core) = self.core.lock() {
                core.set_paused(paused);
            }
            self.emit_queue();
            if !paused {
                self.kick();
            }
        }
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
        self.persist();
        self.emit_queue();
    }

    fn has_work(&self) -> bool {
        self.core
            .lock()
            .map(|core| core.can_start())
            .unwrap_or(false)
    }

    fn begin_next(&self) -> Option<AlignWorkItem> {
        let item = self.core.lock().ok()?.take_next()?;
        self.persist();
        self.emit_queue();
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
        let items = match self.core.lock() {
            Ok(core) => core.persist_items(),
            Err(_) => return,
        };
        if let Err(error) =
            align_queue::save_queue(&align_queue::queue_path(&self.app_data_dir), &items)
        {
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
        if self.has_work() {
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
    loop {
        let queue = app.state::<AlignQueue>();
        if queue.cancel.load(Ordering::SeqCst) || !queue.has_work() {
            break;
        }
        let playback = app.state::<PlaybackBridge>().snapshot();
        if playback.status == PlaybackStatus::Playing {
            queue.mark_waiting();
            break;
        }
        let Some(item) = queue.begin_next() else {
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
        let result = service.align_chapter(
            &app,
            item.book_id,
            item.chapter_index,
            &queue.cancel,
            &mut |phase| {
                let stage = match phase {
                    AlignPhase::Transcribing => AlignStage::Transcribing,
                    AlignPhase::Matching => AlignStage::Matching,
                };
                queue.stage_started(&item, stage);
            },
        );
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
            Err(error) => queue.fail_current(&error),
        }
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
