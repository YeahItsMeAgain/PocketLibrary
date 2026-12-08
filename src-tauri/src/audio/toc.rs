//! The corrected-Xing-TOC patch, prepared for the native player before play.
//!
//! One preparation does the whole job: walk the narration file (or read the
//! cached walk), then register the corrected TOC with the native player,
//! which splices those 100 bytes into reads overlapping the Xing frame,
//! erases the Xing magic and reports an unknown stream length — forcing
//! Media3's frame-accurate index seeker instead of the file's own table
//! (see `docs/research/mp3-index-seeking.md`). Registration must land
//! before the play command reaches the service, because the extractor
//! snapshots its seeker at prepare; [`prepare_for_play`] is the playback
//! path's entry point for exactly that ordering, and a refusal or failure
//! there is logged and playback proceeds unpatched. Nothing is registered
//! for a file the walk cannot measure, and any earlier registration is
//! cleared first.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use pocketlibrary_core::ApiError;
use pocketlibrary_core::diagnostics::Level;
use tauri::{AppHandle, Manager};

/// What a caller is told about the patch state for a Book.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTocPlan {
    /// A corrected TOC is registered with the player.
    pub corrected: bool,
    /// Why not, when it is not.
    pub reason: Option<String>,
    pub xing_offset: Option<u64>,
    pub toc_offset: Option<u64>,
    pub magic_offset: Option<u64>,
    pub data_size: Option<u64>,
    pub duration_ms: Option<i64>,
    pub frame_count: Option<u64>,
    /// The worst seek error the stored TOC caused, in content milliseconds.
    pub max_shift_ms: Option<i64>,
    /// The corrected table itself, for diagnostics evidence.
    pub toc: Option<Vec<u8>>,
    /// The walk came from the cache, not a fresh pass over the file.
    pub cached: bool,
}

impl AudioTocPlan {
    fn refused(reason: impl Into<String>) -> Self {
        Self {
            corrected: false,
            reason: Some(reason.into()),
            xing_offset: None,
            toc_offset: None,
            magic_offset: None,
            data_size: None,
            duration_ms: None,
            frame_count: None,
            max_shift_ms: None,
            toc: None,
            cached: false,
        }
    }
}

/// The cached walk, as written beside the diagnostics log.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
struct CachedToc {
    toc: Vec<u8>,
    xing_offset: u64,
    toc_offset: u64,
    magic_offset: u64,
    data_size: u64,
    duration_ms: i64,
    frame_count: u64,
    max_shift_ms: i64,
}

/// Prepare (or clear) the corrected-TOC patch for one Book's narration.
#[tauri::command]
pub async fn audio_xing_toc(app: AppHandle, book_id: i64) -> Result<AudioTocPlan, ApiError> {
    tauri::async_runtime::spawn_blocking(move || prepare(&app, book_id))
        .await
        .map_err(|error| {
            crate::api_error(
                "playback_failed",
                format!("The TOC preparation failed: {error}"),
            )
        })?
}

/// Prepare the patch for a play about to reach the Kotlin service.
///
/// Runs the same preparation as [`audio_xing_toc`] on a blocking thread and
/// awaits it, so registration is complete before the play command is sent.
/// The result never fails the play: a refusal or an error is logged and
/// playback proceeds unpatched, with any earlier registration cleared.
pub(crate) async fn prepare_for_play(app: &AppHandle, book_id: i64) {
    let task_app = app.clone();
    match tauri::async_runtime::spawn_blocking(move || prepare(&task_app, book_id)).await {
        Ok(Ok(plan)) if plan.corrected => {}
        Ok(Ok(plan)) => log_toc(
            app,
            Level::Warn,
            &format!(
                "audio toc not registered book {book_id}: {}",
                plan.reason.as_deref().unwrap_or("refused")
            ),
        ),
        Ok(Err(error)) => log_toc(
            app,
            Level::Warn,
            &format!(
                "audio toc not registered book {book_id}: {} {}",
                error.code, error.message
            ),
        ),
        Err(error) => log_toc(
            app,
            Level::Warn,
            &format!("audio toc preparation failed book {book_id}: {error}"),
        ),
    }
}

/// Record one TOC-preparation fact without ever failing the play over it.
///
/// The mirror of `log_playback` in `mod.rs`: `try_state`, not `state`, so a
/// missing diagnostics handle cannot turn a logging miss into a play refusal.
fn log_toc(app: &AppHandle, level: Level, message: &str) {
    if let Some(diagnostics) =
        app.try_state::<std::sync::Arc<pocketlibrary_core::diagnostics::Diagnostics>>()
    {
        diagnostics.append(level, "align.follow", message);
    }
}

fn prepare(app: &AppHandle, book_id: i64) -> Result<AudioTocPlan, ApiError> {
    let result = prepare_inner(app, book_id);
    if result.is_err() {
        // A failed preparation must leave nothing registered: a patch
        // measured for a previous Book would otherwise be spliced into
        // this Book's reads (unknown length included) on the next open.
        clear_patch(app);
    }
    result
}

