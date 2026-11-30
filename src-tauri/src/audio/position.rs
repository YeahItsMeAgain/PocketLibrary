//! The listening Position, made durable off the JNI thread.
//!
//! The service ticks once a second and may keep playing while the WebView is
//! suspended, so the shell writes the Position itself: a state report is mapped
//! onto the whole narration first, and what lands in the catalogue is always
//! the Book's one Position, never a file-relative offset.

use tauri::{AppHandle, Manager};

use pocketlibrary_core::Api;

use super::{PlaybackState, PlaybackStatus};

/// Keep the narration Position durable while the listener plays.
///
/// The locator's `audio:<ms>` tag is what lets a restart tell a listening
/// position from a reader's, and it keeps one Position per Book: whichever
/// side wrote last owns the row.
pub(super) fn persist_position(app: &AppHandle, state: &PlaybackState) {
    use pocketlibrary_core::ReadingStatus;

    let Some(book_id) = state.book_id else {
        return;
    };
    let position = state.position_ms.max(0);
    let locator = format!("audio:{position}");
    let api = app.state::<Api>();
    match state.status {
        PlaybackStatus::Ended => {
            // The end is the mark the shelf's gold ribbon reads. Setting it
            // manually keeps a later tick from knocking it back to reading.
            let _ = api.set_reading_state(book_id, ReadingStatus::Finished, 1.0, Some(&locator));
        }
        PlaybackStatus::Playing | PlaybackStatus::Buffering | PlaybackStatus::Paused => {
            // Stop short of 98% so only a real end earns the ribbon.
            let progress = if state.duration_ms > 0 {
                (position as f64 / state.duration_ms as f64).clamp(0.0, 0.97)
            } else {
                0.0
            };
            let _ = api.record_progress(book_id, progress, Some(&locator));
        }
        PlaybackStatus::Idle | PlaybackStatus::Error => {}
    }
}

/// The service ticks once a second; a database write per tick is waste. Two
/// seconds bounds what a kill can lose and keeps the JNI thread short.
pub(super) fn persist_position_soon(app: &AppHandle, state: &PlaybackState) {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    static LAST_WRITE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

    if state.book_id.is_none() {
        return;
    }
    if state.status == PlaybackStatus::Ended {
        // One write, once: the gold ribbon must not wait for a timer.
        persist_position(app, state);
        return;
    }
    if state.status == PlaybackStatus::Playing {
        let last = LAST_WRITE.get_or_init(|| Mutex::new(None));
        if let Ok(mut last) = last.lock() {
            if last.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
                return;
            }
            *last = Some(Instant::now());
        }
    }
    let app = app.clone();
    let state = state.clone();
    // The JNI callback runs on the service's main thread; keep SQLite off it.
    tauri::async_runtime::spawn_blocking(move || persist_position(&app, &state));
}

/// The Position a killed service left behind, read from the one stored row.
pub(super) fn restored_state(app: &AppHandle) -> Option<PlaybackState> {
    let api = app.try_state::<Api>()?;
    let (book_id, position_ms) = api.last_audio_position().ok()??;
    let duration_ms = api
        .narration(book_id)
        .ok()
        .flatten()
        .and_then(|narration| narration.duration_ms)
        .unwrap_or(0);
    let status = if duration_ms > 0 && position_ms >= duration_ms {
        PlaybackStatus::Ended
    } else {
        PlaybackStatus::Paused
    };
    let state = PlaybackState {
        book_id: Some(book_id),
        status,
        position_ms,
        duration_ms,
        speed: api.playback_speed().unwrap_or(1.0),
        ..PlaybackState::default()
    };
    if status == PlaybackStatus::Ended {
        // Repair a status write lost to a kill at the very end.
        persist_position(app, &state);
    }
    Some(state)
}
