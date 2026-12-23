//! The shell half of the alignment foreground-service seam (ADR 0012).
//!
//! Alignment is tens of minutes of inference. Android freezes a backgrounded
//! process, so the clock stops the moment the person leaves the app unless a
//! foreground service holds the CPU. This module is the Rust half: it starts,
//! feeds and stops `AlignService` through the Kotlin `AlignPlugin`, and the
//! shade's Stop button comes back through [`Java_app_pocketlibrary_AlignBridge_onAction`].
//!
//! The service holds no alignment state. [`view`] derives every word of the
//! notification from [`AlignQueue`](crate::align_queue::AlignQueue) — the same
//! worker the page sees — so a background start never asks the WebView for
//! `align_status`, and a destroyed page cannot leave the shade describing work
//! that has stopped. The service is a view of the queue, exactly as the download
//! service is a view of the download rows.
//!
//! The supervisor thread is spawned when the worker takes its first job
//! ([`crate::align_queue::AlignQueue`] calls [`watch`]); it polls the queue once
//! a second, updates the notification, re-arms the service every thirty seconds
//! (a system or OEM kill must not end alignment silently), and stops it when
//! the queue drains, pauses or is stopped. Pausing from the shade also pauses
//! the queue, which is what stops the computation: the window in flight is
//! re-queued, not discarded.
//!
//! Desktop is a deliberate no-op: every command answers `Ok` so `cargo check`,
//! the web build and the browser mock stay green without a phone.

#[cfg(target_os = "android")]
use std::collections::HashMap;
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "android")]
use std::time::Duration;

#[cfg(any(target_os = "android", test))]
use serde::Deserialize;

use tauri::AppHandle;
#[cfg(target_os = "android")]
use tauri::Manager;

#[cfg(any(target_os = "android", test))]
mod view;

#[cfg(any(target_os = "android", test))]
use view::{AlignView, ServiceStep, compose, progress, service_step};

/// The service's command names as the Kotlin `AlignPlugin` declares them.
#[cfg(target_os = "android")]
const START: &str = "startAlign";
#[cfg(target_os = "android")]
const UPDATE: &str = "updateAlign";
#[cfg(target_os = "android")]
const STOP: &str = "stopAlign";
#[cfg(target_os = "android")]
const BATTERY: &str = "batteryState";

/// Below this charge, and not charging, alignment waits for the person.
///
/// It is a phone doing minutes of inference; a Book that finishes at 4% has
/// cost more than it is worth. Fifteen percent is the point the system itself
/// starts asking the person to charge.
#[cfg(any(target_os = "android", test))]
const LOW_BATTERY_PERCENT: i32 = 15;

/// How many one-second polls between battery checks and service re-arms.
#[cfg(target_os = "android")]
const CHECK_TICKS: u32 = 30;

/// What the battery query answer looks like on the wire.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
struct BatteryReport {
    /// Charge remaining, 0..=100.
    level: i32,
    charging: bool,
}

#[cfg(any(target_os = "android", test))]
impl BatteryReport {
    /// Whether alignment should wait. Charging always wins: a phone on a cable
    /// at 4% is about to be at 20% and the person asked for this work.
    fn pauses(self) -> bool {
        !self.charging && self.level < LOW_BATTERY_PERCENT
    }
}

/// What the service or the person chose in the shade.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Action {
    /// The Stop button: pause the queue now, keep every queued window.
    Pause,
    /// The system's foreground-service allowance ran out.
    Timeout,
    /// Android refused the notification while the app was in the background.
    Refused,
    /// The task was swiped away; the service kept alignment alive.
    TaskRemoved,
    /// The partial wake lock could not be held; the CPU may now sleep.
    WakeLockLost,
    /// The system destroyed the service while work was still queued.
    ServiceLost,
}

#[cfg(any(target_os = "android", test))]
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Pause => "paused from the notification",
            Self::Timeout => "stopped at Android's foreground-service limit",
            Self::Refused => "deferred because Android refused a background notification",
            Self::TaskRemoved => "kept running after the task was removed",
            Self::WakeLockLost => "could not hold the partial wake lock",
            Self::ServiceLost => "lost its foreground service",
        }
    }

    fn event(self) -> &'static str {
        match self {
            Self::Pause => "align.paused",
            Self::Timeout => "align.timeout",
            Self::Refused => "align.service_refused",
            Self::TaskRemoved => "align.task_removed",
            Self::WakeLockLost => "align.wake_lock_lost",
            Self::ServiceLost => "align.service_lost",
        }
    }

    /// Whether the queue must pause. Only the two cases where work has to stop
    /// do; a swipe, a lost lock, a lost service and a background refusal leave
    /// the queue alone, and the supervisor keeps re-arming the service.
    fn pauses_the_queue(self) -> bool {
        matches!(self, Self::Pause | Self::Timeout)
    }
}

