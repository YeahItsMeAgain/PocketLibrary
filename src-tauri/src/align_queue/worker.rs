//! The one alignment worker: take the next due job, run it, report it.
//!
//! Kept apart from the queue's ordering and window policy because this is the
//! part that holds the model, the foreground service's wake reason and the
//! device clock. The queue decides *what* is due; the worker only asks.

use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use pocketlibrary_core::align_queue::AlignStage;
use pocketlibrary_spine::align::AlignPhase;

use crate::align_assets::{self, AlignModelStatus};
use crate::align_service::AlignService;
use crate::audio::{PlaybackBridge, PlaybackStatus};

use super::AlignQueue;

/// Wall-clock milliseconds for the retry policy's due times.
///
/// A host that cannot read a clock falls back to zero, which makes a retry due
/// at once rather than never.
pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

/// Whether this release ships the map.
///
/// 0.2.0 holds Follow back and the map exists only to serve Follow, so
/// transcribing ten-minute windows for it is battery spent on nothing. The
/// model, the artifact writer and every measurement stay: flipping this to
/// `true` restores the path untouched.
pub(super) const ALIGNMENT_SHIPPED: bool = false;

pub(super) fn run_worker(app: AppHandle) {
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
                // No window was attempted; the download has its own retry.
                queue.abandon_current(&format!("model download failed: {error}"));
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
            Ok(entry) => queue.complete_current(&item, &entry),
            Err(error) if error == "cancelled" => {
                queue.cancel_current();
                break;
            }
            Err(error) if error.starts_with(crate::align_service::MISMATCH_PREFIX) => {
                queue.abandon_current(&error);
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
