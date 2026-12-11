//! The shell half of the pack foreground-service seam (spec: tap-first
//! downloads, foreground service, connectivity bridge).
//!
//! Started pack downloads outlive the Assets screen: a `dataSync`
//! foreground service shows progress with Pause/Cancel, modelled on
//! `download_service` and `align_foreground`. As there, the Kotlin service
//! is only a *view* of pack state — [`state`] owns every decision (may this
//! pack move bytes on this connection? has the person stopped it? which
//! pack runs next?) and this module owns the threads, the JNI bridges and
//! the transfers.
//!
//! A transfer delegates to the bundle's existing resolver
//! (`align_assets::ensure_bundle`, `spine_assets::ensure_models`), which
//! owns the shared Range-resume fetcher in `packs` and the atomic install.
//! The supervisor cancels by setting the resolver's cancel atomic (the
//! fetcher keeps its hash-keyed `.part`), and reads progress from the
//! resolver's atomic. Both resolvers fetch their project-hosted pack
//! (tickets 03 and 06) with cancel + progress wired through the same seam.
//!
//! Connectivity arrives from the Kotlin `ConnectivityManager` callback
//! through `PackBridge.onConnectivity`: metered, unmetered, lost, regained.
//! Nothing auto-starts on metered, and nothing auto-resumes except a
//! download the person explicitly tapped (see `state`).
//!
//! Desktop has no foreground service and no network callback: commands run
//! the same supervisor (booting as unmetered), service sends are no-ops,
//! and `cargo check` plus the browser mock stay green without a phone.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use tauri::{AppHandle, Manager};

#[cfg(target_os = "android")]
use std::time::Duration;

#[cfg(any(target_os = "android", test))]
use serde::Deserialize;

use pocketlibrary_core::ApiError;

mod state;

use state::{CatalogEntry, Connectivity, Effect, PackStatus, SupervisorState};
#[cfg(target_os = "android")]
use state::{ServiceStep, ServiceView, compose, service_step};

/// Spine installed-basis bytes: the sum of the four pinned files in
/// `spine_assets::SPINE_MODELS`, imported from that module (ticket 06) so
/// the catalog cannot drift from the pins.
const SPINE_TOTAL_BYTES: u64 = crate::spine_assets::TOTAL_INSTALLED_BYTES;

/// Spine wire bytes: the single hosted pack archive's pinned size
/// (`spine_assets::PACK_BYTES`, ticket 06) — imported, not copied, so the
/// catalog cannot drift from the pin the fetcher verifies against.
const SPINE_DOWNLOAD_BYTES: u64 = crate::spine_assets::PACK_BYTES;

/// Align wire bytes: the single hosted pack archive's pinned size
/// (`align_assets::PACK_BYTES`, ticket 03) — imported, not copied, so the
/// catalog cannot drift from the pin the fetcher verifies against.
const ALIGN_DOWNLOAD_BYTES: u64 = crate::align_assets::PACK_BYTES;

/// The packs the Assets page can offer, in display order (the smaller
/// spine pack first, matching the page copy in the audit). Bundle ids and
/// the align total come from the bundle modules' own public pins.
fn catalog() -> Vec<CatalogEntry> {
    vec![
        CatalogEntry {
            bundle_id: crate::spine_service::BUNDLE_ID.to_owned(),
            title: "Spine art models".to_owned(),
            total_bytes: SPINE_TOTAL_BYTES,
            download_bytes: SPINE_DOWNLOAD_BYTES,
        },
        CatalogEntry {
            bundle_id: crate::align_assets::BUNDLE_ID.to_owned(),
            title: "Narration alignment model".to_owned(),
            total_bytes: crate::align_assets::AlignModelStatus::ready().total_bytes,
            download_bytes: ALIGN_DOWNLOAD_BYTES,
        },
    ]
}

/// Android boots unclassified until the network callback reports or a
/// `refreshConnectivity` snapshot pulls it; desktop boots unmetered,
/// because tap-first metering is an Android data-cost concern.
fn initial_connectivity() -> Connectivity {
    #[cfg(target_os = "android")]
    {
        Connectivity::Unknown
    }
    #[cfg(not(target_os = "android"))]
    {
        Connectivity::Unmetered
    }
}

/// The managed supervisor: the pure state behind a lock, plus the app-data
/// root the resolvers install under.
pub struct PackSupervisor {
    data_dir: PathBuf,
    state: Mutex<SupervisorState>,
}