#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ActionReport {
    action: Action,
    /// Extra context for lifecycle reports.
    #[serde(default)]
    detail: Option<String>,
}

/// True while the supervisor wants the process alive for alignment.
///
/// The event loop reads this before honouring the activity's exit on a swipe:
/// without it Android would kill the process, and the queue file would only be
/// resumed at the next launch.
#[cfg(target_os = "android")]
static WANTED: AtomicBool = AtomicBool::new(false);
/// The app handle the JNI callback uses to reach managed state.
#[cfg(target_os = "android")]
static APP_HANDLE: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub(crate) fn install(app: AppHandle) {
    let _ = APP_HANDLE.set(app);
}

/// True while a swipe must not take the process down.
#[cfg(target_os = "android")]
pub(crate) fn active() -> bool {
    WANTED.load(Ordering::SeqCst)
}

#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
pub(crate) fn active() -> bool {
    false
}

/// Supervise the service from the queue, never from the page.
///
/// Called whenever the worker takes a job. The first caller wins; a second job
/// during the same pass is already covered by the running supervisor.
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
    // The worker has taken a job, so a swipe in the second before the first
    // poll must keep the process for it; the supervisor clears this if the
    // service turns out not to be wanted.
    WANTED.store(true, Ordering::SeqCst);

    std::thread::spawn(move || {
        let mut started = false;
        let mut shown: Option<AlignView> = None;
        let mut ticks: u32 = 0;
        let mut titles: HashMap<i64, String> = HashMap::new();
        let mut battery = None;
        let mut unreachable = false;
        let mut deferred = false;

        loop {
            std::thread::sleep(Duration::from_secs(1));

            let Some(queue) = app.try_state::<crate::align_queue::AlignQueue>() else {
                break;
            };
            let status = queue.status();
            let worker_active = queue.worker_active();
            let title = status
                .queue
                .current_book_id
                .map(|book_id| title_of(&app, book_id, &mut titles));
            let wanted = compose(
                &status.queue,
                &status.model,
                title.as_deref(),
                worker_active,
            );
            // Between two jobs `running` is false for a fraction of a second
            // and the queue has no current item, so a fresh view would flicker
            // from "Window 4 of 6" to "Chapter 4 of 6" and back. Keep the last
            // words until the next job is really in flight.
            let wanted = match (&status.queue.running, &shown) {
                (false, Some(previous)) if wanted.is_some() => Some(previous.clone()),
                _ => wanted,
            };

            let Some(view) = wanted else {
                if started {
                    let _ = tauri::async_runtime::block_on(send(&app, STOP, serde_json::json!({})));
                }
                WANTED.store(false, Ordering::SeqCst);
                break;
            };

            // Reading the battery is a system service, not a WebView call, and
            // it is cheap; every thirty seconds is enough for a guard.
            if ticks.is_multiple_of(CHECK_TICKS) {
                battery = tauri::async_runtime::block_on(battery_state(&app))
                    .ok()
                    .or(battery);
                if battery.is_some_and(BatteryReport::pauses) {
                    let level = battery.map(|report| report.level).unwrap_or(0);
                    crate::log_diag(
                        &app,
                        Level::Info,
                        "align.battery_paused",
                        &format!("alignment waits for a charge ({level}%, not charging)"),
                    );
                    // The same pause the shade's Stop uses: the window in
                    // flight is re-queued and Resume continues it. There is no
                    // background monitor to resume automatically, because the
                    // service that would run it is exactly what just stopped.
                    queue.set_paused(true);
                    let _ = tauri::async_runtime::block_on(send(&app, STOP, serde_json::json!({})));
                    WANTED.store(false, Ordering::SeqCst);
                    break;
                }
            }

            WANTED.store(true, Ordering::SeqCst);
            // A refused notification is not a permanent latch: the service
            // was stopped, so keep re-arming it every thirtieth tick. The
            // tap-time command defers while Android forbids a background
            // start; the next foreground resume starts it.
            // A service the system destroyed must not end alignment
            // silently, so every thirtieth tick sends an idempotent START
            // that recreates the notification and retakes the lock.
            let step = if started && ticks.is_multiple_of(CHECK_TICKS) {
                ServiceStep::Start
            } else {
                service_step(started, Some(&view), shown.as_ref())
            };
            match step {
                ServiceStep::Start | ServiceStep::Update => {
                    let command = if step == ServiceStep::Start {
                        START
                    } else {
                        UPDATE
                    };
                    let payload = if command == START {
                        serde_json::json!({
                            "title": &view.title,
                            "detail": &view.detail,
                            "progress": progress(&view),
                        })
                    } else {
                        serde_json::json!({
                            "detail": &view.detail,
                            "progress": progress(&view),
                        })
                    };
                    match tauri::async_runtime::block_on(send(&app, command, payload)) {
                        Ok(was_deferred) => {
                            if was_deferred {
                                if !deferred {
                                    crate::log_diag(
                                        &app,
                                        Level::Info,
                                        "align.service_deferred",
                                        "Android deferred the background notification; it starts when the app returns to the foreground",
                                    );
                                    deferred = true;
                                }
                            } else {
                                if deferred || !started {
                                    crate::log_diag(
                                        &app,
                                        Level::Info,
                                        "align.service_started",
                                        "alignment is running in the foreground service",
                                    );
                                }
                                deferred = false;
                            }
                            started = true;
                            shown = Some(view.clone());
                            unreachable = false;
                        }
                        Err(error) if !unreachable => {
                            unreachable = true;
                            crate::log_diag(
                                &app,
                                Level::Warn,
                                "align.service_unreachable",
                                &format!(
                                    "the alignment service could not be started: {}",
                                    error.code
                                ),
                            );
                        }
                        Err(_) => {}
                    }
                }
                ServiceStep::Stop => {
                    let _ = tauri::async_runtime::block_on(send(&app, STOP, serde_json::json!({})));
                    WANTED.store(false, Ordering::SeqCst);
                    break;
                }
                ServiceStep::Idle => {}
            }

            ticks = ticks.wrapping_add(1);
        }

        WANTED.store(false, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
        // A job taken in the gap between the last poll and the store above saw
        // `RUNNING` set and skipped its own spawn. Without this restart that
        // job would run with no notification and no wake lock, which is the
        // one failure this slice exists to prevent.
        let restart = app
            .try_state::<crate::align_queue::AlignQueue>()
            .is_some_and(|queue| {
                let state = queue.snapshot();
                queue.worker_active() && !state.paused && !state.stopped && state.running
            });
        if restart {
            watch(app);
        }
    });
}

