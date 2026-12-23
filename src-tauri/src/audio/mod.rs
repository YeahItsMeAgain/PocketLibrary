//! Native audio playback through Android's Media3 `MediaSessionService`.
//!
//! ADR 0008 explains why the WebView cannot be the player and why the service
//! owns both playback and position. This module is the Rust half of that seam:
//! commands start, pause and seek the service through the `AudioPlugin` handle,
//! and the service reports back by JNI through [`Java_app_pocketlibrary_AudioBridge_onPlayback`].
//! The report is mirrored here so the UI can ask for state without waking the
//! page's timers, and is re-emitted as `playback://state`.
//!
//! Desktop is a deliberate no-op: the commands answer with the idle state so
//! `cargo check`, the web build and the browser mock stay green.

use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use pocketlibrary_core::diagnostics::{Diagnostics, Level};
use pocketlibrary_core::{Api, ApiError, Timeline};

#[cfg(target_os = "android")]
mod position;
#[cfg(target_os = "android")]
mod request;

// The Xing TOC correction lives in its own module: it prepares a patch for
// the play path below, and mod.rs stays under the structure budget this way.
pub(crate) mod toc;

#[cfg(target_os = "android")]
use position::{persist_position, persist_position_soon, restored_state};

/// Where the native service's state report lands for the web layer.
pub const PLAYBACK_STATE_EVENT: &str = "playback://state";

/// What the native player is doing, in the wire's vocabulary.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum PlaybackStatus {
    #[default]
    Idle = 0,
    Buffering = 1,
    Playing = 2,
    Paused = 3,
    Ended = 4,
    Error = 5,
}

impl PlaybackStatus {
    /// The value kept in an atomic for the alignment queue.
    ///
    /// The native report arrives on the media service's main thread, so the
    /// queue copies it into atomics and decides on a blocking thread instead
    /// of locking or touching the catalogue there.
    pub(crate) fn code(self) -> u8 {
        self as u8
    }

    pub(crate) fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Buffering,
            2 => Self::Playing,
            3 => Self::Paused,
            4 => Self::Ended,
            5 => Self::Error,
            _ => Self::Idle,
        }
    }
}

/// Mirrors Kotlin's `PlaybackSnapshot` (camelCase on the wire).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackState {
    #[serde(default)]
    pub book_id: Option<i64>,
    #[serde(default)]
    pub status: PlaybackStatus,
    #[serde(default)]
    pub position_ms: i64,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub error: Option<String>,
    /// Playback rate; the service owns it. One is normal.
    #[serde(default = "default_speed")]
    pub speed: f64,
    /// The armed sleep timer's chosen length, when one is armed.
    #[serde(default)]
    pub sleep_timer_minutes: Option<i64>,
    /// Milliseconds left before the service pauses itself.
    #[serde(default)]
    pub sleep_timer_remaining_ms: Option<i64>,
}

fn default_speed() -> f64 {
    1.0
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            book_id: None,
            status: PlaybackStatus::Idle,
            position_ms: 0,
            duration_ms: 0,
            error: None,
            speed: default_speed(),
            sleep_timer_minutes: None,
            sleep_timer_remaining_ms: None,
        }
    }
}

/// One report as the Kotlin service sends it.
///
/// Media3 speaks in `(current file, position inside it)`. This is the raw wire
/// shape; [`PlaybackState`] is what the rest of the app sees, with the position
/// and duration mapped onto the whole narration.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeReport {
    #[serde(default)]
    book_id: Option<i64>,
    #[serde(default)]
    status: PlaybackStatus,
    #[serde(default)]
    position_ms: i64,
    #[serde(default)]
    duration_ms: i64,
    /// The current Media3 playlist item; absent for a single file.
    #[serde(default)]
    item_index: usize,
    #[serde(default)]
    error: Option<String>,
    #[serde(default = "default_speed")]
    speed: f64,
    #[serde(default)]
    sleep_timer_minutes: Option<i64>,
    #[serde(default)]
    sleep_timer_remaining_ms: Option<i64>,
}

