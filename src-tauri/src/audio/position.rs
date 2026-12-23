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
/// The millisecond lives in its own column, next to the reader's document
/// rather than on top of it. A listening tick therefore cannot erase where the
/// page was, and opening the reader cannot erase where the voice was.
pub(super) fn persist_position(app: &AppHandle, state: &PlaybackState) {
    let Some(book_id) = state.book_id else {
        return;
    };
    let position = state.position_ms.max(0);
    let Some(api) = app.try_state::<Api>() else {
        return;
    };
    match state.status {
        PlaybackStatus::Ended => {
            // The end is the mark the shelf's gold ribbon reads. A manual
            // status keeps a later tick from knocking it back to reading.
            let _ = api.finish_listening(book_id, position);
        }
        PlaybackStatus::Playing | PlaybackStatus::Buffering | PlaybackStatus::Paused => {
            let _ = api.record_listening(book_id, position, state.duration_ms);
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
