use tauri::{AppHandle, Manager};

use pocketlibrary_core::align_cache::AlignmentArtifact;
use pocketlibrary_core::align_queue::AlignQueueState;

use super::{AlignQueue, AlignStatus};
use crate::align_assets;

#[tauri::command]
pub fn align_status(app: AppHandle) -> AlignStatus {
    match app.try_state::<AlignQueue>() {
        Some(queue) => queue.status(),
        None => AlignStatus {
            queue: AlignQueueState {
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
                error: Some("The alignment queue is still starting.".to_owned()),
            },
            model: align_assets::AlignModelStatus::missing(),
        },
    }
}

#[tauri::command]
pub fn align_pause(app: AppHandle, paused: bool) {
    if let Some(queue) = app.try_state::<AlignQueue>() {
        queue.set_paused(paused);
    }
}

#[tauri::command]
pub fn align_stop(app: AppHandle) {
    if let Some(queue) = app.try_state::<AlignQueue>() {
        queue.stop();
    }
}

#[tauri::command]
pub fn align_book(app: AppHandle, book_id: i64) {
    if let Some(queue) = app.try_state::<AlignQueue>() {
        queue.retry_book(book_id);
    }
}

#[tauri::command]
pub fn align_artifact(
    app: AppHandle,
    book_id: i64,
) -> Result<Option<AlignmentArtifact>, pocketlibrary_core::ApiError> {
    let Some(queue) = app.try_state::<AlignQueue>() else {
        return Err(crate::api_error(
            "starting",
            "The alignment queue is still starting.",
        ));
    };
    queue
        .artifact(book_id)
        .map_err(|message| crate::api_error("align_failed", message))
}
