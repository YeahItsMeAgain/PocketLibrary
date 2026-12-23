//! Shared shell entry points: clean startup errors, diagnostics and blocking
//! command plumbing kept out of `lib.rs` so the entry point stays wiring.

use std::collections::BTreeMap;
use std::sync::Arc;

use tauri::{AppHandle, Manager};

use pocketlibrary_core::diagnostics::{self, Diagnostics, DiagnosticsEnvironment, Level};
use pocketlibrary_core::{Api, ApiError};

pub(crate) fn api_error(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError {
        code,
        message: message.into(),
    }
}

/// The catalogue state once `Api::open` has been managed, or a clean retryable
/// error while the shell is still opening it.
pub(crate) fn api_of(app: &AppHandle) -> Result<tauri::State<'_, Api>, ApiError> {
    app.try_state::<Api>().ok_or_else(|| {
        api_error(
            "starting",
            "The library is still opening. Please try again.",
        )
    })
}

/// Wait on a blocking command thread for `Api` to become managed. The page's
/// one boot call to `library_status` latches a failure, so it outwaits the
/// slower catalogue open instead of surfacing a transient "starting" error.
pub(crate) fn wait_for_api(app: &AppHandle) -> Result<tauri::State<'_, Api>, ApiError> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        if let Some(api) = app.try_state::<Api>() {
            return Ok(api);
        }
        if std::time::Instant::now() >= deadline {
            return Err(api_error(
                "starting",
                "The library is still opening. Please try again.",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

/// Keep a raw cause (which may contain paths or SAF text) in logs, not on the wire.
pub(crate) fn logged_error(
    code: &'static str,
    user_message: impl Into<String>,
    detail: impl std::fmt::Display,
) -> ApiError {
    eprintln!("pocketlibrary error ({code}): {detail}");
    pocketlibrary_core::diagnostics::log_event(
        Level::Error,
        "command.failed",
        &format!("{code}: {detail}"),
    );
    api_error(code, user_message)
}

pub(crate) fn diagnostics_of(app: &AppHandle) -> Option<Arc<Diagnostics>> {
    app.try_state::<Arc<Diagnostics>>()
        .map(|diagnostics| diagnostics.inner().clone())
}

pub(crate) fn log_diag(app: &AppHandle, level: Level, event: &str, message: &str) {
    match diagnostics_of(app) {
        Some(diagnostics) => diagnostics.append(level, event, message),
        None => diagnostics::log_event(level, event, message),
    }
}

#[cfg(target_os = "android")]
fn android_identity() -> (String, String) {
    fn property(name: &str) -> Option<String> {
        std::process::Command::new("getprop")
            .arg(name)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .filter(|value| !value.is_empty())
    }
    (
        property("ro.build.version.release").unwrap_or_else(|| "Android".to_owned()),
        property("ro.product.model").unwrap_or_else(|| "Android device".to_owned()),
    )
}

#[cfg(not(target_os = "android"))]
fn android_identity() -> (String, String) {
    (
        "not Android".to_owned(),
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    )
}

pub(crate) fn diagnostics_environment(app: &AppHandle) -> Result<DiagnosticsEnvironment, ApiError> {
    let api = api_of(app)?;
    let info = api.app_info()?;
    let books = api.list_books()?.len() as i64;
    let shelves = api.list_shelves()?.len() as i64;
    let labels = api.list_labels()?.len() as i64;
    let downloads = api.list_downloads()?;
    let failed = downloads
        .iter()
        .filter(|row| matches!(row.state, pocketlibrary_core::DownloadState::Failed))
        .count() as i64;
    let (android, device) = android_identity();
    Ok(DiagnosticsEnvironment {
        app_name: info.name,
        app_version: info.app_version,
        schema_version: info.schema_version,
        android,
        device,
        counts: BTreeMap::from([
            ("books".to_owned(), books),
            ("shelves".to_owned(), shelves),
            ("labels".to_owned(), labels),
            ("downloads".to_owned(), downloads.len() as i64),
            ("failedDownloads".to_owned(), failed),
        ]),
    })
}

pub(crate) fn diagnostics_zip(app: &AppHandle) -> Result<Vec<u8>, ApiError> {
    let environment = diagnostics_environment(app)?;
    let diagnostics = diagnostics_of(app).ok_or_else(|| {
        api_error(
            "starting",
            "Diagnostics are still starting. Please try again.",
        )
    })?;
    diagnostics.export_zip(&environment).map_err(|error| {
        logged_error(
            "diagnostics_export",
            "Diagnostics could not be prepared. Please try again.",
            error,
        )
    })
}

pub(crate) async fn blocking<T, F>(task: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, ApiError> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(task).await {
        Ok(result) => result,
        Err(error) => Err(logged_error(
            "internal",
            "A background task failed. Please try again.",
            error,
        )),
    }
}