impl PackSupervisor {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            state: Mutex::new(SupervisorState::new(catalog(), initial_connectivity())),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SupervisorState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Installed check for one pack, from disk (and, for spine, its service
/// status — see below). Never touches the network.
fn pack_installed(app: &AppHandle, data_dir: &std::path::Path, bundle_id: &str) -> bool {
    if bundle_id == crate::align_assets::BUNDLE_ID {
        crate::align_assets::bundle_ready(data_dir)
    } else if bundle_id == crate::spine_service::BUNDLE_ID {
        // `SpineService::status` is a read-only filesystem check (ticket
        // 06): it reports "ready"/"bundled" once the verified cache is on
        // disk, installs nothing, and is exactly what this caller wants.
        app.try_state::<crate::spine_service::SpineService>()
            .is_some_and(|service| {
                let models = service.status().models;
                models == "ready" || models == "bundled"
            })
    } else {
        false
    }
}

fn installed_map(app: &AppHandle, sup: &PackSupervisor) -> HashMap<String, bool> {
    catalog()
        .iter()
        .map(|entry| {
            (
                entry.bundle_id.clone(),
                pack_installed(app, &sup.data_dir, &entry.bundle_id),
            )
        })
        .collect()
}

fn statuses(app: &AppHandle) -> Result<Vec<PackStatus>, ApiError> {
    let sup = app
        .try_state::<PackSupervisor>()
        .ok_or_else(|| crate::api_error("packs_unavailable", "Pack downloads are unavailable."))?;
    let installed = installed_map(app, &sup);
    // The supervisor's catalog is built once at construction; the lock is
    // held only for the pure projection, never across the disk checks above.
    let state = sup.lock();
    Ok(state.statuses(|entry| installed[&entry.bundle_id]))
}

fn status_one(app: &AppHandle, bundle_id: &str) -> Result<PackStatus, ApiError> {
    statuses(app).map(|rows| {
        rows.into_iter()
            .find(|row| row.bundle_id == bundle_id)
            .ok_or_else(|| {
                crate::api_error(
                    "pack_unknown",
                    format!("Unknown model download: {bundle_id}"),
                )
            })
    })?
}

/// Every pinned pack's state, for the Assets page and Settings. Missing-ness
/// is re-derived from disk on every call — no persisted flags — so an
/// upgrade over installed packs costs zero network and shows `ready`.
#[tauri::command]
pub async fn pack_status(app: AppHandle) -> Result<Vec<PackStatus>, ApiError> {
    // While unclassified, pull a fresh snapshot first: the page polls
    // this every 450 ms, so each poll retries a callback that may
    // never have fired instead of parking the gate forever.
    refresh_connectivity_if_unknown(&app).await;
    crate::blocking(move || statuses(&app)).await
}

/// The person's tap on Download for one pack. `allow_metered` is the
/// sized override ("Download anyway · 61 MB"); without it a metered
/// connection parks the pack in `waitingForWifi` and moves no bytes.
/// This command is the only place download intent is ever created.
#[tauri::command]
pub async fn pack_download(
    app: AppHandle,
    bundle_id: String,
    allow_metered: bool,
) -> Result<PackStatus, ApiError> {
    {
        // Managed in `run()` setup before any command can run; an absent
        // supervisor is a shell wiring bug, reported user-safely.
        let sup = app.try_state::<PackSupervisor>().ok_or_else(|| {
            crate::api_error("packs_unavailable", "Pack downloads are unavailable.")
        })?;
        sup.lock()
            .start(&bundle_id, allow_metered)
            .map_err(|error| crate::api_error("pack_unknown", error))?;
    }
    // Resolve an unclassified connection before coordinating, so the
    // first tick spends on the real classification, not boot Unknown.
    refresh_connectivity_if_unknown(&app).await;
    coordinate(&app);
    // Announce immediately, from the tap's own foreground context: the
    // platform only lets a foreground service start around a visible
    // user action, and the watcher (below) is a re-arm, not the first word.
    #[cfg(target_os = "android")]
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            announce(&app).await;
        });
    }
    watch(app.clone());
    let bundle_id = bundle_id.clone();
    crate::blocking(move || status_one(&app, &bundle_id)).await
}

