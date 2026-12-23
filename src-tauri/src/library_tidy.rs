//! Keep the library folder in its Author/Title tree without asking.
//!
//! The migration itself is core's (`Service::tidy_library`): it plans moves
//! from catalogue-known paths only, moves one file at a time through the
//! download sink, and writes the catalogue in the same transaction as each
//! move. This module only decides when it runs and how it reports.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager as _};

use pocketlibrary_core::Api;
use pocketlibrary_core::diagnostics::Level;

use crate::{AppDownloadSink, log_diag};

/// One run at a time: a rescan pressed twice must not plan the same moves.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Move catalogue-known files into the tree. A failure is a log line: the
/// scan's answer stays the truth about the library, and the journal makes the
/// next scan continue from where this one stopped.
/// The library folders itself while the app is put away.
///
/// Moving a large audiobook through a document provider is a copy and a
/// delete, so it must not compete with reading: the webview asks for this on
/// `visibilitychange` to hidden, and the journal continues from wherever the
/// last run stopped.
#[tauri::command]
pub fn tidy_library_quietly(app: AppHandle) {
    schedule(&app);
}

pub(crate) fn schedule(app: &AppHandle) {
    // A move is a copy and a delete of a file the player may be reading. The
    // tidy waits for the next trigger rather than competing with audio; a
    // paused book is fine.
    if app
        .try_state::<crate::audio::PlaybackBridge>()
        .is_some_and(|bridge| bridge.snapshot().status == crate::audio::PlaybackStatus::Playing)
    {
        return;
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::priority::idle_this_thread();
        // The copy itself must not queue ahead of the player's reads.
        crate::priority::idle_io();
        let Some(api) = app.try_state::<Api>() else {
            RUNNING.store(false, Ordering::SeqCst);
            return;
        };
        run_silently(&app, &api);
        crate::priority::restore_this_thread();
        RUNNING.store(false, Ordering::SeqCst);
    });
}

fn run_silently(app: &AppHandle, api: &Api) {
    let sink = AppDownloadSink { app: app.clone() };
    match api.tidy_library(&sink, &mut |_progress| {}) {
        Ok(report) if report.moved > 0 || report.failed > 0 || report.pending > 0 => {
            log_diag(
                app,
                if report.failed > 0 {
                    Level::Warn
                } else {
                    Level::Info
                },
                "library.tidy",
                &format!(
                    "moved {} already {} failed {} pending {}",
                    report.moved, report.already, report.failed, report.pending
                ),
            );
        }
        Ok(_) => {}
        Err(error) => log_diag(
            app,
            Level::Warn,
            "library.tidy",
            &format!("tidy skipped: {}", error.message),
        ),
    }
}
