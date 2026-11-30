//! Keep the library folder in its Author/Title tree without asking.
//!
//! The migration itself is core's (`Service::tidy_library`): it plans moves
//! from catalogue-known paths only, moves one file at a time through the
//! download sink, and writes the catalogue in the same transaction as each
//! move. This module only decides when it runs and how it reports.

use tauri::AppHandle;

use pocketlibrary_core::Api;
use pocketlibrary_core::diagnostics::Level;

use crate::{AppDownloadSink, log_diag};

/// Move catalogue-known files into the tree. A failure is a log line: the
/// scan's answer stays the truth about the library, and the journal makes the
/// next scan continue from where this one stopped.
pub(crate) fn run_silently(app: &AppHandle, api: &Api) {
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
