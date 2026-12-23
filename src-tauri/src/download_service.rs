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
//! The service outlives the activity so a swipe out of Recents does not end a
//! transfer. That leaves two shell jobs here: [`transfer_active`] lets the
//! event loop refuse the exit that would otherwise kill the process, and
//! [`on_activity_resumed`] reattaches a window to the activity the launcher
//! creates in that surviving process (tauri-apps/tauri#15671; Tauri 2.13 has
//! `RunEvent::ActivityRequested` for this, but the crate is pinned to 2.12 by
//! the CLI/API pair, so the activity reports its own resume through
//! `WindowBridge` instead). While no page exists, [`watch`] keeps the
//! notification honest from the queue so a finished, failed or cancelled row
//! still stops the service and releases its lock.
//!
//! Desktop is a deliberate no-op: every command answers `Ok` so `cargo check`,
//! the web build and the browser mock stay green without a phone.

#[cfg(target_os = "android")]
use std::sync::OnceLock;
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "android")]
use std::time::Duration;

#[cfg(target_os = "android")]
use pocketlibrary_core::Api;
#[cfg(any(target_os = "android", test))]
use pocketlibrary_core::{Download, DownloadState};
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

/// Start the notification for one running row.
///
/// `download_id` is what a pause or cancel from the shade names, so the row can
/// be stopped without guessing which transfer is "the" one; `total_bytes` is 0
/// when the metadata has not declared a size yet.
#[tauri::command]
pub async fn start_download(
    app: AppHandle,
    download_id: i64,
    title: String,
    total_bytes: Option<u64>,
) -> Result<(), ApiError> {
    let started = start_if_running(&app, download_id, &title, total_bytes).await;
    // The page starts the service on its first poll; the watcher is spawned
    // here as well so a transfer that outlives the WebView keeps a supervisor.
    #[cfg(target_os = "android")]
    if started.is_ok() {
        watch(app);
    }
    started
}

/// Start the service only while the row is still running.
///
/// The page and the queue watcher both re-arm the service, and either can race
/// the row finishing. Never start a notification for a row that is no longer
/// running: that is what leaves a stale foreground service behind.
async fn start_if_running(
    app: &AppHandle,
    download_id: i64,
    title: &str,
    total_bytes: Option<u64>,
) -> Result<(), ApiError> {
    #[cfg(target_os = "android")]
    {
        let running = app
            .try_state::<Api>()
            .and_then(|api| api.list_downloads().ok())
            .is_some_and(|rows| {
                rows.iter()
                    .any(|row| row.id == download_id && matches!(row.state, DownloadState::Running))
            });
        if !running {
            return Ok(());
        }
    }
    send(
        app,
        START,
        serde_json::json!({
            "downloadId": download_id,
            "title": title,
            "totalBytes": total_bytes.unwrap_or(0),
        }),
    )
    .await
}

/// Advance the determinate bar. The page still calls this while it is alive;
/// [`watch`] calls the same command from the shell when the WebView is throttled
/// or gone, so the queue is the only source of the number.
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
    /// Android refused the notification while the app was in the background.
    Refused,
    /// The task was swiped away; the service kept the transfer alive.
    TaskRemoved,
    /// The partial wake lock could not be held; the CPU may now sleep.
    WakeLockLost,
    /// Whether the app is exempt from battery optimisation (once per transfer).
    Battery,
    /// The system destroyed the service while its row was still running.
    ServiceLost,
}

/// Mirrors Kotlin's `DownloadAction` (camelCase on the wire).
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ActionReport {
    action: Action,
    /// Absent when the service had no row to name.
    #[serde(default)]
    download_id: Option<i64>,
    /// Extra context for lifecycle reports (for example `exempt`).
    #[serde(default)]
    detail: Option<String>,
}