/// The person's tap on Pause: stop now, keep the `.part`, and do not
/// auto-resume on the next network change.
#[tauri::command]
pub async fn pack_pause(app: AppHandle, bundle_id: String) -> Result<PackStatus, ApiError> {
    stop_pack(&app, &bundle_id)?;
    let bundle_id = bundle_id.clone();
    crate::blocking(move || status_one(&app, &bundle_id)).await
}

/// The person's tap on Cancel: stop now and withdraw intent entirely.
/// Like pause it keeps the `.part` (cancelling a fetch never deletes
/// resumable bytes); the next Download tap resumes from it.
#[tauri::command]
pub async fn pack_cancel(app: AppHandle, bundle_id: String) -> Result<PackStatus, ApiError> {
    stop_pack(&app, &bundle_id)?;
    let bundle_id = bundle_id.clone();
    crate::blocking(move || status_one(&app, &bundle_id)).await
}

fn stop_pack(app: &AppHandle, bundle_id: &str) -> Result<(), ApiError> {
    let sup = app
        .try_state::<PackSupervisor>()
        .ok_or_else(|| crate::api_error("packs_unavailable", "Pack downloads are unavailable."))?;
    sup.lock()
        .stop(bundle_id)
        .map(|_| ())
        .map_err(|error| crate::api_error("pack_unknown", error))
}

/// Start the next eligible pack when the one-at-a-time slot is free.
/// Called from every place eligibility can change: a tap, a transfer
/// finishing, a connectivity change, and each watcher tick.
fn coordinate(app: &AppHandle) {
    let next = {
        let Some(sup) = app.try_state::<PackSupervisor>() else {
            return;
        };
        sup.lock().next_to_start()
    };
    if let Some(bundle_id) = next {
        spawn_transfer(app, &bundle_id);
    }
}

/// Run one pack's resolver on a blocking thread. The resolver owns the
/// fetcher (`.part` retention, Range resume, hash retry-once, storage
/// guard) and the atomic install; this function translates its verdict
/// back into supervisor state and kicks the spine queue once every pack
/// is in, so queued spines generate without a relaunch — but never
/// before the last download finishes (ticket 10).
fn spawn_transfer(app: &AppHandle, bundle_id: &str) {
    let (data_dir, cancel, progress) = {
        let Some(sup) = app.try_state::<PackSupervisor>() else {
            return;
        };
        let mut state = sup.lock();
        state.mark_running(bundle_id);
        let Some(runtime) = state.runtime(bundle_id) else {
            return;
        };
        (
            sup.data_dir.clone(),
            runtime.cancel.clone(),
            runtime.progress.clone(),
        )
    };

    let app_for_transfer = app.clone();
    let bundle_id = bundle_id.to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let app = &app_for_transfer;
        let result = ensure_pack(&data_dir, &bundle_id, &cancel, &progress);
        let installed = pack_installed(&app, &data_dir, &bundle_id);
        if let Some(sup) = app.try_state::<PackSupervisor>() {
            sup.lock().transfer_finished(&bundle_id, result, installed);
        }
        if installed {
            if bundle_id == crate::spine_service::BUNDLE_ID {
                // Invalidate the cached model slot (ticket 06) so the
                // worker re-derives readiness from the filesystem.
                if let Some(service) = app.try_state::<crate::spine_service::SpineService>() {
                    service.invalidate_models();
                }
            }
            // Kick the spine queue only once every pack is in: a spine
            // install alone must not start generation while align is
            // still downloading (ticket 10; the worker also refuses
            // until the align pack is installed). An align install
            // always kicks — the worker parks again until the spine
            // pack lands, and that install kicks once more.
            let align_ready = crate::align_assets::model_paths(&data_dir).is_some();
            if align_ready || bundle_id == crate::align_assets::BUNDLE_ID {
                if let Some(queue) = app.try_state::<crate::spine_queue::SpineQueue>() {
                    queue.kick();
                }
            }
        }
        coordinate(&app);
    });
    watch(app.clone());
}

