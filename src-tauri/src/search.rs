//! Search commands for the front desk.
//!
//! Libgen search and the opt-in Memory of the World catalogue belong to the
//! headless core; these are the wire wrappers, the provider switch included.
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

/// Search every enabled catalogue. With Memory of the World off this is
/// exactly `search_libgen`; with it on the page carries a per-source report.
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

/// The persisted second-catalogue switch (off by default).
#[tauri::command]
pub fn motw_enabled(api: tauri::State<'_, Api>) -> Result<bool, ApiError> {
    api.motw_enabled()
}

/// Turn Memory of the World on or off for user searches.
#[tauri::command]
pub fn set_motw_enabled(api: tauri::State<'_, Api>, enabled: bool) -> Result<bool, ApiError> {
    api.set_motw_enabled(enabled)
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
