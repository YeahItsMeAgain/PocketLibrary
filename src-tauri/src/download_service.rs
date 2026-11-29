//! The shell half of the download foreground service seam (ADR 0010).
//!
//! A 15-hour, 900 MB torrent pull does not survive Doze with the screen off, so
//! Android hosts a `dataSync` foreground service that owns a notification, a
//! partial wake lock and nothing else. This module is the Rust half: commands
//! start, advance, finish and stop that service through the Kotlin
//! `DownloadPlugin`, and its notification buttons come back through
//! [`Java_app_pocketlibrary_DownloadBridge_onAction`].
//!
//! The service never decides what "pause" or "cancel" means. That is queue
//! policy, so an action lands here and the row is stopped through
//! [`Api::cancel_download`], which keeps the partial data and the engine's
//! fastresume; the queue's Retry resumes it. A real Paused state would need the
//! engine seam to grow one, and this slice deliberately does not change it.
//!
//! Desktop is a deliberate no-op: every command answers `Ok` so `cargo check`,
//! the web build and the browser mock stay green without a phone.

#[cfg(target_os = "android")]
use std::sync::OnceLock;

#[cfg(target_os = "android")]
use pocketlibrary_core::Api;
#[cfg(any(target_os = "android", test))]
use serde::Deserialize;
use tauri::AppHandle;
#[cfg(target_os = "android")]
use tauri::Manager;

use pocketlibrary_core::ApiError;

/// The service's command names as the Kotlin `DownloadPlugin` declares them.
const START: &str = "startDownload";
const PROGRESS: &str = "updateProgress";
const FINISH: &str = "finishDownload";
const STOP: &str = "stopDownload";

/// The app handle the JNI callback uses to reach managed state.
#[cfg(target_os = "android")]
static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

#[cfg(target_os = "android")]
pub(crate) fn install(app: AppHandle) {
    let _ = APP_HANDLE.set(app);
}

/// Start the notification for one torrent row.
///
/// `download_id` is what a pause or cancel from the shade names, so the row can
/// be stopped without guessing which torrent is "the" one; `total_bytes` is 0
/// when the metadata has not declared a size yet.
#[tauri::command]
pub async fn start_download(
    app: AppHandle,
    download_id: i64,
    title: String,
    total_bytes: Option<u64>,
) -> Result<(), ApiError> {
    send(
        &app,
        START,
        serde_json::json!({
            "downloadId": download_id,
            "title": title,
            "totalBytes": total_bytes.unwrap_or(0),
        }),
    )
    .await
}

/// Advance the determinate bar. Called from the queue poll, not from Rust.
#[tauri::command]
pub async fn update_progress(
    app: AppHandle,
    bytes: u64,
    total_bytes: Option<u64>,
) -> Result<(), ApiError> {
    send(
        &app,
        PROGRESS,
        serde_json::json!({
            "bytes": bytes,
            "totalBytes": total_bytes.unwrap_or(0),
        }),
    )
    .await
}

/// Detach the bar and leave one short completion line in the shade.
#[tauri::command]
pub async fn finish_download(app: AppHandle, message: String) -> Result<(), ApiError> {
    send(&app, FINISH, serde_json::json!({ "message": message })).await
}

/// Remove the notification and release the wake lock without a message.
#[tauri::command]
pub async fn stop_download(app: AppHandle) -> Result<(), ApiError> {
    send(&app, STOP, serde_json::json!({})).await
}

/// What the person, or Android, chose in the shade.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Action {
    /// The pause button: stop now, resume from the queue later.
    Pause,
    /// The cancel button: stop now and leave the row where it is.
    Cancel,
    /// Android 15's dataSync allowance ran out.
    Timeout,
    /// Android refused the notification, so no transfer could be kept awake.
    Refused,
    /// The task was swiped away; the service stopped rather than hold it.
    TaskRemoved,
}

/// Mirrors Kotlin's `DownloadAction` (camelCase on the wire).
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ActionReport {
    action: Action,
    /// Absent when the service had no row to name.
    #[serde(default)]
    download_id: Option<i64>,
}

#[cfg(any(target_os = "android", test))]
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Pause => "paused from the notification",
            Self::Cancel => "cancelled from the notification",
            Self::Timeout => "stopped at Android's dataSync limit",
            Self::Refused => "stopped because Android refused the notification",
            Self::TaskRemoved => "stopped because the task was removed",
        }
    }

    /// The diagnostic event a stop is logged under.
    fn event(self) -> &'static str {
        match self {
            Self::Pause => "download.paused",
            Self::Cancel => "download.cancelled",
            Self::Timeout => "download.timeout",
            Self::Refused => "download.service_refused",
            Self::TaskRemoved => "download.task_removed",
        }
    }
}