/// The transfer itself, behind the resolvers' existing entry points. Both
/// resolvers take the supervisor's cancel switch and progress counter.
fn ensure_pack(
    data_dir: &std::path::Path,
    bundle_id: &str,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<(), String> {
    if bundle_id == crate::align_assets::BUNDLE_ID {
        crate::align_assets::ensure_bundle(data_dir, cancel, progress).map(|_| ())
    } else if bundle_id == crate::spine_service::BUNDLE_ID {
        crate::spine_assets::ensure_models(data_dir, cancel, progress).map(|_| ())
    } else {
        Err(format!("unknown pack {bundle_id}"))
    }
}

/// True while a pack transfer is running. The event loop reads this
/// before honouring the exit a swipe would otherwise cause, exactly as
/// it does for downloads and alignment.
#[cfg(target_os = "android")]
pub(crate) fn transfer_active(app: &AppHandle) -> bool {
    let Some(sup) = app.try_state::<PackSupervisor>() else {
        return false;
    };
    let state = sup.lock();
    state.catalog().iter().any(|entry| {
        state
            .runtime(&entry.bundle_id)
            .is_some_and(|runtime| runtime.running)
    })
}

#[cfg(not(target_os = "android"))]
pub(crate) fn transfer_active(_app: &AppHandle) -> bool {
    false
}

/// The service's command names as the Kotlin `PackPlugin` declares them.
#[cfg(target_os = "android")]
const REFRESH: &str = "refreshConnectivity";
#[cfg(target_os = "android")]
const START: &str = "startPack";
#[cfg(target_os = "android")]
const PROGRESS: &str = "updatePackProgress";
#[cfg(target_os = "android")]
const FINISH: &str = "finishPack";
#[cfg(target_os = "android")]
const STOP: &str = "stopPack";

/// The app handle the JNI callbacks use to reach managed state.
#[cfg(target_os = "android")]
static APP_HANDLE: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
static REFUSED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "android")]
pub(crate) fn install(app: AppHandle) {
    let _ = APP_HANDLE.set(app);
}

#[cfg(target_os = "android")]
fn view_payload(view: &ServiceView) -> serde_json::Value {
    serde_json::json!({
        "bundleId": view.bundle_id,
        "title": view.title,
        "bytes": view.bytes,
        "totalBytes": view.total_bytes,
        "detail": view.detail.clone().unwrap_or_default(),
        "waiting": view.waiting,
    })
}

/// Send the current service view's START now, from the tap that created
/// the intent. Best effort: the watcher re-arms it every tick, and a
/// refusal here (Android's background-start rules) is logged by the
/// watcher's unreachable path rather than failing the tap.
#[cfg(target_os = "android")]
async fn announce(app: &AppHandle) {
    let Some(view) = current_view(app) else {
        return;
    };
    let _ = send(app, START, view_payload(&view)).await;
}

#[cfg(target_os = "android")]
fn current_view(app: &AppHandle) -> Option<ServiceView> {
    let sup = app.try_state::<PackSupervisor>()?;
    let installed = installed_map(app, &sup);
    let state = sup.lock();
    compose(&state, |entry| installed[&entry.bundle_id])
}

/// Finish/failure lines the watcher still owes, with their messages.
/// A pack installed by this supervisor's transfer announces "{title}
/// ready."; a failed one announces a retryable line. Packs installed by
/// any other path owe nothing (`state` only flags its own transfers).
#[cfg(target_os = "android")]
fn pending_finishes(app: &AppHandle) -> Vec<(String, String)> {
    let Some(sup) = app.try_state::<PackSupervisor>() else {
        return Vec::new();
    };
    let installed = installed_map(app, &sup);
    let state = sup.lock();
    state
        .catalog()
        .iter()
        .filter_map(|entry| {
            state
                .finish_pending(&entry.bundle_id, installed[&entry.bundle_id])
                .then(|| {
                    let message = if installed[&entry.bundle_id] {
                        format!("{} ready.", entry.title)
                    } else {
                        format!("{} download failed — tap to retry.", entry.title)
                    };
                    (entry.bundle_id.clone(), message)
                })
        })
        .collect()
}