#[cfg(any(target_os = "android", test))]
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Pause => "paused from the notification",
            Self::Cancel => "cancelled from the notification",
            Self::Timeout => "stopped at Android's dataSync limit",
            Self::Refused => "deferred because Android refused a background notification",
            Self::TaskRemoved => "kept running after the task was removed",
            Self::WakeLockLost => "could not hold the partial wake lock",
            Self::Battery => "reported the battery-optimisation state",
            Self::ServiceLost => "lost its foreground service",
        }
    }

    /// The diagnostic event a stop (or lifecycle decision) is logged under.
    fn event(self) -> &'static str {
        match self {
            Self::Pause => "download.paused",
            Self::Cancel => "download.cancelled",
            Self::Timeout => "download.timeout",
            Self::Refused => "download.service_refused",
            Self::TaskRemoved => "download.task_removed",
            Self::WakeLockLost => "download.wake_lock_lost",
            Self::Battery => "download.battery",
            Self::ServiceLost => "download.service_lost",
        }
    }

    /// Whether this action ends the row, or only reports a lifecycle decision.
    ///
    /// A swipe no longer stops the transfer: the process survives and the next
    /// activity gets a window (see [`on_activity_resumed`]), so the queue keeps
    /// the row. A wake lock or battery report is diagnostic only. A refused
    /// notification is also not final: the watcher re-arms the service, and
    /// Android allows it again once the app is back in the foreground.
    fn stops_the_row(self) -> bool {
        match self {
            Self::Pause | Self::Cancel | Self::Timeout => true,
            Self::Refused
            | Self::TaskRemoved
            | Self::WakeLockLost
            | Self::Battery
            | Self::ServiceLost => false,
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

/// True while a row is actually transferring.
///
/// Tauri on Android exits the process when the last activity's window is
/// destroyed. A download manager must not do that: the event loop calls this
/// before honouring the exit request, and the service keeps the notification
/// and wake lock so the queue's worker can keep using the network.
#[cfg(target_os = "android")]
pub(crate) fn transfer_active(app: &AppHandle) -> bool {
    app.try_state::<Api>()
        .and_then(|api| api.list_downloads().ok())
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| matches!(row.state, DownloadState::Running))
        })
}

/// True once a live transfer kept the process alive after its activity went.
///
/// Tauri 2.12 has no `RunEvent::ActivityRequested`, so the surviving process is
/// told about the new activity from `MainActivity.onResume` instead. The flag
/// makes that a one-shot: a normal cold start, a rotation and every resume
/// afterwards must not create a second window.
#[cfg(target_os = "android")]
static WINDOW_DETACHED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "android")]
pub(crate) fn mark_window_detached() {
    WINDOW_DETACHED.store(true, Ordering::SeqCst);
}

/// Reattach a window when the activity comes back to a process we kept alive.
///
/// Without a page the activity stays blank: Tauri maps one activity to one
/// window and only replays a stored webview for an activity id it already
/// knows. The new activity has a fresh id, so the config window is rebuilt
/// (the same path as the first launch); the queue has kept the real state, so
/// the fresh page only has to read it.
#[cfg(target_os = "android")]
pub(crate) fn on_activity_resumed(app: &AppHandle) {
    if !WINDOW_DETACHED.swap(false, Ordering::SeqCst) {
        return;
    }
    // Building a window dispatches to the Tauri event loop and waits for it.
    // Never hold the Android UI thread inside `onResume` for that.
    let app = app.clone();
    std::thread::spawn(move || restore_window(&app));
}

#[cfg(target_os = "android")]
fn restore_window(app: &AppHandle) {
    use pocketlibrary_core::diagnostics::Level;

    if !app.webview_windows().is_empty() {
        // Wry restored the webview for a known activity id (a low-memory
        // recreation, not a swipe); there is nothing to build.
        return;
    }
    let Some(config) = app.config().app.windows.first().cloned() else {
        crate::log_diag(
            app,
            Level::Warn,
            "app.window_restore_failed",
            "the configured window could not be found",
        );
        return;
    };
    match tauri::WebviewWindowBuilder::from_config(app, &config).and_then(|builder| builder.build())
    {
        Ok(_) => crate::log_diag(
            app,
            Level::Info,
            "app.window_restored",
            "the window was reattached after the task was removed",
        ),
        Err(error) => crate::log_diag(
            app,
            Level::Error,
            "app.window_restore_failed",
            &format!("the activity could not get a window: {error}"),
        ),
    }
}