/// Desktop has no foreground service and needs none: the worker is in-process
/// and the browser mock never reaches this module.
#[cfg(not(target_os = "android"))]
pub(crate) fn watch(_app: AppHandle) {}

/// The Book's title, cached per process: a notification is not a reason to
/// query the catalog once a second for the same row.
#[cfg(target_os = "android")]
fn title_of(app: &AppHandle, book_id: i64, titles: &mut HashMap<i64, String>) -> String {
    if let Some(title) = titles.get(&book_id) {
        return title.clone();
    }
    let title = app
        .try_state::<pocketlibrary_core::Api>()
        .and_then(|api| api.book(book_id).ok())
        .map(|book| book.title)
        .unwrap_or_default();
    titles.insert(book_id, title.clone());
    title
}

/// Ask the Kotlin plugin for the battery once; a missing answer is not a reason
/// to stop work, because the guard is a courtesy, not a lock.
#[cfg(target_os = "android")]
async fn battery_state(app: &AppHandle) -> Result<BatteryReport, pocketlibrary_core::ApiError> {
    use tauri::plugin::mobile::PluginInvokeError;

    let handle = app
        .try_state::<android::AndroidAlign>()
        .map(|state| state.0.clone())
        .ok_or_else(|| {
            crate::api_error(
                "align_service_unavailable",
                "The Android alignment service is unavailable.",
            )
        })?;
    handle
        .run_mobile_plugin_async::<BatteryReport>(BATTERY, serde_json::json!({}))
        .await
        .map_err(|error: PluginInvokeError| match error {
            PluginInvokeError::InvokeRejected(response) => crate::api_error(
                "align_service_failed",
                response
                    .message
                    .unwrap_or_else(|| "The battery could not be read.".to_owned()),
            ),
            other => crate::api_error(
                "align_service_failed",
                format!("The battery could not be read: {other}"),
            ),
        })
}

