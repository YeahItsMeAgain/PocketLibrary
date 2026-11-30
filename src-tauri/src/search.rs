//! Search commands for the front desk.
//!
//! Libgen search, Memory of the World and the audio providers belong to the
//! headless core; these are the wire wrappers.
//! They live here rather than in `lib.rs` so the entry point stays setup and
//! registration, which is its documented follow-up.

use pocketlibrary_core::{
    Api, ApiError, AudioPreview, LibgenResult, ResultCover, SearchPage, SearchQuery,
};

/// Search Libgen from the front desk. Network work runs on the async runtime;
/// the provider keeps mirror health in memory between calls.
#[tauri::command]
pub async fn search_libgen(
    api: tauri::State<'_, Api>,
    query: SearchQuery,
) -> Result<SearchPage, ApiError> {
    api.search_libgen(query).await
}

/// Search every selected catalogue. A text search carries Libgen and Memory of
/// the World with a per-source report; an audio search asks the audio sources.
#[tauri::command]
pub async fn search_catalog(
    api: tauri::State<'_, Api>,
    query: SearchQuery,
) -> Result<SearchPage, ApiError> {
    api.search_catalog(query).await
}

/// The opening seconds of one audio row, over a bounded range. No download is
/// queued and no bytes are cached as a book.
#[tauri::command]
pub async fn audio_preview(
    api: tauri::State<'_, Api>,
    result: LibgenResult,
    seconds: u32,
) -> Result<AudioPreview, ApiError> {
    api.audio_preview(result, seconds).await
}

/// Stop a preview that is still preparing. A sample already in memory has no
/// session left; this only ends the read and removes its temp data.
#[tauri::command]
pub fn cancel_audio_preview(api: tauri::State<'_, Api>, key: String) -> Result<(), ApiError> {
    api.cancel_audio_preview(key)
}

/// Resolve one result's cover to a data URL. The WebView never fetches a
/// mirror URL itself; Rust owns the cache, the Referer header and the timeout.
#[tauri::command]
pub async fn result_cover(
    api: tauri::State<'_, Api>,
    md5: String,
    cover_url: Option<String>,
    size: String,
) -> Result<ResultCover, ApiError> {
    api.result_cover(&md5, cover_url.as_deref(), &size).await
}