/// Supervise the service from the queue, independently of the WebView.
///
/// The page is a convenience driver while it is visible, but a backgrounded
/// Chromium throttles its timers (the bar froze at 36% while 190 MB arrived),
/// and a swipe destroys it entirely. This thread starts the service when a
/// transfer begins, advances it every second from the persisted byte counter,
/// re-arms it every thirty seconds, and stops or finishes it when the row
/// leaves `running`. The service is only a view: every decision here is read
/// from the queue, and each command is idempotent, so the page and this watcher
/// may both send the same transition.
#[cfg(target_os = "android")]
pub(crate) fn watch(app: AppHandle) {
    use pocketlibrary_core::diagnostics::Level;

    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    std::thread::spawn(move || {
        let mut shown: Option<i64> = None;
        let mut ticks: u32 = 0;
        let mut start_failed = false;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let rows = match app.try_state::<Api>() {
                Some(api) => match api.list_downloads() {
                    Ok(rows) => rows,
                    Err(_) => continue,
                },
                None => continue,
            };
            let (next, step) = watch_step(shown, &rows);
            shown = next;
            match step {
                WatchStep::Nothing => {
                    // A worker may still have HTTP rows or a torrent waiting
                    // behind them; keep the supervisor until the queue drains.
                    if rows.iter().any(|row| {
                        matches!(row.state, DownloadState::Queued | DownloadState::Running)
                    }) {
                        continue;
                    }
                    break;
                }
                WatchStep::Start {
                    id,
                    title,
                    total_bytes,
                } => {
                    ticks = 0;
                    match tauri::async_runtime::block_on(start_if_running(
                        &app,
                        id,
                        &title,
                        total_bytes,
                    )) {
                        Ok(()) => start_failed = false,
                        Err(error) if !start_failed => {
                            start_failed = true;
                            crate::log_diag(
                                &app,
                                Level::Warn,
                                "download.service_unreachable",
                                &format!(
                                    "the download service could not be started: {}",
                                    error.code
                                ),
                            );
                        }
                        Err(_) => {}
                    }
                }
                WatchStep::Progress {
                    id,
                    bytes,
                    total_bytes,
                } => {
                    ticks += 1;
                    // A repeated start is idempotent in the service (same row
                    // keeps its bytes and lock) and recovers a service the
                    // system stopped while the process and queue lived on.
                    let started_again = ticks.is_multiple_of(30);
                    if started_again {
                        if let Some(row) = rows.iter().find(|row| row.id == id) {
                            let result = tauri::async_runtime::block_on(start_if_running(
                                &app,
                                row.id,
                                &row.title,
                                row.total_bytes,
                            ));
                            match result {
                                Ok(()) => start_failed = false,
                                Err(error) if !start_failed => {
                                    start_failed = true;
                                    crate::log_diag(
                                        &app,
                                        Level::Warn,
                                        "download.service_unreachable",
                                        &format!(
                                            "the download service could not be started: {}",
                                            error.code
                                        ),
                                    );
                                }
                                Err(_) => {}
                            }
                        }
                    } else {
                        let _ = tauri::async_runtime::block_on(send(
                            &app,
                            PROGRESS,
                            serde_json::json!({
                                "bytes": bytes,
                                "totalBytes": total_bytes.unwrap_or(0),
                            }),
                        ));
                    }
                }
                WatchStep::Finish { title, in_library } => {
                    let _ = tauri::async_runtime::block_on(send(
                        &app,
                        FINISH,
                        serde_json::json!({
                            "message": if in_library {
                                format!("{title} is in your library.")
                            } else {
                                format!("{title} was already in your library.")
                            },
                        }),
                    ));
                }
                WatchStep::Stop => {
                    let _ = tauri::async_runtime::block_on(send(&app, STOP, serde_json::json!({})));
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Desktop keeps the page-driven service (there is none) and needs no watcher.
#[cfg(not(target_os = "android"))]
pub(crate) fn watch(_app: AppHandle) {}

/// One transition the watcher should forward to the Kotlin service.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
enum WatchStep {
    Nothing,
    Start {
        id: i64,
        title: String,
        total_bytes: Option<u64>,
    },
    Progress {
        id: i64,
        bytes: u64,
        total_bytes: Option<u64>,
    },
    Finish {
        title: String,
        in_library: bool,
    },
    Stop,
}

/// What the service should show next, given the one row it follows.
///
/// Any running row gets the service: a torrent so its engine keeps announcing
/// with the screen off, and an HTTP file because the service also holds the
/// partial wake lock that stops the radio parking mid-file. The shell follows
/// the same row the page does — the first running row — so a backgrounded
/// WebView no longer leaves the shade frozen at whatever the page last sent.
/// A row that leaves `running` for anything but `completed` stops the service;
/// the queue keeps it for Retry.
#[cfg(any(target_os = "android", test))]
fn watch_step(shown: Option<i64>, rows: &[Download]) -> (Option<i64>, WatchStep) {
    let running = || {
        rows.iter()
            .find(|row| matches!(row.state, DownloadState::Running))
    };
    let Some(id) = shown else {
        return match running() {
            Some(row) => (
                Some(row.id),
                WatchStep::Start {
                    id: row.id,
                    title: row.title.clone(),
                    total_bytes: row.total_bytes,
                },
            ),
            None => (None, WatchStep::Nothing),
        };
    };
    let Some(row) = rows.iter().find(|row| row.id == id) else {
        return (None, WatchStep::Stop);
    };
    match row.state {
        DownloadState::Running => (
            Some(id),
            WatchStep::Progress {
                id,
                bytes: row.bytes,
                total_bytes: row.total_bytes,
            },
        ),
        DownloadState::Completed => (
            None,
            WatchStep::Finish {
                title: row.title.clone(),
                in_library: row.book_id.is_some(),
            },
        ),
        _ => (None, WatchStep::Stop),
    }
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
        let action = report.action;
        if !action.stops_the_row() {
            // A swipe or a lost wake lock is recorded because it explains a
            // stopped transfer in a bug report, but the queue keeps owning the
            // row: stopping here is exactly what broke downloads on a swipe.
            crate::log_diag(
                app,
                if matches!(action, Action::WakeLockLost | Action::ServiceLost) {
                    pocketlibrary_core::diagnostics::Level::Warn
                } else {
                    pocketlibrary_core::diagnostics::Level::Info
                },
                action.event(),
                &match (report.download_id, report.detail.as_deref()) {
                    (Some(id), Some(detail)) => {
                        format!("download {id} {}: {detail}", action.label())
                    }
                    (Some(id), None) => format!("download {id} {}", action.label()),
                    (None, Some(detail)) => format!("a download {}: {detail}", action.label()),
                    (None, None) => format!("a download {}", action.label()),
                },
            );
            return;
        }
        let Some(download_id) = report.download_id else {
            crate::log_diag(
                app,
                pocketlibrary_core::diagnostics::Level::Warn,
                action.event(),
                "the download service reported an action with no row",
            );
            return;
        };

        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let Some(api) = app.try_state::<Api>() else {
                return;
            };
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

/// JNI entry point for `WindowBridge.onActivityResumed()`.
///
/// `MainActivity.onResume` calls this on the UI thread. Rebuilding a window
/// dispatches to the Tauri event loop, which is why this only runs for the
/// one-shot flag set when a live transfer refused the process exit.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_WindowBridge_onActivityResumed(
    _env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
) {
    let result = std::panic::catch_unwind(|| {
        let Some(app) = APP_HANDLE.get() else {
            return;
        };
        on_activity_resumed(app);
    });
    if result.is_err() {
        eprintln!("pocketlibrary: the activity resume could not be handled");
    }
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
            Action::WakeLockLost,
            Action::Battery,
            Action::ServiceLost,
        ];
        let mut events: Vec<&str> = actions.iter().map(|action| action.event()).collect();
        events.sort_unstable();
        events.dedup();
        assert_eq!(events.len(), actions.len());
    }

    #[test]
    fn a_swipe_or_a_stolen_lock_never_stops_the_row() {
        for action in [
            Action::TaskRemoved,
            Action::WakeLockLost,
            Action::Battery,
            Action::ServiceLost,
            Action::Refused,
        ] {
            assert!(!action.stops_the_row(), "{action:?}");
        }
        for action in [Action::Pause, Action::Cancel, Action::Timeout] {
            assert!(action.stops_the_row(), "{action:?}");
        }
    }

    fn row(id: i64, state: DownloadState) -> Download {
        Download {
            id,
            md5: format!("torrent:{id:040x}"),
            title: format!("Book {id}"),
            authors: Vec::new(),
            year: None,
            format: pocketlibrary_core::BookFormat::Audio,
            source: "AudiobookBay".to_owned(),
            mirror_urls: Vec::new(),
            state,
            mirror: None,
            phase: None,
            bytes: id as u64 * 10,
            total_bytes: Some(1_000),
            part_number: None,
            part_count: None,
            error: None,
            error_code: None,
            book_id: None,
            filename: None,
            created_at: 0,
            finished_at: None,
        }
    }

    #[test]
    fn the_watcher_follows_the_first_running_row_whatever_moves_it() {
        let (shown, step) = watch_step(None, &[row(3, DownloadState::Running)]);
        assert_eq!(shown, Some(3));
        assert_eq!(
            step,
            WatchStep::Start {
                id: 3,
                title: "Book 3".to_owned(),
                total_bytes: Some(1_000),
            }
        );

        let (shown, step) = watch_step(Some(3), &[row(3, DownloadState::Running)]);
        assert_eq!(shown, Some(3));
        assert!(matches!(
            step,
            WatchStep::Progress {
                id: 3,
                bytes: 30,
                total_bytes: Some(1_000)
            }
        ));

        // An HTTP row is followed too: the service is also the partial wake
        // lock that keeps the radio from parking with the screen off, and a
        // backgrounded WebView must not be the only thing advancing the shade.
        let mut book = row(4, DownloadState::Running);
        book.md5 = "d41d8cd98f00b204".to_owned();
        assert_eq!(
            watch_step(None, &[book]),
            (
                Some(4),
                WatchStep::Start {
                    id: 4,
                    title: "Book 4".to_owned(),
                    total_bytes: Some(1_000),
                }
            )
        );
    }

    #[test]
    fn a_lifecycle_detail_round_trips() {
        let report: ActionReport =
            serde_json::from_str(r#"{"action":"battery","downloadId":7,"detail":"restricted"}"#)
                .expect("parse action");
        assert_eq!(report.action, Action::Battery);
        assert_eq!(report.detail.as_deref(), Some("restricted"));
    }

    #[test]
    fn the_watcher_finishes_or_stops_the_row_it_follows() {
        let mut completed = row(3, DownloadState::Completed);
        completed.book_id = Some(9);
        assert_eq!(
            watch_step(Some(3), &[completed]),
            (
                None,
                WatchStep::Finish {
                    title: "Book 3".to_owned(),
                    in_library: true,
                }
            )
        );

        for state in [DownloadState::Cancelled, DownloadState::Failed] {
            assert_eq!(
                watch_step(Some(3), &[row(3, state)]),
                (None, WatchStep::Stop),
                "{state:?}"
            );
        }
        assert_eq!(watch_step(Some(3), &[]), (None, WatchStep::Stop));
    }
}