impl NativeReport {
    /// Fold a per-file position into the Book's one Position.
    fn into_state(self, timeline: Option<&Timeline>) -> PlaybackState {
        let tracked = timeline.filter(|timeline| !timeline.is_empty());
        let (position_ms, duration_ms) = match tracked {
            Some(timeline) => (
                timeline.global_position(self.item_index, self.position_ms),
                timeline.duration_or(self.duration_ms),
            ),
            None => (self.position_ms, self.duration_ms),
        };
        PlaybackState {
            book_id: self.book_id,
            status: self.status,
            position_ms,
            duration_ms,
            error: self.error,
            speed: self.speed,
            sleep_timer_minutes: self.sleep_timer_minutes,
            sleep_timer_remaining_ms: self.sleep_timer_remaining_ms,
        }
    }
}

/// The last state the service reported, kept for fast reads and desktop.
#[derive(Default)]
pub struct PlaybackBridge {
    state: Mutex<PlaybackState>,
    /// The playing Book's timeline, so a per-file Media3 report becomes one
    /// Position in the Book and a global seek becomes `(file, offset)`.
    timeline: Mutex<Option<(i64, Timeline)>>,
}

impl PlaybackBridge {
    pub fn snapshot(&self) -> PlaybackState {
        match self.state.lock() {
            Ok(state) => state.clone(),
            // A poisoned lock must not take the player down with it.
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Remember the listening order before the service reports against it.
    fn set_timeline(&self, book_id: i64, timeline: Timeline) {
        match self.timeline.lock() {
            Ok(mut current) => *current = Some((book_id, timeline)),
            Err(poisoned) => *poisoned.into_inner() = Some((book_id, timeline)),
        }
    }

    fn timeline_for(&self, book_id: i64) -> Option<Timeline> {
        match self.timeline.lock() {
            Ok(current) => current
                .as_ref()
                .filter(|(known, _)| *known == book_id)
                .map(|(_, timeline)| timeline.clone()),
            Err(poisoned) => poisoned
                .into_inner()
                .as_ref()
                .filter(|(known, _)| *known == book_id)
                .map(|(_, timeline)| timeline.clone()),
        }
    }

    fn clear_timeline(&self) {
        match self.timeline.lock() {
            Ok(mut current) => *current = None,
            Err(poisoned) => *poisoned.into_inner() = None,
        }
    }

    fn apply(&self, next: PlaybackState) -> PlaybackState {
        match self.state.lock() {
            Ok(mut state) => {
                *state = next;
                state.clone()
            }
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                *state = next;
                state.clone()
            }
        }
    }
}

/// The app handle the JNI callback uses to reach managed state and the UI.
#[cfg(target_os = "android")]
static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

#[cfg(target_os = "android")]
pub(crate) fn install(app: AppHandle) {
    let _ = APP_HANDLE.set(app);
}

/// Receive one state report from the Kotlin service.
///
/// Called on the service's main thread through JNI. Keep it short: parse,
/// mirror, emit. A panic here would cross an `extern "system"` boundary, so
/// the body is contained even though every step is written defensively.
#[cfg(target_os = "android")]
fn on_native_state(payload: &str) {
    // The media service's main thread runs this, so a slow report is a player
    // stall. The body is now atomics and a hand-off; this records it if that
    // ever stops being true, which is the evidence a phone diagnosis needs.
    const SLOW_REPORT: std::time::Duration = std::time::Duration::from_millis(250);
    let started = std::time::Instant::now();
    let result = std::panic::catch_unwind(|| {
        let Ok(report) = serde_json::from_str::<NativeReport>(payload) else {
            return;
        };
        let Some(app) = APP_HANDLE.get() else {
            return;
        };
        let Some(bridge) = app.try_state::<PlaybackBridge>() else {
            return;
        };
        let timeline = report.book_id.and_then(|id| bridge.timeline_for(id));
        let next = bridge.apply(report.into_state(timeline.as_ref()));
        let _ = app.emit(PLAYBACK_STATE_EVENT, next.clone());
        if let Some(queue) = app.try_state::<crate::align_queue::AlignQueue>() {
            // Hand over the report rather than doing the queue's work here:
            // this is the media service's main thread.
            queue.on_playback(&next);
        }
        // The listener's Position is written here, off the page: the WebView
        // may already be suspended, and the service will be gone on a kill.
        persist_position_soon(app, &next);
    });
    let elapsed = started.elapsed();
    if elapsed >= SLOW_REPORT
        && let Some(app) = APP_HANDLE.get()
        && let Some(diagnostics) =
            app.try_state::<std::sync::Arc<pocketlibrary_core::diagnostics::Diagnostics>>()
    {
        diagnostics.append(
            pocketlibrary_core::diagnostics::Level::Warn,
            "playback.report_slow",
            &format!(
                "the native report took {} ms on the media service's thread",
                elapsed.as_millis()
            ),
        );
    }
    if result.is_err() {
        eprintln!("pocketlibrary: playback state report could not be handled");
    }
}

/// JNI entry point for `AudioBridge.onPlayback(String)`.
///
/// The symbol must match the Kotlin object's package and method exactly. The
/// Rust `cdylib` is already loaded by Tauri's `Rust` object in the app
/// classloader, which is the same classloader the service uses.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_AudioBridge_onPlayback(
    mut env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    payload: jni::objects::JString<'_>,
) {
    let Ok(text) = env.get_string(&payload) else {
        return;
    };
    let text: String = text.into();
    on_native_state(&text);
}