/// Forward one command to the Kotlin plugin.
#[cfg(target_os = "android")]
async fn send(
    app: &AppHandle,
    command: &str,
    payload: serde_json::Value,
) -> Result<bool, pocketlibrary_core::ApiError> {
    use tauri::plugin::mobile::PluginInvokeError;

    let handle = app
        .try_state::<android::AndroidAlign>()
        .map(|state| state.0.clone())
        .ok_or_else(|| {
            crate::api_error(
                "align_service_unavailable",
                "The Android alignment service is unavailable.",
            )
        })?;

    handle
        .run_mobile_plugin_async::<serde_json::Value>(command, payload)
        .await
        .map(|reply| {
            reply
                .get("deferred")
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
        })
        .map_err(|error| match error {
            PluginInvokeError::InvokeRejected(response) => crate::logged_error(
                "align_service_failed",
                response
                    .message
                    .unwrap_or_else(|| "The alignment service did not answer.".to_owned()),
                response.code.unwrap_or_else(|| "alignService".to_owned()),
            ),
            other => crate::logged_error(
                "align_service_failed",
                "The alignment service did not answer.",
                other,
            ),
        })
}

/// Desktop: no foreground service, so every command is a no-op.
#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
async fn send(
    _app: &AppHandle,
    _command: &str,
    _payload: serde_json::Value,
) -> Result<bool, pocketlibrary_core::ApiError> {
    Ok(false)
}

/// Receive one notification or lifecycle decision from the Kotlin service.
///
/// Called on the service's main thread through JNI, so the queue's lock and
/// `queue.json` stay off it. A panic across `extern "system"` aborts the
/// process, so the body is contained.
#[cfg(target_os = "android")]
fn on_action(payload: &str) {
    use pocketlibrary_core::diagnostics::Level;

    let result = std::panic::catch_unwind(|| {
        let Ok(report) = serde_json::from_str::<ActionReport>(payload) else {
            return;
        };
        let Some(app) = APP_HANDLE.get() else {
            return;
        };
        let action = report.action;
        let detail = match report.detail.as_deref() {
            Some(detail) => format!(": {detail}"),
            None => String::new(),
        };
        if !action.pauses_the_queue() {
            crate::log_diag(
                app,
                if matches!(
                    action,
                    Action::Refused | Action::WakeLockLost | Action::ServiceLost
                ) {
                    Level::Warn
                } else {
                    Level::Info
                },
                action.event(),
                &format!("alignment {}{detail}", action.label()),
            );
            // Refused is only a warning: the watcher keeps re-arming the
            // service, and a foreground resume can start it again.
            return;
        }

        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Some(queue) = app.try_state::<crate::align_queue::AlignQueue>() {
                // Pause, not stop: the notification is allowed to stop the
                // work, never to throw the queue away.
                queue.set_paused(true);
            }
            crate::log_diag(
                &app,
                Level::Info,
                action.event(),
                &format!("alignment {}{detail}", action.label()),
            );
        });
    });
    if result.is_err() {
        eprintln!("pocketlibrary: alignment action could not be handled");
    }
}

/// JNI entry point for `AlignBridge.onAction(String)`.
///
/// The symbol must match the Kotlin object's package and method exactly. The
/// Rust `cdylib` is already loaded by Tauri's `Rust` object in the app
/// classloader, which is the same classloader the service uses.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_AlignBridge_onAction(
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

    /// The registered Kotlin bridge. Kept in app state so the supervisor can
    /// reach it without a page.
    pub struct AndroidAlign(pub PluginHandle<Wry>);

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry, ()>::new("pocketlibrary-align")
            .setup(|app, api| {
                let handle = api.register_android_plugin("app.pocketlibrary", "AlignPlugin")?;
                app.manage(AndroidAlign(handle));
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
            serde_json::from_str(r#"{"action":"pause"}"#).expect("parse action");
        assert_eq!(report.action, Action::Pause);
        assert!(report.action.pauses_the_queue());
    }

    #[test]
    fn a_lifecycle_report_never_throws_the_queue_away() {
        for action in [
            Action::Refused,
            Action::TaskRemoved,
            Action::WakeLockLost,
            Action::ServiceLost,
        ] {
            assert!(!action.pauses_the_queue(), "{action:?}");
        }
        assert!(Action::Timeout.pauses_the_queue(), "the work must stop");
    }

    #[test]
    fn the_battery_guard_spares_a_charging_phone_and_a_healthy_one() {
        assert!(
            BatteryReport {
                level: 8,
                charging: false
            }
            .pauses()
        );
        assert!(
            !BatteryReport {
                level: 8,
                charging: true
            }
            .pauses()
        );
        assert!(
            !BatteryReport {
                level: 80,
                charging: false
            }
            .pauses()
        );
        assert!(
            !BatteryReport {
                level: LOW_BATTERY_PERCENT,
                charging: false
            }
            .pauses()
        );
    }
}
