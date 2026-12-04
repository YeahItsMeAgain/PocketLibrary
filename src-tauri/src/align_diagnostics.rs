//! The aligner's state for the copyable diagnostics export.
//!
//! A listener whose Follow is off cannot tell "no map yet" from "a window is
//! transcribing" without this: both look the same in the log when the worker
//! keeps quiet. Everything here is cheap — a queue mutex read, the model
//! status, the playback bridge and file metadata. It never parses an EPUB and
//! never reads a map, so a clipboard action can always call it.

use std::time::SystemTime;

use tauri::{AppHandle, Manager};

use pocketlibrary_core::align_cache::ALIGN_ARTIFACT_FILE;

use crate::align_queue::AlignQueue;
use crate::audio::PlaybackBridge;

/// The copy-log sections: the queue, and the maps on disk.
pub fn sections(app: &AppHandle) -> Vec<(&'static str, String)> {
    vec![
        ("align queue", queue_section(app)),
        ("align maps", maps_section(app)),
    ]
}

fn queue_section(app: &AppHandle) -> String {
    let status = app.state::<AlignQueue>().status();
    let queue = &status.queue;
    let window = queue
        .window
        .as_ref()
        .map(|window| {
            format!(
                "{}..{}ms aligned={}ms eta={}ms",
                window.start_ms,
                window.start_ms + window.duration_ms,
                window.aligned_ms,
                window.eta_ms
            )
        })
        .unwrap_or_else(|| "none".to_owned());
    let playback = app.state::<PlaybackBridge>().snapshot();
    let playhead = playback
        .book_id
        .map(|book_id| format!("book={book_id} at={}ms", playback.position_ms))
        .unwrap_or_else(|| "none".to_owned());
    format!(
        "queue: running={} paused={} stopped={} pending={} priority={} completed={} failed={} book={} chapter={} stage={} error={}\n\
         window: {window}\n\
         model: {}\n\
         playhead: {playhead}",
        queue.running,
        queue.paused,
        queue.stopped,
        queue.pending,
        queue.priority,
        queue.completed,
        queue.failed,
        queue
            .current_book_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "none".to_owned()),
        queue
            .current_chapter
            .map(|index| index.to_string())
            .unwrap_or_else(|| "none".to_owned()),
        queue.stage.as_deref().unwrap_or("none"),
        queue.error.as_deref().unwrap_or("none"),
        status.model.state,
    )
}

/// The maps on disk, by count, size and age.
///
/// Metadata only, so it answers "is any map here at all" without paying for an
/// EPUB parse or loading a map into the cache the reader uses.
fn maps_section(app: &AppHandle) -> String {
    let Some(dir) = app
        .path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("align").join("books"))
    else {
        return "unreadable app data dir".to_owned();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return "no maps".to_owned();
    };
    let mut files = 0_u64;
    let mut bytes = 0_u64;
    let mut newest: Option<SystemTime> = None;
    for entry in entries.flatten() {
        let Ok(meta) = entry.path().join(ALIGN_ARTIFACT_FILE).metadata() else {
            continue;
        };
        files += 1;
        bytes += meta.len();
        if let Ok(modified) = meta.modified() {
            newest = Some(newest.map_or(modified, |at| at.max(modified)));
        }
    }
    if files == 0 {
        return "no maps".to_owned();
    }
    let age = newest
        .and_then(|at| SystemTime::now().duration_since(at).ok())
        .map(|age| format!("{}s", age.as_secs()))
        .unwrap_or_else(|| "unknown".to_owned());
    format!("files={files} bytes={bytes} newestAge={age}")
}