/// Supervise the service from pack state, never from the page.
///
/// Modelled on `download_service::watch`: spawned when a transfer starts,
/// polls once a second, sends the composed view, re-arms with an
/// idempotent START every thirty seconds (a system or OEM kill must not
/// end a download silently), reports each transfer's finish or failure
/// once, and stops the service when no pack is running or waiting. While
/// it runs it also re-runs the coordinator, so a pack whose network came
/// back resumes even if no callback lands.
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
    REFUSED.store(false, Ordering::SeqCst);

    std::thread::spawn(move || {
        let mut started = false;
        let mut shown: Option<ServiceView> = None;
        let mut ticks: u32 = 0;
        let mut unreachable = false;

        loop {
            std::thread::sleep(Duration::from_secs(1));
            ticks = ticks.wrapping_add(1);

            for (bundle_id, message) in pending_finishes(&app) {
                let _ = tauri::async_runtime::block_on(send(
                    &app,
                    FINISH,
                    serde_json::json!({ "message": message }),
                ));
                if let Some(sup) = app.try_state::<PackSupervisor>() {
                    sup.lock().mark_finish_reported(&bundle_id);
                }
            }

            let view = current_view(&app);
            if REFUSED.load(Ordering::SeqCst) {
                // Android refused the notification: no wake lock, no
                // re-arm. The transfer continues in-process; the page
                // remains the progress surface.
                started = false;
                shown = None;
            } else {
                let step = if started && ticks.is_multiple_of(30) && view.is_some() {
                    ServiceStep::Start
                } else {
                    service_step(started, view.as_ref(), shown.as_ref())
                };
                match step {
                    ServiceStep::Start | ServiceStep::Update => {
                        let command = if step == ServiceStep::Start {
                            START
                        } else {
                            PROGRESS
                        };
                        match tauri::async_runtime::block_on(send(
                            &app,
                            command,
                            view_payload(view.as_ref().expect("step has a view")),
                        )) {
                            Ok(()) => {
                                started = true;
                                shown = view.clone();
                                unreachable = false;
                            }
                            Err(error) if !unreachable => {
                                unreachable = true;
                                crate::log_diag(
                                    &app,
                                    Level::Warn,
                                    "pack.service_unreachable",
                                    &format!(
                                        "the pack service could not be started: {}",
                                        error.code
                                    ),
                                );
                            }
                            Err(_) => {}
                        }
                    }
                    ServiceStep::Stop => {
                        let _ =
                            tauri::async_runtime::block_on(send(&app, STOP, serde_json::json!({})));
                        started = false;
                        shown = None;
                    }
                    ServiceStep::Idle => {}
                }
            }

            if view.is_none() {
                coordinate(&app);
                if current_view(&app).is_none() {
                    break;
                }
            } else {
                coordinate(&app);
            }
        }

        RUNNING.store(false, Ordering::SeqCst);
        // A tap in the gap between the last poll and the store above saw
        // RUNNING set and skipped its own spawn. Restart for it, exactly
        // as the alignment supervisor does.
        if current_view(&app).is_some() {
            watch(app);
        }
    });
}

/// Desktop has no foreground service: transfers and the coordinator still
/// run (from the commands and transfer finishes), only the watcher is out.
#[cfg(not(target_os = "android"))]
pub(crate) fn watch(_app: AppHandle) {}

/// Forward one command to the Kotlin plugin.
#[cfg(target_os = "android")]
async fn send(app: &AppHandle, command: &str, payload: serde_json::Value) -> Result<(), ApiError> {
    use tauri::plugin::mobile::PluginInvokeError;

    let handle = app
        .try_state::<android::AndroidPack>()
        .map(|state| state.0.clone())
        .ok_or_else(|| {
            crate::api_error(
                "pack_service_unavailable",
                "The Android pack service is unavailable.",
            )
        })?;

    handle
        .run_mobile_plugin_async::<serde_json::Value>(command, payload)
        .await
        .map(|_| ())
        .map_err(|error| match error {
            PluginInvokeError::InvokeRejected(response) => crate::logged_error(
                "pack_service_failed",
                response
                    .message
                    .unwrap_or_else(|| "The pack service did not answer.".to_owned()),
                response.code.unwrap_or_else(|| "packService".to_owned()),
            ),
            other => crate::logged_error(
                "pack_service_failed",
                "The pack service did not answer.",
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
) -> Result<(), ApiError> {
    Ok(())
}

/// Pull a fresh connectivity snapshot from Kotlin while the supervisor
/// has never been classified. The snapshot reports back through JNI
/// `on_connectivity` before the command resolves; the supervisor lock
/// is never held across the await, so it cannot deadlock. Kotlin
/// dedups unchanged classifications. Best effort: a refused pull
/// leaves Unknown and the next status poll retries.
#[cfg(target_os = "android")]
async fn refresh_connectivity_if_unknown(app: &AppHandle) {
    let unknown = app
        .try_state::<PackSupervisor>()
        .is_some_and(|sup| sup.lock().connectivity() == Connectivity::Unknown);
    if unknown {
        let _ = send(app, REFRESH, serde_json::json!({})).await;
    }
}

/// Desktop has no network callback and boots Unmetered: there is no
/// Unknown state to pull out of.
#[cfg(not(target_os = "android"))]
async fn refresh_connectivity_if_unknown(_app: &AppHandle) {}

/// What the person, or Android, chose in the shade.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Action {
    Pause,
    Cancel,
    Timeout,
    Refused,
    TaskRemoved,
    WakeLockLost,
    ServiceLost,
}

#[cfg(any(target_os = "android", test))]
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Pause => "paused from the notification",
            Self::Cancel => "cancelled from the notification",
            Self::Timeout => "stopped at Android's dataSync limit",
            Self::Refused => "stopped because Android refused the notification",
            Self::TaskRemoved => "kept running after the task was removed",
            Self::WakeLockLost => "could not hold the partial wake lock",
            Self::ServiceLost => "lost its foreground service",
        }
    }

    fn event(self) -> &'static str {
        match self {
            Self::Pause => "pack.paused",
            Self::Cancel => "pack.cancelled",
            Self::Timeout => "pack.timeout",
            Self::Refused => "pack.service_refused",
            Self::TaskRemoved => "pack.task_removed",
            Self::WakeLockLost => "pack.wake_lock_lost",
            Self::ServiceLost => "pack.service_lost",
        }
    }

    /// Whether this action withdraws download intent. Pause and Cancel
    /// both stop the transfer and block auto-resume (the `.part` is kept
    /// either way); a timeout stops it because Android is about to kill
    /// the service. Lifecycle reports never touch intent.
    fn stops_the_pack(self) -> bool {
        matches!(self, Self::Pause | Self::Cancel | Self::Timeout)
    }
}

