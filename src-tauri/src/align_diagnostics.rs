//! The aligner's state for the copyable diagnostics export.
//!
//! A listener whose Follow is off cannot tell "no map yet" from "a window is
//! transcribing" without this: both look the same in the log when the worker
//! keeps quiet. Everything here is cheap — a queue mutex read, the model
//! status, the playback bridge, and the map artifacts' own JSON. It never
//! parses an EPUB, so a clipboard action can always call it.

use std::time::SystemTime;

use tauri::{AppHandle, Manager};

use pocketlibrary_core::Api;
use pocketlibrary_core::align::ALIGN_CONFIDENCE_THRESHOLD;
use pocketlibrary_core::align_cache::{ALIGN_ARTIFACT_FILE, AlignmentArtifact};

use crate::align_queue::AlignQueue;
use crate::audio::PlaybackBridge;

/// A map larger than this is summarised by size only; a clipboard action must
/// not be the thing that parses a 50 MB document.
const MAX_SUMMARY_BYTES: u64 = 8 * 1024 * 1024;
/// Enough chapters to show where the map stops; a full book has hundreds.
const MAX_CHAPTER_ROWS: usize = 12;

/// The copy-log sections: the queue, and the maps as the reader sees them.
pub fn sections(app: &AppHandle) -> Vec<(&'static str, String)> {
    vec![
        ("align queue", queue_section(app)),
        ("align maps", maps_section(app)),
    ]
}

fn queue_section(app: &AppHandle) -> String {
    let Some(queue_state) = app.try_state::<AlignQueue>() else {
        return "queue unavailable while the app starts".to_owned();
    };
    let status = queue_state.status();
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
    let playback = app
        .try_state::<PlaybackBridge>()
        .map(|bridge| bridge.snapshot())
        .unwrap_or_default();
    let playhead = playback
        .book_id
        .map(|book_id| format!("book={book_id} at={}ms", playback.position_ms))
        .unwrap_or_else(|| "none".to_owned());
    let owed = if queue.owed.is_empty() {
        "none".to_owned()
    } else {
        queue
            .owed
            .iter()
            .take(5)
            .map(|item| {
                format!(
                    "book={} chapter={} window={} attempts={} code={} exhausted={}",
                    item.book_id,
                    item.chapter_index,
                    item.window
                        .map(|window| format!("{}..{}ms", window.start_ms, window.end_ms()))
                        .unwrap_or_else(|| "none".to_owned()),
                    item.attempts,
                    item.code,
                    item.exhausted,
                )
            })
            .collect::<Vec<_>>()
            .join("\n       ")
    };
    format!(
        "queue: running={} paused={} stopped={} pending={} priority={} completed={} failed={} book={} chapter={} stage={} error={}\n\
         window: {window}\n\
         owed: {owed}\n\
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

/// Every map on disk, with the numbers Follow itself judges.
///
/// This is what separates "no map", "a map that stops before this place" and
/// "a map here but below the Follow floor": the queue alone cannot say which,
/// and the reader only says that Follow is off.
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
    let Some(api) = app.try_state::<Api>() else {
        return "unreadable while the library opens".to_owned();
    };
    let mut files = 0_u64;
    let mut bytes = 0_u64;
    let mut newest: Option<SystemTime> = None;
    let mut lines: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path().join(ALIGN_ARTIFACT_FILE);
        let Ok(meta) = path.metadata() else {
            continue;
        };
        files += 1;
        bytes += meta.len();
        if let Ok(modified) = meta.modified() {
            newest = Some(newest.map_or(modified, |at| at.max(modified)));
        }
        if meta.len() > MAX_SUMMARY_BYTES {
            lines.push(format!("{} bytes, too large to summarise", meta.len()));
            continue;
        }
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        let Ok(artifact) = serde_json::from_slice::<AlignmentArtifact>(&raw) else {
            lines.push(format!("{} bytes, unreadable", meta.len()));
            continue;
        };
        let title = api
            .book(artifact.book_id)
            .map(|book| book.title)
            .unwrap_or_else(|_| "unknown title".to_owned());
        let sentences: usize = artifact
            .chapters
            .iter()
            .map(|chapter| chapter.sentences.len())
            .sum();
        lines.push(format!(
            "book {} \"{}\" schema={} complete={} pairing={} confidence={:.2} chapters={} sentences={}",
            artifact.book_id,
            title,
            artifact.schema,
            artifact.complete,
            artifact
                .pairing
                .map(|verdict| verdict.as_str())
                .unwrap_or("none"),
            artifact.book_confidence,
            artifact.chapters.len(),
            sentences,
        ));
        for chapter in artifact.chapters.iter().take(MAX_CHAPTER_ROWS) {
            let first = chapter.sentences.first().map(|sentence| sentence.start_ms);
            let last = chapter.sentences.last().map(|sentence| sentence.end_ms);
            let confident = chapter
                .sentences
                .iter()
                .filter(|sentence| sentence.confidence >= ALIGN_CONFIDENCE_THRESHOLD)
                .count();
            lines.push(format!(
                "  chapter {} {}..{}ms confidence={:.2} kept={} confident={} first={} last={}",
                chapter.index,
                chapter.start_ms,
                chapter.start_ms + chapter.duration_ms,
                chapter.confidence,
                chapter.sentences.len(),
                confident,
                first
                    .map(|ms| ms.to_string())
                    .unwrap_or_else(|| "none".to_owned()),
                last.map(|ms| ms.to_string())
                    .unwrap_or_else(|| "none".to_owned()),
            ));
        }
        if artifact.chapters.len() > MAX_CHAPTER_ROWS {
            lines.push(format!(
                "  … {} more chapters",
                artifact.chapters.len() - MAX_CHAPTER_ROWS
            ));
        }
    }
    if files == 0 {
        return "no maps".to_owned();
    }
    let age = newest
        .and_then(|at| SystemTime::now().duration_since(at).ok())
        .map(|age| format!("{}s", age.as_secs()))
        .unwrap_or_else(|| "unknown".to_owned());
    lines.insert(0, format!("files={files} bytes={bytes} newestAge={age}"));
    lines.join("\n")
}