/// Forward one command to the Kotlin plugin.
#[cfg(target_os = "android")]
async fn send(app: &AppHandle, command: &str, payload: serde_json::Value) -> Result<(), ApiError> {
    use tauri::plugin::mobile::PluginInvokeError;

    let handle = app
        .try_state::<android::AndroidDownload>()
        .map(|state| state.0.clone())
        .ok_or_else(|| {
            crate::api_error(
                "download_service_unavailable",
                "The Android download service is unavailable.",
            )
        })?;

    handle
        .run_mobile_plugin_async::<serde_json::Value>(command, payload)
        .await
        .map(|_| ())
        .map_err(|error| match error {
            PluginInvokeError::InvokeRejected(response) => crate::logged_error(
                "download_service_failed",
                response
                    .message
                    .unwrap_or_else(|| "The download service did not answer.".to_owned()),
                response
                    .code
                    .unwrap_or_else(|| "downloadService".to_owned()),
            ),
            other => crate::logged_error(
                "download_service_failed",
                "The download service did not answer.",
                other,
            ),
        })
}

/// Desktop has no foreground service and needs none: the queue already runs
/// in-process, and the browser mock never calls this.
#[cfg(not(target_os = "android"))]
async fn send(
    _app: &AppHandle,
    _command: &str,
    _payload: serde_json::Value,
) -> Result<(), ApiError> {
    Ok(())
}

/// Receive one notification action from the Kotlin service.
///
/// Called on the service's main thread through JNI, so SQLite stays off it. A
/// panic across `extern "system"` aborts the process, so the body is contained.
#[cfg(target_os = "android")]
fn on_action(payload: &str) {
    let result = std::panic::catch_unwind(|| {
        let Ok(report) = serde_json::from_str::<ActionReport>(payload) else {
            return;
        };
        let Some(app) = APP_HANDLE.get() else {
            return;
        };
        let Some(download_id) = report.download_id else {
            crate::log_diag(
                app,
                pocketlibrary_core::diagnostics::Level::Warn,
                report.action.event(),
                "the download service reported an action with no row",
            );
            return;
        };

        let action = report.action;
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let api = app.state::<Api>();
            match api.cancel_download(download_id) {
                Ok(()) => crate::log_diag(
                    &app,
                    pocketlibrary_core::diagnostics::Level::Info,
                    action.event(),
                    &format!("download {download_id} {}", action.label()),
                ),
                Err(error) => crate::log_diag(
                    &app,
                    pocketlibrary_core::diagnostics::Level::Warn,
                    action.event(),
                    &format!(
                        "download {download_id} could not be stopped from the notification: {} {}",
                        error.code, error.message
                    ),
                ),
            }
        });
    });
    if result.is_err() {
        eprintln!("pocketlibrary: download action could not be handled");
    }
}

/// JNI entry point for `DownloadBridge.onAction(String)`.
///
/// The symbol must match the Kotlin object's package and method exactly. The
/// Rust `cdylib` is already loaded by Tauri's `Rust` object in the app
/// classloader, which is the same classloader the service uses.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_DownloadBridge_onAction(
    mut env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    payload: jni::objects::JString<'_>,
) {
    let Ok(text) = env.get_string(&payload) else {
        return;
    };
    let text: String = text.into();
    on_action(&text);
}

#[cfg(target_os = "android")]
mod android {
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{Manager, Wry};

    /// The registered Kotlin bridge. Kept in app state so commands can call it.
    pub struct AndroidDownload(pub PluginHandle<Wry>);

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry, ()>::new("pocketlibrary-downloads")
            .setup(|app, api| {
                let handle = api.register_android_plugin("app.pocketlibrary", "DownloadPlugin")?;
                app.manage(AndroidDownload(handle));
                super::install(app.clone());
                Ok(())
            })
            .build()
    }
}

#[cfg(target_os = "android")]
pub use android::plugin as android_plugin;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_action_round_trips_through_the_wire_shape() {
        let report: ActionReport =
            serde_json::from_str(r#"{"action":"pause","downloadId":7}"#).expect("parse action");
        assert_eq!(report.action, Action::Pause);
        assert_eq!(report.download_id, Some(7));
    }

    #[test]
    fn an_action_without_a_row_still_parses() {
        let report: ActionReport =
            serde_json::from_str(r#"{"action":"taskRemoved"}"#).expect("parse action");
        assert_eq!(report.action, Action::TaskRemoved);
        assert_eq!(report.download_id, None);
    }

    #[test]
    fn every_action_has_its_own_diagnostic_event() {
        let actions = [
            Action::Pause,
            Action::Cancel,
            Action::Timeout,
            Action::Refused,
            Action::TaskRemoved,
        ];
        let mut events: Vec<&str> = actions.iter().map(|action| action.event()).collect();
        events.sort_unstable();
        events.dedup();
        assert_eq!(events.len(), actions.len());
    }
}
