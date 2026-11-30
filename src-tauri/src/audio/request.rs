//! Resolving one Book into the ordered playlist an Android service plays.
//!
//! The wire carries no library paths: every chapter file is resolved to a SAF
//! document URI here, and a missing file refuses the whole set. Nothing is
//! skipped silently, because the chapter marks the Listen view seeks against
//! assume every file is present.

use tauri::{AppHandle, Manager};

use pocketlibrary_core::{Api, ApiError, FileSource, NarrationFile, NarrationShape, Timeline};

/// One entry of the Media3 playlist: a resolved document and its length.
pub struct PlayItem {
    /// The chapter's label, used as the item's subtitle; the Book's own title
    /// stays on every item so the notification never shows a file name.
    pub title: String,
    pub uri: String,
    pub duration_ms: i64,
}

/// Everything the native player needs for one Book's narration.
pub struct PlayRequest {
    /// The files in listening order, one Media3 item each.
    pub items: Vec<PlayItem>,
    pub title: String,
    pub author: String,
    pub artwork: Option<String>,
    /// The same files as one timeline, for mapping positions.
    pub timeline: Timeline,
}

/// Resolve the Book, its narration files and a jacket file.
///
/// Runs on a blocking thread: `get_book_detail` may re-extract a cover and
/// `uri_for_path` walks the granted tree once per file.
pub fn play_request(app: &AppHandle, book_id: i64) -> Result<PlayRequest, ApiError> {
    use tauri_plugin_android_fs::AndroidFsExt;

    let api = app.state::<Api>();
    let book = api.book(book_id)?;
    let narration = api
        .narration(book_id)?
        .ok_or_else(|| crate::api_error("no_narration", "That Book has no narration to play."))?;
    if narration.missing {
        return Err(narration_missing());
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

    let files = api.narration_files(book_id)?;
    if files.is_empty()
        || (narration.shape == NarrationShape::Mp3Set && narration.chapters.is_empty())
    {
        // A set with no chapter list would resolve to its folder, which is not
        // a playable document. Treat it as the missing narration it is.
        return Err(narration_missing());
    }

    let source = crate::SafSource::new(app.android_fs(), root);
    let fs = app.android_fs();
    let mut items = Vec::with_capacity(files.len());
    for file in &files {
        let uri = source
            .uri_for_path(&file.path)?
            .ok_or_else(narration_missing)?;
        // Opening proves the document is present and still permissioned. A set
        // is all-or-nothing: a hole would play as if that chapter never existed.
        fs.open_file_readable(&uri)
            .map_err(|_| narration_missing())?;
        items.push(PlayItem {
            title: file.title.clone(),
            uri: uri.uri,
            duration_ms: file.duration_ms,
        });
    }

    let artwork = write_artwork(app, &api, book_id, &source as &dyn FileSource);

    Ok(PlayRequest {
        items,
        title: book.title,
        author: book.authors.join(", "),
        artwork,
        timeline: Timeline::from_files(&files),
    })
}

/// The timeline of a known narration without touching SAF.
///
/// Used when a live service is resumed and Rust only needs the offsets again.
pub fn timeline_for(app: &AppHandle, book_id: i64) -> Result<Timeline, ApiError> {
    let files: Vec<NarrationFile> = app.state::<Api>().narration_files(book_id)?;
    Ok(Timeline::from_files(&files))
}

/// The one refusal message for a set whose files cannot all be played.
fn narration_missing() -> ApiError {
    crate::api_error(
        "narration_missing",
        "The narration is missing from the library folder.",
    )
}

/// Write the cached jacket to a file the notification's image loader can read.
///
/// Media3 accepts a `file://` URI inside the app process, so no FileProvider
/// grant is needed for the service's own notification.
pub fn write_artwork(
    app: &AppHandle,
    api: &Api,
    book_id: i64,
    source: &dyn FileSource,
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
