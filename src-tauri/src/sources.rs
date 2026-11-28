//! Source-discovery commands for Settings.
//!
//! The discovery itself belongs to the headless core; these are the wire
//! wrappers. They live here rather than in `lib.rs` so the entry point stays
//! setup and registration, which is its documented follow-up.

use pocketlibrary_core::{Api, ApiError, SourceStatus};

/// The cached source-discovery view for Settings.
#[tauri::command]
pub fn source_status(api: tauri::State<'_, Api>) -> SourceStatus {
    api.source_status()
}

/// Refresh discovery now, bypassing the cache TTL. Never fails: an outage is
/// reported in `lastError` while the last good list stays active.
#[tauri::command]
pub async fn refresh_sources(api: tauri::State<'_, Api>) -> Result<SourceStatus, ApiError> {
    Ok(api.refresh_sources().await)
}