/// JNI entry point for `AudioBridge.skipTarget(...)`.
///
/// The notification's ±30 s buttons live in the service, but a jump must cross
/// file boundaries on the Book's one timeline. Rather than keep a second copy
/// of that arithmetic in Kotlin, the service asks this pure Rust mapping for a
/// `(file, offset)` pair. A null answer means no timeline is loaded and the
/// service should fall back to a jump inside the current file.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_pocketlibrary_AudioBridge_skipTarget(
    env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    item_index: jni::sys::jint,
    item_position_ms: jni::sys::jlong,
    delta_ms: jni::sys::jlong,
) -> jni::sys::jlongArray {
    let target = std::panic::catch_unwind(|| {
        let app = APP_HANDLE.get()?;
        let bridge = app.try_state::<PlaybackBridge>()?;
        let book_id = bridge.snapshot().book_id?;
        let timeline = bridge.timeline_for(book_id)?;
        let (index, position) =
            timeline.jump(item_index.max(0) as usize, item_position_ms, delta_ms);
        Some((index as i64, position))
    });
    let Ok(Some((index, position))) = target else {
        return std::ptr::null_mut();
    };
    let Ok(array) = env.new_long_array(2) else {
        return std::ptr::null_mut();
    };
    if env
        .set_long_array_region(&array, 0, &[index, position])
        .is_err()
    {
        return std::ptr::null_mut();
    }
    array.into_raw()
}

/// Record one playback fact. Book ids, states and errors only, never a path.
///
/// The start path is the one the phone said was silent: a `playback.start`
/// with no `playback.ready` or `playback.failed` is a command that blocked or
/// panicked; no `playback.start` at all means the WebView never sent it.
fn log_playback(app: &AppHandle, level: Level, event: &str, message: &str) {
    if let Some(diagnostics) = app.try_state::<std::sync::Arc<Diagnostics>>() {
        diagnostics.append(level, event, message);
    }
}

/// The player's state mirror once setup has managed it, or a retryable error
/// while the shell is still starting.
fn bridge_of(app: &AppHandle) -> Result<tauri::State<'_, PlaybackBridge>, ApiError> {
    app.try_state::<PlaybackBridge>().ok_or_else(|| {
        crate::api_error(
            "starting",
            "The player is still starting. Please try again.",
        )
    })
}