/// Mirrors Kotlin's `PackAction` (camelCase on the wire).
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ActionReport {
    action: Action,
    /// Absent when the service had no pack to name.
    #[serde(default)]
    bundle_id: Option<String>,
    #[serde(default)]
    detail: Option<String>,
}

/// The connectivity payload from `PackBridge.onConnectivity`.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ConnectivityReport {
    online: bool,
    metered: bool,
}

#[cfg(any(target_os = "android", test))]
impl ConnectivityReport {
    fn connectivity(self) -> Connectivity {
        if !self.online {
            Connectivity::Offline
        } else if self.metered {
            Connectivity::Metered
        } else {
            Connectivity::Unmetered
        }
    }
}

/// Receive one notification action from the Kotlin service.
///
/// Called on the service's main thread through JNI, so the resolver and
/// the transfer threads stay off it: this only flips supervisor state
/// (which sets the running transfer's cancel atomic) and logs.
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
        let named = report
            .bundle_id
            .as_deref()
            .map(|id| format!("pack {id}"))
            .unwrap_or_else(|| "a pack".to_owned());
        let detail = match report.detail.as_deref() {
            Some(detail) => format!(": {detail}"),
            None => String::new(),
        };

        if action.stops_the_pack() {
            let app = app.clone();
            let bundle_id = report.bundle_id.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let (Some(sup), Some(bundle_id)) =
                    (app.try_state::<PackSupervisor>(), bundle_id.as_deref())
                {
                    let _ = sup.lock().stop(bundle_id);
                }
                crate::log_diag(
                    &app,
                    Level::Info,
                    action.event(),
                    &format!("{named} {}{detail}", action.label()),
                );
            });
            return;
        }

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
            &format!("{named} {}{detail}", action.label()),
        );
        if matches!(action, Action::Refused) {
            REFUSED.store(true, Ordering::SeqCst);
        }
    });
    if result.is_err() {
        eprintln!("pocketlibrary: pack action could not be handled");
    }
}

/// Receive one connectivity change from the Kotlin network callback.
///
/// Runs on the callback's binder thread with only the supervisor lock in
/// reach: a running transfer that the new connection blocks is cancelled
/// at once (its `.part` is kept by the fetcher), and regained unmetered
/// connectivity resumes every pack whose tap-intent survived.
#[cfg(target_os = "android")]
fn on_connectivity(payload: &str) {
    use pocketlibrary_core::diagnostics::Level;

    let result = std::panic::catch_unwind(|| {
        let Ok(report) = serde_json::from_str::<ConnectivityReport>(payload) else {
            return;
        };
        let Some(app) = APP_HANDLE.get() else {
            return;
        };
        let (previous, effect) = {
            let Some(sup) = app.try_state::<PackSupervisor>() else {
                return;
            };
            let mut state = sup.lock();
            let previous = state.connectivity();
            let effect = state.set_connectivity(report.connectivity());
            (previous, effect)
        };
        let now = report.connectivity();
        if now != previous {
            crate::log_diag(
                app,
                Level::Info,
                "pack.connectivity",
                &format!("connectivity {previous:?} -> {now:?}"),
            );
        }
        if effect == Effect::Coordinate {
            coordinate(app);
            watch(app.clone());
        }
    });
    if result.is_err() {
        eprintln!("pocketlibrary: connectivity change could not be handled");
    }
}

