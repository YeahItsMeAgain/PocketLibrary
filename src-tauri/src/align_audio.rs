//! Decode one narration chapter to the PCM the aligner wants.
//!
//! Android hands us a real `std::fs::File` through SAF, so symphonia can seek
//! to a container chapter mark and decode only that chapter. Host checks may
//! use an absolute path. Nothing is accumulated into a whole-file buffer.
//! The decode itself lives in `spine::audio`, so a host harness hears exactly
//! the samples the phone does.

use std::path::Path;

use pocketlibrary_spine::align::AudioClip;
use pocketlibrary_spine::audio::{MAX_DECODE_MS as MAX_DECODE_MS_IN_ENGINE, decode_source};

/// The most audio one decode may hold in memory; the engine owns the limit.
pub const MAX_DECODE_MS: i64 = MAX_DECODE_MS_IN_ENGINE;

/// Decode `duration_ms` from `start_ms`. The caller owns cancellation at the
/// chapter boundary; decoding one chapter is bounded by the chapter length.
pub fn decode_chapter(
    app: &tauri::AppHandle,
    path: &str,
    start_ms: i64,
    duration_ms: i64,
) -> Result<AudioClip, String> {
    if duration_ms <= 0 {
        return Err(format!(
            "cannot decode {path}: the requested span has no length"
        ));
    }
    if duration_ms > MAX_DECODE_MS {
        return Err(format!(
            "cannot decode {} minutes at once; alignment takes one bounded window at a time",
            duration_ms / 60_000
        ));
    }
    let file = open_audio(app, path)?;
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    decode_source(Box::new(file), extension, start_ms, duration_ms)
        .map_err(|error| format!("{path}: {error}"))
}

#[cfg(target_os = "android")]
fn open_audio(app: &tauri::AppHandle, path: &str) -> Result<std::fs::File, String> {
    use tauri::Manager as _;
    use tauri_plugin_android_fs::AndroidFsExt as _;

    let Some(api) = app.try_state::<pocketlibrary_core::Api>() else {
        return Err("The library is still opening.".to_owned());
    };
    let token = api
        .library_folder()
        .map_err(|error| error.message)?
        .ok_or_else(|| "no library folder has been chosen".to_owned())?;
    let root = crate::parse_folder_token(&token);
    if !crate::grant_is_valid(app, &root) {
        return Err("the library folder is no longer accessible".to_owned());
    }
    let source = crate::SafSource::new(app.android_fs(), root);
    let uri = source
        .uri_for_path(path)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("{path} was not found in the library folder"))?;
    app.android_fs()
        .open_file_readable(&uri)
        .map_err(|error| format!("open {path}: {error}"))
}

#[cfg(not(target_os = "android"))]
fn open_audio(_app: &tauri::AppHandle, path: &str) -> Result<std::fs::File, String> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("audio decoding without SAF needs an absolute ALIGN_AUDIO_DIR path".to_owned());
    }
    std::fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))
}