/// Start a Book's narration, or resume it when it is already the current Book.
#[tauri::command]
pub async fn playback_play(
    app: AppHandle,
    book_id: i64,
    position_ms: Option<i64>,
) -> Result<PlaybackState, ApiError> {
    log_playback(
        &app,
        Level::Info,
        "playback.start",
        &format!("book {book_id} position={position_ms:?}"),
    );
    if position_ms.is_some_and(|position| position < 0) {
        return Err(crate::api_error(
            "invalid_position",
            "A playback position cannot be negative.",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let state = match android_play(app.clone(), book_id, position_ms).await {
            Ok(state) => {
                log_playback(
                    &app,
                    Level::Info,
                    "playback.ready",
                    &format!(
                        "book {book_id} status={:?} position={} duration={}",
                        state.status, state.position_ms, state.duration_ms
                    ),
                );
                state
            }
            Err(error) => {
                log_playback(
                    &app,
                    Level::Warn,
                    "playback.failed",
                    &format!(
                        "book {book_id} code={} message={}",
                        error.code, error.message
                    ),
                );
                return Err(error);
            }
        };
        // The start Position is durable before the command answers, so a kill
        // immediately after pressing Listen still resumes here.
        persist_position(&app, &state);
        Ok(state)
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (book_id, position_ms);
        Ok(bridge_of(&app)?.snapshot())
    }
}

/// Pause the native player, keeping the current Book and position.
#[tauri::command]
pub async fn playback_pause(app: AppHandle) -> Result<PlaybackState, ApiError> {
    #[cfg(target_os = "android")]
    {
        let state = call_plugin(&app, "pause", serde_json::json!({})).await?;
        // A pause is an explicit Position: it must survive a kill at once.
        persist_position(&app, &state);
        Ok(state)
    }

    #[cfg(not(target_os = "android"))]
    {
        Ok(bridge_of(&app)?.snapshot())
    }
}

/// Stop the player and unload the Book.
///
/// This is the listener putting the transport away, not a pause: the shade, the
/// media session and the wall's brass frame all go with it. The Position is
/// written first, so the same Book resumes where it stopped when it is played
/// again.
#[tauri::command]
pub async fn playback_stop(app: AppHandle) -> Result<PlaybackState, ApiError> {
    let current = bridge_of(&app)?.snapshot();
    if current.book_id.is_some() {
        persist_position(&app, &current);
    }

    #[cfg(target_os = "android")]
    {
        let _ = call_plugin(&app, "stop", serde_json::json!({})).await;
    }

    let idle = bridge_of(&app)?.apply(PlaybackState::default());
    bridge_of(&app)?.clear_timeline();
    let _ = app.emit(PLAYBACK_STATE_EVENT, idle.clone());
    Ok(idle)
}

/// Seek the native player, coalescing nothing: the service owns the position.
#[tauri::command]
pub async fn playback_seek(app: AppHandle, position_ms: i64) -> Result<PlaybackState, ApiError> {
    if position_ms < 0 {
        return Err(crate::api_error(
            "invalid_position",
            "A playback position cannot be negative.",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let payload = {
            let bridge = bridge_of(&app)?;
            let book_id = bridge.snapshot().book_id;
            let timeline = book_id.and_then(|id| bridge.timeline_for(id));
            match timeline {
                Some(timeline) => {
                    // The wire to Media3 is (file, offset); the wire to the app is
                    // one Position in the Book.
                    let (item_index, item_position_ms) = timeline.locate(position_ms);
                    serde_json::json!({
                        "itemIndex": item_index,
                        "positionMs": item_position_ms,
                    })
                }
                None => serde_json::json!({ "positionMs": position_ms }),
            }
        };
        let state = call_plugin(&app, "seek", payload).await?;
        // The requirement is a seek immediately before a kill; write it before
        // answering rather than waiting for the next tick.
        persist_position(&app, &state);
        Ok(state)
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = position_ms;
        Ok(bridge_of(&app)?.snapshot())
    }
}

/// Change the service's playback rate.
///
/// The choice is persisted through the catalogue so the next service starts at
/// the listener's speed even when the WebView never opens again.
#[tauri::command]
pub async fn playback_set_speed(app: AppHandle, speed: f64) -> Result<PlaybackState, ApiError> {
    if !(0.5..=3.0).contains(&speed) {
        return Err(crate::api_error(
            "invalid_speed",
            "Playback speed must be between 0.5 and 3.",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let state = call_plugin(&app, "setSpeed", serde_json::json!({ "speed": speed })).await?;
        if let Some(api) = app.try_state::<Api>() {
            let _ = api.set_playback_speed(speed);
        }
        Ok(state)
    }

    #[cfg(not(target_os = "android"))]
    {
        let speed = crate::api_of(&app)?.set_playback_speed(speed)?;
        let bridge = bridge_of(&app)?;
        let mut state = bridge.snapshot();
        state.speed = speed;
        Ok(bridge.apply(state))
    }
}

/// Arm, change or clear the service-owned sleep timer.
///
/// `minutes` is the chosen length from now; `None` turns the timer off. The
/// service, not the page, holds the deadline, so it fires while the app is in
/// the background.
#[tauri::command]
pub async fn playback_set_sleep_timer(
    app: AppHandle,
    minutes: Option<i64>,
) -> Result<PlaybackState, ApiError> {
    if minutes.is_some_and(|minutes| !(1..=720).contains(&minutes)) {
        return Err(crate::api_error(
            "invalid_sleep_timer",
            "A sleep timer runs between one minute and twelve hours.",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let state = call_plugin(
            &app,
            "sleepTimer",
            serde_json::json!({ "minutes": minutes.unwrap_or(0) }),
        )
        .await?;
        if let Some(api) = app.try_state::<Api>() {
            let _ = api.set_sleep_timer_minutes(minutes);
        }
        Ok(state)
    }

    #[cfg(not(target_os = "android"))]
    {
        let minutes = crate::api_of(&app)?.set_sleep_timer_minutes(minutes)?;
        let bridge = bridge_of(&app)?;
        let mut state = bridge.snapshot();
        state.sleep_timer_minutes = minutes;
        state.sleep_timer_remaining_ms = minutes.map(|minutes| minutes * 60_000);
        Ok(bridge.apply(state))
    }
}

/// The service's current state, not the page's belief about it.
#[tauri::command]
pub async fn playback_state(app: AppHandle) -> Result<PlaybackState, ApiError> {
    read_playback_state(&app, true).await
}

/// The same read, for a caller that asks several times a second.
///
/// `Follow` asks the player where it is a few times a second so the page can
/// turn on the sentence boundary instead of at the service's one-second tick.
/// Broadcasting every one of those reads would re-render every surface
/// listening to `playback://state` four times a second for no visible change,
/// so this returns the state without emitting it. The reader is the only caller,
/// and it re-renders on its own terms.
#[tauri::command]
pub async fn playback_position(app: AppHandle) -> Result<PlaybackState, ApiError> {
    read_playback_state(&app, false).await
}

/// Keep the window awake while a narration is being followed.
///
/// The media service keeps *playback* alive with the screen off, but the
/// listener is reading a page Follow moves, and Android dims and locks the
/// screen mid-sentence. This sets `FLAG_KEEP_SCREEN_ON` on the activity's
/// window — scoped to the foreground, and released as soon as the reader leaves
/// or pauses, so it cannot hold a display on behind the listener's back the way
/// a partial wake lock would. It never reads or writes playback state, so it is
/// safe to call while the player service is starting.
#[tauri::command]
pub async fn playback_keep_screen_on(app: AppHandle, on: bool) -> Result<(), ApiError> {
    #[cfg(target_os = "android")]
    {
        use tauri::plugin::mobile::PluginInvokeError;

        let handle = app
            .try_state::<android::AndroidAudio>()
            .map(|state| state.0.clone())
            .ok_or_else(|| {
                crate::api_error("playback_unavailable", "The Android player is unavailable.")
            })?;
        handle
            .run_mobile_plugin_async::<serde_json::Value>(
                "keepScreenOn",
                serde_json::json!({ "on": on }),
            )
            .await
            .map_err(|error| match error {
                PluginInvokeError::InvokeRejected(response) => {
                    let message = response
                        .message
                        .unwrap_or_else(|| "The screen could not be kept awake.".to_owned());
                    match response.code.as_deref() {
                        Some("invalid_request") => crate::api_error("invalid_request", message),
                        _ => crate::api_error("playback_failed", message),
                    }
                }
                other => crate::api_error(
                    "playback_failed",
                    format!("The screen could not be kept awake: {other}"),
                ),
            })?;
    }
    #[cfg(not(target_os = "android"))]
    {
        // A desktop window does not lock itself; the command exists so the
        // reader has one shape on every platform.
        let _ = on;
    }
    Ok(())
}

async fn read_playback_state(app: &AppHandle, announce: bool) -> Result<PlaybackState, ApiError> {
    #[cfg(target_os = "android")]
    {
        // A fresh read covers a change that happened while the WebView was
        // suspended, before the next JNI tick refreshed the mirror.
        if app.try_state::<android::AndroidAudio>().is_some() {
            if let Ok(live) = invoke_plugin(app, "state", serde_json::json!({})).await
                && (live.book_id.is_some() || live.status != PlaybackStatus::Idle)
            {
                let state = bridge_of(app)?.apply(live);
                if announce {
                    let _ = app.emit(PLAYBACK_STATE_EVENT, state.clone());
                }
                return Ok(state);
            }
            // The service died with the process, but the Position it wrote
            // through Rust did not. Reopen paused at the last played moment.
            if let Some(restored) = restored_state(app) {
                let state = bridge_of(app)?.apply(restored);
                if announce {
                    let _ = app.emit(PLAYBACK_STATE_EVENT, state.clone());
                }
                return Ok(state);
            }
        }
    }

    Ok(bridge_of(app)?.snapshot())
}

/// Stop the player when the Book owning it is deleted.
///
/// Called by the delete command before the row disappears, so playback never
/// outlives the file it is reading.
pub(crate) async fn stop_if_playing(app: &AppHandle, book_id: i64) {
    let Some(bridge) = app.try_state::<PlaybackBridge>() else {
        return;
    };
    if bridge.snapshot().book_id != Some(book_id) {
        return;
    }

    #[cfg(target_os = "android")]
    {
        let _ = call_plugin(app, "stop", serde_json::json!({})).await;
    }

    let Some(bridge) = app.try_state::<PlaybackBridge>() else {
        return;
    };
    let idle = bridge.apply(PlaybackState::default());
    bridge.clear_timeline();
    let _ = app.emit(PLAYBACK_STATE_EVENT, idle);
}

#[cfg(target_os = "android")]
async fn android_play(
    app: AppHandle,
    book_id: i64,
    position_ms: Option<i64>,
) -> Result<PlaybackState, ApiError> {
    let current = bridge_of(&app)?.snapshot();
    // The mirror can hold a Position restored from a previous process while
    // the service itself has nothing loaded. Ask the service, not the mirror,
    // whether it can resume this Book without a URI.
    let live = invoke_plugin(&app, "state", serde_json::json!({}))
        .await
        .unwrap_or_else(|_| current.clone());
    let resuming = live.book_id == Some(book_id)
        && matches!(
            live.status,
            PlaybackStatus::Playing | PlaybackStatus::Paused | PlaybackStatus::Buffering
        );

    let api = crate::api_of(&app)?;
    let speed = api.playback_speed().unwrap_or(1.0);
    // A fresh service is told the chosen timer length; a resume keeps whatever
    // countdown the live service already holds.
    let sleep_timer_minutes = api.sleep_timer_minutes().ok().flatten().unwrap_or(0);

    let payload = if resuming {
        // Resume without touching SAF: a tree walk before every pause/resume
        // would make the button feel slow on a large library. The offsets are
        // still needed, and they come from the catalogue alone.
        let timeline = match bridge_of(&app)?.timeline_for(book_id) {
            Some(timeline) => timeline,
            None => {
                crate::blocking({
                    let app = app.clone();
                    move || request::timeline_for(&app, book_id)
                })
                .await?
            }
        };
        bridge_of(&app)?.set_timeline(book_id, timeline.clone());
        let (item_index, item_position_ms) =
            timeline.locate(position_ms.unwrap_or(live.position_ms));
        serde_json::json!({
            "bookId": book_id,
            "itemIndex": item_index,
            "positionMs": item_position_ms,
            "speed": speed,
        })
    } else {
        let request = crate::blocking({
            let app = app.clone();
            move || request::play_request(&app, book_id)
        })
        .await?;
        // The service reports and seeks per file; keep the map from the moment
        // the playlist is handed over.
        bridge_of(&app)?.set_timeline(book_id, request.timeline.clone());
        // A fresh service still owes the listener the Position they stopped at.
        let start = position_ms
            .or_else(|| api.audio_position(book_id).ok().flatten())
            .unwrap_or(0);
        let (item_index, item_position_ms) = request.timeline.locate(start);
        let items: Vec<serde_json::Value> = request
            .items
            .iter()
            .map(|item| {
                serde_json::json!({
                    "title": item.title,
                    "uri": item.uri,
                    "durationMs": item.duration_ms,
                })
            })
            .collect();
        serde_json::json!({
            "bookId": book_id,
            "items": items,
            "title": request.title,
            "author": request.author,
            "artworkPath": request.artwork,
            "itemIndex": item_index,
            "positionMs": item_position_ms,
            "speed": speed,
            "sleepTimerMinutes": sleep_timer_minutes,
        })
    };

    // Register the corrected-Xing patch before the play command reaches the
    // service: the extractor snapshots its seeker at prepare, so a patch
    // registered afterwards is never read. A resume of the live service
    // already carries the opener's registration (and its extractor is
    // already open), so it needs no walk. A refusal or failure inside the
    // preparation is logged there; playback proceeds unpatched.
    if !resuming {
        toc::prepare_for_play(&app, book_id).await;
    }
    call_plugin(&app, "play", payload).await
}

/// Invoke one command on the Kotlin plugin without touching the mirror.
///
/// Reads use this so a query cannot overwrite a restored Position with the
/// service's empty idle answer.
#[cfg(target_os = "android")]
async fn invoke_plugin(
    app: &AppHandle,
    command: &str,
    payload: serde_json::Value,
) -> Result<PlaybackState, ApiError> {
    use tauri::plugin::mobile::PluginInvokeError;

    let handle = app
        .try_state::<android::AndroidAudio>()
        .map(|state| state.0.clone())
        .ok_or_else(|| {
            crate::api_error("playback_unavailable", "The Android player is unavailable.")
        })?;

    let report = handle
        .run_mobile_plugin_async::<NativeReport>(command, payload)
        .await
        .map_err(|error| match error {
            PluginInvokeError::InvokeRejected(response) => {
                let code = response
                    .code
                    .unwrap_or_else(|| "playback_failed".to_owned());
                crate::logged_error(
                    "playback_failed",
                    response
                        .message
                        .unwrap_or_else(|| "Playback could not be started.".to_owned()),
                    code,
                )
            }
            other => {
                crate::logged_error("playback_failed", "Playback could not be started.", other)
            }
        })?;

    let timeline = if let Some(book_id) = report.book_id {
        bridge_of(app)?.timeline_for(book_id)
    } else {
        None
    };
    Ok(report.into_state(timeline.as_ref()))
}

/// Invoke one command on the Kotlin plugin and mirror the state it answers.
#[cfg(target_os = "android")]
async fn call_plugin(
    app: &AppHandle,
    command: &str,
    payload: serde_json::Value,
) -> Result<PlaybackState, ApiError> {
    let state = invoke_plugin(app, command, payload).await?;
    let state = bridge_of(app)?.apply(state);
    let _ = app.emit(PLAYBACK_STATE_EVENT, state.clone());
    if let Some(queue) = app.try_state::<crate::align_queue::AlignQueue>() {
        queue.on_playback(&state);
    }
    Ok(state)
}

#[cfg(target_os = "android")]
mod android {
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{Manager, Wry};

    /// The registered Kotlin bridge. Kept in app state so commands can call it.
    pub struct AndroidAudio(pub PluginHandle<Wry>);

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry, ()>::new("pocketlibrary-audio")
            .setup(|app, api| {
                let handle = api.register_android_plugin("app.pocketlibrary", "AudioPlugin")?;
                app.manage(AndroidAudio(handle));
                super::install(app.clone());
                Ok(())
            })
            .build()
    }
}

#[cfg(target_os = "android")]
pub use android::plugin as android_plugin;

#[cfg(test)]
mod tests;