fn prepare_inner(app: &AppHandle, book_id: i64) -> Result<AudioTocPlan, ApiError> {
    #[cfg(target_os = "android")]
    {
        use pocketlibrary_core::Api;
        use tauri::Manager;
        use tauri_plugin_android_fs::AndroidFsExt;

        let api = app.state::<Api>();
        let files = api.narration_files(book_id)?;
        if files.is_empty() {
            clear_patch(app);
            return Ok(AudioTocPlan::refused("that Book has no narration"));
        }
        if files.len() != 1 {
            clear_patch(app);
            return Ok(AudioTocPlan::refused(
                "a multi-file narration has no single Xing table to correct",
            ));
        }
        let file = &files[0];
        // Only an MP3 can carry a Xing header. Walking any other container
        // (an .m4b, say) would scan compressed bytes for a frame sync that
        // means nothing there, on every play, to no purpose.
        let is_mp3 = std::path::Path::new(&file.path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mp3"));
        if !is_mp3 {
            clear_patch(app);
            return Ok(AudioTocPlan::refused(
                "only an MP3 narration carries a Xing table to correct",
            ));
        }
        let token = api.library_folder()?.ok_or_else(|| {
            crate::api_error(
                "library_unavailable",
                "No library folder has been chosen yet.",
            )
        })?;
        let source = crate::SafSource::new(app.android_fs(), crate::parse_folder_token(&token));
        let uri = source.uri_for_path(&file.path)?.ok_or_else(|| {
            crate::api_error(
                "narration_missing",
                "The narration file could not be found.",
            )
        })?;
        let mut handle = app.android_fs().open_file_readable(&uri).map_err(|error| {
            crate::api_error(
                "read_failed",
                format!("The audio could not be opened: {error}"),
            )
        })?;
        let size = handle.metadata().map(|m| m.len()).unwrap_or(0);

        let data_dir = app.path().app_data_dir().map_err(|error| {
            crate::logged_error("audio_toc", "The TOC could not be prepared.", error)
        })?;
        let cache_path = cache_path(&data_dir, &file.path, size);
        let (cached_toc, cached) = match read_cache(&cache_path) {
            Some(stored) => (stored, true),
            None => {
                let walked = pocketlibrary_spine::audio::corrected_xing_toc(&mut handle).map_err(
                    |error| {
                        crate::log_diag(
                            app,
                            Level::Info,
                            "align.follow",
                            &format!("audio toc walk refused book {book_id}: {error}"),
                        );
                        crate::api_error(
                            "audio_toc_walk",
                            format!("The narration could not be measured: {error}"),
                        )
                    },
                )?;
                let stored = CachedToc {
                    toc: walked.toc.to_vec(),
                    xing_offset: walked.xing_offset,
                    toc_offset: walked.toc_offset,
                    magic_offset: walked.magic_offset,
                    data_size: walked.data_size,
                    duration_ms: walked.duration_ms,
                    frame_count: walked.frame_count,
                    max_shift_ms: walked.max_shift_ms,
                };
                let _ = serde_json::to_vec(&stored).map(|bytes| {
                    let _ = std::fs::write(&cache_path, bytes);
                });
                (stored, false)
            }
        };

        register_patch(
            app,
            cached_toc.toc_offset,
            cached_toc.magic_offset,
            &cached_toc.toc,
        )?;
        crate::log_diag(
            app,
            Level::Info,
            "align.follow",
            &format!(
                "audio toc corrected book {book_id}: max shift {} ms (cached {cached})",
                cached_toc.max_shift_ms
            ),
        );
        Ok(AudioTocPlan {
            corrected: true,
            reason: None,
            xing_offset: Some(cached_toc.xing_offset),
            toc_offset: Some(cached_toc.toc_offset),
            magic_offset: Some(cached_toc.magic_offset),
            data_size: Some(cached_toc.data_size),
            duration_ms: Some(cached_toc.duration_ms),
            frame_count: Some(cached_toc.frame_count),
            max_shift_ms: Some(cached_toc.max_shift_ms),
            toc: Some(cached_toc.toc.clone()),
            cached,
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        let _ = book_id;
        Ok(AudioTocPlan::refused(
            "the corrected TOC needs the Android build",
        ))
    }
}

/// The cache file for one narration file version.
///
/// Known limit: the key is path+size, so replacing a file at the same path
/// with a different file of exactly the same size reuses the old walk.
fn cache_path(data_dir: &std::path::Path, path: &str, size: u64) -> std::path::PathBuf {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    size.hash(&mut hasher);
    data_dir.join(format!("audio-toc-{:016x}.json", hasher.finish()))
}

fn read_cache(path: &std::path::Path) -> Option<CachedToc> {
    let bytes = std::fs::read(path).ok()?;
    let stored: CachedToc = serde_json::from_slice(&bytes).ok()?;
    (stored.toc.len() == 100).then_some(stored)
}

#[cfg(target_os = "android")]
fn register_patch(
    app: &AppHandle,
    offset: u64,
    magic_offset: u64,
    toc: &[u8],
) -> Result<(), ApiError> {
    use tauri::Manager;

    let handle = app
        .try_state::<super::android::AndroidAudio>()
        .map(|state| state.0.clone())
        .ok_or_else(|| {
            crate::api_error("playback_unavailable", "The Android player is unavailable.")
        })?;
    let toc_json: Vec<u64> = toc.iter().map(|byte| u64::from(*byte)).collect();
    // Synchronous on purpose: prepare() already runs on a blocking thread,
    // like every SAF call in this shell.
    handle
        .run_mobile_plugin::<serde_json::Value>(
            "setCorrectedToc",
            serde_json::json!({ "offset": offset, "magicOffset": magic_offset, "toc": toc_json }),
        )
        .map(|_| ())
        .map_err(|error| {
            crate::api_error(
                "playback_failed",
                format!("The TOC could not be registered: {error}"),
            )
        })
}

#[cfg(target_os = "android")]
fn clear_patch(app: &AppHandle) {
    use tauri::Manager;

    if let Some(state) = app.try_state::<super::android::AndroidAudio>() {
        let _ = state
            .0
            .run_mobile_plugin::<serde_json::Value>("clearCorrectedToc", serde_json::json!({}));
    }
}

#[cfg(not(target_os = "android"))]
fn register_patch(
    _app: &AppHandle,
    _offset: u64,
    _magic_offset: u64,
    _toc: &[u8],
) -> Result<(), ApiError> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn clear_patch(_app: &AppHandle) {}
