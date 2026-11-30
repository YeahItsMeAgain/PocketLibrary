//! Tidy the library folder into its Author/Title layout.
//!
//! The migration itself is core's (`Service::tidy_library`): it plans moves
//! from catalogue-known paths only, moves one file at a time through the
//! download sink, and writes the catalogue in the same transaction as each
//! move. This module is only the command and its progress event.

use tauri::{AppHandle, Emitter as _, Manager as _};

use pocketlibrary_core::diagnostics::Level;
use pocketlibrary_core::{ApiError, TidyProgress, TidyReport};

use crate::{Api, AppDownloadSink};

#[tauri::command]
pub async fn tidy_library(app: AppHandle) -> Result<TidyReport, ApiError> {
    crate::blocking(move || {
        let api = app.state::<Api>();
        let sink = AppDownloadSink { app: app.clone() };
        let report = api.tidy_library(&sink, &mut |progress: TidyProgress| {
            let _ = app.emit("library-tidy://progress", progress);
        })?;
        crate::log_diag(
            &app,
            Level::Info,
            "library.tidy",
            &format!(
                "total {} moved {} already {} failed {} pending {}",
                report.total, report.moved, report.already, report.failed, report.pending
            ),
        );
        Ok(report)
    })
    .await
}