/// JNI entry point for `PackBridge.onAction(String)`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_PackBridge_onAction(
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

/// JNI entry point for `PackBridge.onConnectivity(String)`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_PackBridge_onConnectivity(
    mut env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    payload: jni::objects::JString<'_>,
) {
    let Ok(text) = env.get_string(&payload) else {
        return;
    };
    let text: String = text.into();
    on_connectivity(&text);
}

#[cfg(target_os = "android")]
mod android {
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{Manager, Wry};

    /// The registered Kotlin bridge. Kept in app state so commands and
    /// the watcher can reach it without a page.
    pub struct AndroidPack(pub PluginHandle<Wry>);

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry, ()>::new("pocketlibrary-packs")
            .setup(|app, api| {
                let handle = api.register_android_plugin("app.pocketlibrary", "PackPlugin")?;
                app.manage(AndroidPack(handle));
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
    use super::state::PackState as WirePackState;
    use super::*;

    #[test]
    fn the_catalog_names_the_two_pinned_packs() {
        let entries = catalog();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].bundle_id, crate::spine_service::BUNDLE_ID);
        assert_eq!(entries[1].bundle_id, crate::align_assets::BUNDLE_ID);
        // Installed-basis totals, from the audit's pinned file sizes.
        assert_eq!(entries[0].total_bytes, 41_229_063);
        assert_eq!(entries[1].total_bytes, 95_286_046);
        // Wire sizes the page quotes.
        assert_eq!(entries[0].download_bytes, crate::spine_assets::PACK_BYTES);
        assert_eq!(entries[1].download_bytes, crate::align_assets::PACK_BYTES);
    }

    #[test]
    fn a_notification_action_round_trips_through_the_wire_shape() {
        let report: ActionReport =
            serde_json::from_str(r#"{"action":"pause","bundleId":"spine-v1"}"#)
                .expect("parse action");
        assert_eq!(report.action, Action::Pause);
        assert_eq!(report.bundle_id.as_deref(), Some("spine-v1"));
        assert!(report.action.stops_the_pack());
    }

    #[test]
    fn only_stop_actions_withdraw_intent() {
        for action in [Action::Pause, Action::Cancel, Action::Timeout] {
            assert!(action.stops_the_pack(), "{action:?}");
        }
        for action in [
            Action::Refused,
            Action::TaskRemoved,
            Action::WakeLockLost,
            Action::ServiceLost,
        ] {
            assert!(!action.stops_the_pack(), "{action:?}");
        }
    }

    #[test]
    fn connectivity_reports_map_to_the_supervisor_states() {
        assert_eq!(
            ConnectivityReport {
                online: true,
                metered: false
            }
            .connectivity(),
            Connectivity::Unmetered
        );
        assert_eq!(
            ConnectivityReport {
                online: true,
                metered: true
            }
            .connectivity(),
            Connectivity::Metered
        );
        assert_eq!(
            ConnectivityReport {
                online: false,
                metered: false
            }
            .connectivity(),
            Connectivity::Offline
        );
        let report: ConnectivityReport =
            serde_json::from_str(r#"{"online":true,"metered":true}"#).expect("parse report");
        assert_eq!(report.connectivity(), Connectivity::Metered);
    }

    #[test]
    fn the_state_wire_words_match_the_page_contract() {
        let words: Vec<String> = [
            WirePackState::Missing,
            WirePackState::Queued,
            WirePackState::WaitingForWifi,
            WirePackState::WaitingForNetwork,
            WirePackState::Downloading,
            WirePackState::Paused,
            WirePackState::Failed,
            WirePackState::Ready,
        ]
        .iter()
        .map(|state| serde_json::to_value(state).expect("state"))
        .map(|value| value.as_str().expect("state word").to_owned())
        .collect();
        assert_eq!(
            words,
            [
                "missing",
                "queued",
                "waitingForWifi",
                "waitingForNetwork",
                "downloading",
                "paused",
                "failed",
                "ready"
            ]
        );
    }
}
