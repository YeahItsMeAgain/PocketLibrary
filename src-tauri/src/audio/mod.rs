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

use pocketlibrary_core::{Api, ApiError};

/// Where the native service's state report lands for the web layer.
pub const PLAYBACK_STATE_EVENT: &str = "playback://state";

/// What the native player is doing, in the wire's vocabulary.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Buffering,
    Playing,
    Paused,
    Ended,
    Error,
}

/// Mirrors Kotlin's `PlaybackSnapshot` (camelCase on the wire).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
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
}

/// The last state the service reported, kept for fast reads and desktop.
#[derive(Default)]
pub struct PlaybackBridge {
    state: Mutex<PlaybackState>,
}

impl PlaybackBridge {
    pub fn snapshot(&self) -> PlaybackState {
        match self.state.lock() {
            Ok(state) => state.clone(),
            // A poisoned lock must not take the player down with it.
            Err(poisoned) => poisoned.into_inner().clone(),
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
    let result = std::panic::catch_unwind(|| {
        let Ok(next) = serde_json::from_str::<PlaybackState>(payload) else {
            return;
        };
        let Some(app) = APP_HANDLE.get() else {
            return;
        };
        let next = app.state::<PlaybackBridge>().apply(next);
        let _ = app.emit(PLAYBACK_STATE_EVENT, next);
    });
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

/// Start a Book's narration, or resume it when it is already the current Book.
#[tauri::command]
pub async fn playback_play(
    app: AppHandle,
    book_id: i64,
    position_ms: Option<i64>,
) -> Result<PlaybackState, ApiError> {
    if position_ms.is_some_and(|position| position < 0) {
        return Err(crate::api_error(
            "invalid_position",
            "A playback position cannot be negative.",
        ));
    }

    #[cfg(target_os = "android")]
    {
        android_play(app, book_id, position_ms).await
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (book_id, position_ms);
        Ok(app.state::<PlaybackBridge>().snapshot())
    }
}

/// Pause the native player, keeping the current Book and position.
#[tauri::command]
pub async fn playback_pause(app: AppHandle) -> Result<PlaybackState, ApiError> {
    #[cfg(target_os = "android")]
    {
        call_plugin(&app, "pause", serde_json::json!({})).await
    }

    #[cfg(not(target_os = "android"))]
    {
        Ok(app.state::<PlaybackBridge>().snapshot())
    }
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
        call_plugin(
            &app,
            "seek",
            serde_json::json!({ "positionMs": position_ms }),
        )
        .await
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = position_ms;
        Ok(app.state::<PlaybackBridge>().snapshot())
    }
}

/// The service's current state, not the page's belief about it.
#[tauri::command]
pub async fn playback_state(app: AppHandle) -> Result<PlaybackState, ApiError> {
    #[cfg(target_os = "android")]
    {
        // A fresh read covers a change that happened while the WebView was
        // suspended, before the next JNI tick refreshed the mirror.
        if app.try_state::<android::AndroidAudio>().is_some()
            && let Ok(state) = call_plugin(&app, "state", serde_json::json!({})).await
        {
            return Ok(state);
        }
    }

    Ok(app.state::<PlaybackBridge>().snapshot())
}

/// Stop the player when the Book owning it is deleted.
///
/// Called by the delete command before the row disappears, so playback never
/// outlives the file it is reading.
pub(crate) async fn stop_if_playing(app: &AppHandle, book_id: i64) {
    if app.state::<PlaybackBridge>().snapshot().book_id != Some(book_id) {
        return;
    }

    #[cfg(target_os = "android")]
    {
        let _ = call_plugin(app, "stop", serde_json::json!({})).await;
    }

    let idle = app
        .state::<PlaybackBridge>()
        .apply(PlaybackState::default());
    let _ = app.emit(PLAYBACK_STATE_EVENT, idle);
}

#[cfg(target_os = "android")]
struct PlayRequest {
    uri: String,
    title: String,
    author: String,
    artwork: Option<String>,
    duration_ms: i64,
}

#[cfg(target_os = "android")]
async fn android_play(
    app: AppHandle,
    book_id: i64,
    position_ms: Option<i64>,
) -> Result<PlaybackState, ApiError> {
    let current = app.state::<PlaybackBridge>().snapshot();
    let resuming = current.book_id == Some(book_id)
        && matches!(
            current.status,
            PlaybackStatus::Playing | PlaybackStatus::Paused | PlaybackStatus::Buffering
        );

    let payload = if resuming {
        // Resume without touching SAF: a tree walk before every pause/resume
        // would make the button feel slow on a large library.
        serde_json::json!({
            "bookId": book_id,
            "positionMs": position_ms.unwrap_or(current.position_ms),
        })
    } else {
        let request = crate::blocking({
            let app = app.clone();
            move || play_request(&app, book_id)
        })
        .await?;
        serde_json::json!({
            "bookId": book_id,
            "uri": request.uri,
            "title": request.title,
            "author": request.author,
            "artworkPath": request.artwork,
            "durationMs": request.duration_ms,
            "positionMs": position_ms.unwrap_or(0),
        })
    };

    call_plugin(&app, "play", payload).await
}

/// Resolve the Book, its narration, the SAF document URI and a jacket file.
///
/// Runs on a blocking thread: `get_book_detail` may re-extract a cover and
/// `uri_for_path` walks the granted tree.
#[cfg(target_os = "android")]
fn play_request(app: &AppHandle, book_id: i64) -> Result<PlayRequest, ApiError> {
    use tauri_plugin_android_fs::AndroidFsExt;

    use pocketlibrary_core::{FileSource, NarrationShape};

    let api = app.state::<Api>();
    let book = api.book(book_id)?;
    let narration = api
        .narration(book_id)?
        .ok_or_else(|| crate::api_error("no_narration", "That Book has no narration to play."))?;
    if narration.missing {
        return Err(crate::api_error(
            "narration_missing",
            "The narration is missing from the library folder.",
        ));
    }
    if narration.shape == NarrationShape::Mp3Set {
        return Err(crate::api_error(
            "unsupported",
            "A folder of MP3s cannot be played yet.",
        ));
    }

    let token = api.library_folder()?.ok_or_else(|| {
        crate::api_error(
            "library_unavailable",
            "No library folder has been chosen yet.",
        )
    })?;
    let root = crate::parse_folder_token(&token);
    if !crate::grant_is_valid(app, &root) {
        return Err(crate::api_error(
            "library_unavailable",
            "The library folder is no longer accessible.",
        ));
    }

    let path = api.narration_path(book_id)?.ok_or_else(|| {
        crate::api_error("narration_missing", "That Book has no narration to play.")
    })?;
    let source = crate::SafSource::new(app.android_fs(), root);
    let file_uri = source.uri_for_path(&path)?.ok_or_else(|| {
        crate::api_error(
            "narration_missing",
            "The narration could not be found in the library folder.",
        )
    })?;

    let artwork = write_artwork(app, &api, book_id, &source as &dyn FileSource);

    Ok(PlayRequest {
        uri: file_uri.uri,
        title: book.title,
        author: book.authors.join(", "),
        artwork,
        duration_ms: narration.duration_ms.unwrap_or(0),
    })
}

/// Write the cached jacket to a file the notification's image loader can read.
///
/// Media3 accepts a `file://` URI inside the app process, so no FileProvider
/// grant is needed for the service's own notification.
#[cfg(target_os = "android")]
fn write_artwork(
    app: &AppHandle,
    api: &Api,
    book_id: i64,
    source: &dyn pocketlibrary_core::FileSource,
) -> Option<String> {
    use base64::Engine as _;

    let detail = api.get_book_detail(book_id, Some(source)).ok()?;
    let data_url = detail.cover_data_url?;
    let (_, encoded) = data_url.split_once(',')?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let dir = app.path().app_cache_dir().ok()?.join("audio");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("cover-{book_id}.jpg"));
    std::fs::write(&path, bytes).ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// Invoke one command on the Kotlin plugin and mirror the state it answers.
#[cfg(target_os = "android")]
async fn call_plugin(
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

    let state = handle
        .run_mobile_plugin_async::<PlaybackState>(command, payload)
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

    let state = app.state::<PlaybackBridge>().apply(state);
    let _ = app.emit(PLAYBACK_STATE_EVENT, state.clone());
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
mod tests {
    use super::*;

    #[test]
    fn a_state_report_round_trips_through_the_wire_shape() {
        let report =
            r#"{"bookId":7,"status":"playing","positionMs":1234,"durationMs":90000,"error":null}"#;
        let state: PlaybackState = serde_json::from_str(report).expect("parse report");
        assert_eq!(
            state,
            PlaybackState {
                book_id: Some(7),
                status: PlaybackStatus::Playing,
                position_ms: 1234,
                duration_ms: 90_000,
                error: None,
            }
        );
        let wire = serde_json::to_value(&state).expect("serialise");
        assert_eq!(wire["bookId"], 7);
        assert_eq!(wire["positionMs"], 1234);
    }

    #[test]
    fn a_partial_report_falls_back_to_idle_defaults() {
        let state: PlaybackState =
            serde_json::from_str(r#"{"status":"ended"}"#).expect("parse report");
        assert_eq!(state.status, PlaybackStatus::Ended);
        assert_eq!(state.book_id, None);
        assert_eq!(state.position_ms, 0);
        assert_eq!(state.duration_ms, 0);
    }

    #[test]
    fn the_bridge_mirrors_the_latest_report() {
        let bridge = PlaybackBridge::default();
        assert_eq!(bridge.snapshot().status, PlaybackStatus::Idle);
        let next = PlaybackState {
            book_id: Some(3),
            status: PlaybackStatus::Paused,
            position_ms: 42,
            duration_ms: 100,
            error: None,
        };
        assert_eq!(bridge.apply(next.clone()), next);
        assert_eq!(bridge.snapshot(), next);
    }
}
