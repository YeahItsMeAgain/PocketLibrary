//! The corrected-Xing-TOC patch, prepared for the native player before play.
//!
//! Preparation walks the narration file (or reads the cached walk) and
//! registers the corrected TOC with the native player, bound to this Book
//! and its item URI. The player's data source then splices those 100 bytes
//! into reads overlapping the Xing frame, erases the Xing magic and reports
//! an unknown stream length — forcing Media3's frame-accurate index seeker
//! instead of the file's own table (see
//! `docs/research/mp3-index-seeking.md`). Registration must land before the
//! play command reaches the service, because the extractor snapshots its
//! seeker at prepare.
//!
//! The walk is two passes over the whole file, so the play tap never awaits
//! it unbounded: [`prepare_for_play`] first probes the cache (a hit
//! registers immediately), and on a miss it keeps a per-Book background
//! walk (deduped — a second tap never starts a second walk) and waits only
//! a bounded budget for it. On timeout the play proceeds unpatched this
//! session; when the walk finishes it registers and applies from the next
//! load. Every preparation clears any earlier registration first, so a
//! refusal or failure always leaves nothing registered.

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use pocketlibrary_core::ApiError;
use pocketlibrary_core::diagnostics::Level;
use tauri::{AppHandle, Manager};

/// Cache entry format. Bump when the meaning of the stored walk changes;
/// older entries fail the version check and are re-walked.
const CACHE_VERSION: u32 = 2;

/// How long the play path waits for a background walk before playing
/// unpatched this session. The walk continues in the background either way.
const PREPARE_BUDGET: Duration = Duration::from_secs(4);
const PREPARE_POLL: Duration = Duration::from_millis(100);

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
    version: u32,
    toc: Vec<u8>,
    xing_offset: u64,
    toc_offset: u64,
    magic_offset: u64,
    data_size: u64,
    duration_ms: i64,
    frame_count: u64,
    max_shift_ms: i64,
}

/// What one blocking preparation pass concluded.
enum PrepOutcome {
    /// Registered with the player; the plan says what was measured.
    Corrected(AudioTocPlan),
    /// Nothing registered, by refusal (the patch was cleared first).
    Refused(String),
    /// Probe only: no usable cache entry, and this pass must not walk.
    NeedsWalk,
}

/// What the play path's cache probe concluded.
enum ProbeOutcome {
    Corrected(AudioTocPlan),
    Refused(String),
    NeedsWalk,
    /// A preformatted failure (error code and message, or a join error).
    Failed(String),
}

/// Books with a background walk currently running. The play path polls this
/// for its bounded wait; membership is also the dedupe: a second tap sees
/// the entry and polls instead of spawning a second walk.
static IN_FLIGHT: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();

fn in_flight_books() -> &'static Mutex<HashSet<i64>> {
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

fn walk_in_flight(book_id: i64) -> bool {
    in_flight_books()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .contains(&book_id)
}

/// Prepare (or clear) the corrected-TOC patch for one Book's narration.
#[tauri::command]
pub async fn audio_xing_toc(app: AppHandle, book_id: i64) -> Result<AudioTocPlan, ApiError> {
    let log_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || prepare(&app, book_id))
        .await
        .map_err(|error| {
            crate::api_error(
                "playback_failed",
                format!("The TOC preparation failed: {error}"),
            )
        })?;
    if let Ok(plan) = &result {
        if plan.corrected {
            crate::log_diag(
                &log_app,
                Level::Info,
                "align.follow",
                &corrected_line(book_id, plan),
            );
        }
    }
    result
}

/// Prepare the patch for a play about to reach the Kotlin service.
///
/// A cache hit registers here and now, before the play command. A miss
/// keeps (or starts) the Book's single background walk and waits at most
/// [`PREPARE_BUDGET`] for it; on timeout the play proceeds unpatched this
/// session and the walk's completion applies from the next load. The
/// result never fails the play: refusal or failure is logged and playback
/// proceeds with nothing registered.
pub(crate) async fn prepare_for_play(app: &AppHandle, book_id: i64) {
    match probe(app, book_id).await {
        ProbeOutcome::Corrected(plan) => {
            log_toc(app, Level::Info, &corrected_line(book_id, &plan));
            return;
        }
        ProbeOutcome::Refused(reason) => {
            log_toc(
                app,
                Level::Warn,
                &format!("audio toc not registered book {book_id}: {reason}"),
            );
            return;
        }
        ProbeOutcome::Failed(message) => {
            log_toc(
                app,
                Level::Warn,
                &format!("audio toc not registered book {book_id}: {message}"),
            );
            return;
        }
        ProbeOutcome::NeedsWalk => {}
    }

    ensure_background_walk(app.clone(), book_id);
    let deadline = Instant::now() + PREPARE_BUDGET;
    loop {
        if !walk_in_flight(book_id) {
            break;
        }
        if Instant::now() >= deadline {
            log_toc(
                app,
                Level::Warn,
                &format!(
                    "audio toc preparation still running book {book_id}; playing unpatched this session"
                ),
            );
            return;
        }
        tokio::time::sleep(PREPARE_POLL).await;
    }

    // The walk finished inside the budget: probe once more so a cache hit
    // registers now, before the play command — the only moment the
    // "corrected" claim is true.
    match probe(app, book_id).await {
        ProbeOutcome::Corrected(plan) => {
            log_toc(app, Level::Info, &corrected_line(book_id, &plan));
        }
        ProbeOutcome::Refused(reason) => {
            log_toc(
                app,
                Level::Warn,
                &format!("audio toc not registered book {book_id}: {reason}"),
            );
        }
        ProbeOutcome::Failed(message) => {
            log_toc(
                app,
                Level::Warn,
                &format!("audio toc not registered book {book_id}: {message}"),
            );
        }
        ProbeOutcome::NeedsWalk => {
            log_toc(
                app,
                Level::Warn,
                &format!(
                    "audio toc not registered book {book_id}: the walk did not produce a patch"
                ),
            );
        }
    }
}

/// The "correction is in effect" line. Only logged by paths that completed
/// registration before the play command they precede (the play-path probe
/// and the synchronous command); background completion logs
/// "prepared … (applies from next load)" instead.
fn corrected_line(book_id: i64, plan: &AudioTocPlan) -> String {
    format!(
        "audio toc corrected book {book_id}: max shift {} ms (cached {})",
        plan.max_shift_ms.unwrap_or(0),
        plan.cached
    )
}

/// One cache probe on a blocking thread: register from a verified cache
/// hit, or report that a walk is needed. Never walks.
async fn probe(app: &AppHandle, book_id: i64) -> ProbeOutcome {
    let task_app = app.clone();
    match tauri::async_runtime::spawn_blocking(move || prepare_inner(&task_app, book_id, false))
        .await
    {
        Ok(Ok(PrepOutcome::Corrected(plan))) => ProbeOutcome::Corrected(plan),
        Ok(Ok(PrepOutcome::Refused(reason))) => ProbeOutcome::Refused(reason),
        Ok(Ok(PrepOutcome::NeedsWalk)) => ProbeOutcome::NeedsWalk,
        Ok(Err(error)) => ProbeOutcome::Failed(format!("{} {}", error.code, error.message)),
        Err(error) => ProbeOutcome::Failed(format!("{error}")),
    }
}

/// Start this Book's background walk unless one is already running.
///
/// The walk itself runs on a blocking thread (every SAF call in this shell
/// does); the async wrapper removes the in-flight entry however the blocking
/// task ends, so a panicking walk cannot wedge the Book forever.
fn ensure_background_walk(app: AppHandle, book_id: i64) {
    {
        let mut books = in_flight_books()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !books.insert(book_id) {
            return;
        }
    }
    tauri::async_runtime::spawn(async move {
        let task_app = app.clone();
        let _ =
            tauri::async_runtime::spawn_blocking(move || background_prepare(&task_app, book_id))
                .await;
        in_flight_books()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&book_id);
    });
}

/// The background walk's completion, logged honestly: registration is done,
/// but this session's already-open extractor has not read it.
fn background_prepare(app: &AppHandle, book_id: i64) {
    match prepare(app, book_id) {
        Ok(plan) if plan.corrected => crate::log_diag(
            app,
            Level::Info,
            "align.follow",
            &format!("audio toc prepared book {book_id} (applies from next load)"),
        ),
        Ok(plan) => crate::log_diag(
            app,
            Level::Warn,
            "align.follow",
            &format!(
                "audio toc not registered book {book_id}: {}",
                plan.reason.as_deref().unwrap_or("refused")
            ),
        ),
        // The walk-refusal line was already logged inside the preparation.
        Err(error) if error.code == "audio_toc_walk" => {}
        Err(error) => crate::log_diag(
            app,
            Level::Warn,
            "align.follow",
            &format!(
                "audio toc preparation failed book {book_id}: {} {}",
                error.code, error.message
            ),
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
    match prepare_inner(app, book_id, true) {
        Ok(PrepOutcome::Corrected(plan)) => Ok(plan),
        Ok(PrepOutcome::Refused(reason)) => Ok(AudioTocPlan::refused(reason)),
        // Unreachable with walk=true; refuse rather than guess.
        Ok(PrepOutcome::NeedsWalk) => Ok(AudioTocPlan::refused("the walk did not run")),
        Err(error) => {
            // A failed preparation must leave nothing registered: a patch
            // measured for a previous Book would otherwise be spliced into
            // this Book's reads (unknown length included) on the next open.
            clear_patch(app);
            Err(error)
        }
    }
}

/// One preparation pass. Always clears any earlier registration first, so
/// every refusal, failure and miss leaves the player unpatched rather than
/// carrying a predecessor's patch. With `walk=false` this is the play
/// path's probe: a verified cache hit registers, anything else that would
/// need measuring reports `NeedsWalk` instead of measuring.
fn prepare_inner(app: &AppHandle, book_id: i64, walk: bool) -> Result<PrepOutcome, ApiError> {
    clear_patch(app);

    #[cfg(target_os = "android")]
    {
        use pocketlibrary_core::Api;
        use tauri::Manager;
        use tauri_plugin_android_fs::AndroidFsExt;

        let api = app.state::<Api>();
        let files = api.narration_files(book_id)?;
        if files.is_empty() {
            return Ok(PrepOutcome::Refused(
                "that Book has no narration".to_owned(),
            ));
        }
        if files.len() != 1 {
            return Ok(PrepOutcome::Refused(
                "a multi-file narration has no single Xing table to correct".to_owned(),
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
            return Ok(PrepOutcome::Refused(
                "only an MP3 narration carries a Xing table to correct".to_owned(),
            ));
        }
        if file.duration_ms <= 0 {
            // The walked duration is not plumbed into the MediaItem (the
            // catalogue owns it); with the seeker's duration unset a
            // patched session would show 0 until EOF. Say so in the log
            // rather than silently.
            crate::log_diag(
                app,
                Level::Warn,
                "align.follow",
                &format!(
                    "audio toc: book {book_id} has no catalogue duration; a patched session shows duration 0 until EOF"
                ),
            );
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

        // A cache hit is only trusted if the file still carries the Xing
        // magic at the cached offset: a same-path, same-size replacement
        // re-walks instead of inheriting a stranger's offsets.
        let hit = read_cache(&cache_path)
            .filter(|stored| magic_matches(&mut handle, stored.magic_offset));
        let (stored, cached) = match hit {
            Some(stored) => (stored, true),
            None => {
                if !walk {
                    return Ok(PrepOutcome::NeedsWalk);
                }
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
                    version: CACHE_VERSION,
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
            book_id,
            &uri.uri,
            stored.toc_offset,
            stored.magic_offset,
            &stored.toc,
        )?;
        Ok(PrepOutcome::Corrected(corrected_plan(&stored, cached)))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, book_id, walk);
        Ok(PrepOutcome::Refused(
            "the corrected TOC needs the Android build".to_owned(),
        ))
    }
}

fn corrected_plan(stored: &CachedToc, cached: bool) -> AudioTocPlan {
    AudioTocPlan {
        corrected: true,
        reason: None,
        xing_offset: Some(stored.xing_offset),
        toc_offset: Some(stored.toc_offset),
        magic_offset: Some(stored.magic_offset),
        data_size: Some(stored.data_size),
        duration_ms: Some(stored.duration_ms),
        frame_count: Some(stored.frame_count),
        max_shift_ms: Some(stored.max_shift_ms),
        toc: Some(stored.toc.clone()),
        cached,
    }
}

/// Does the open file still carry the Xing magic at `magic_offset`?
#[cfg(target_os = "android")]
fn magic_matches(handle: &mut (impl std::io::Read + std::io::Seek), magic_offset: u64) -> bool {
    use std::io::SeekFrom;

    let mut magic = [0u8; 4];
    handle.seek(SeekFrom::Start(magic_offset)).is_ok()
        && handle.read_exact(&mut magic).is_ok()
        && &magic == b"Xing"
}

/// The cache file for one narration file version.
///
/// Known limit: the key is path+size, so replacing a file at the same path
/// with a different file of exactly the same size is only caught by the
/// magic verification on a hit (and then re-walked into this same slot).
fn cache_path(data_dir: &std::path::Path, path: &str, size: u64) -> std::path::PathBuf {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    size.hash(&mut hasher);
    data_dir.join(format!("audio-toc-{:016x}.json", hasher.finish()))
}

fn read_cache(path: &std::path::Path) -> Option<CachedToc> {
    let bytes = std::fs::read(path).ok()?;
    let stored: CachedToc = serde_json::from_slice(&bytes).ok()?;
    (stored.version == CACHE_VERSION && stored.toc.len() == 100).then_some(stored)
}

#[cfg(target_os = "android")]
fn register_patch(
    app: &AppHandle,
    book_id: i64,
    uri: &str,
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
            serde_json::json!({
                "offset": offset,
                "magicOffset": magic_offset,
                "toc": toc_json,
                "bookId": book_id,
                "uri": uri,
            }),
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
    _book_id: i64,
    _uri: &str,
    _offset: u64,
    _magic_offset: u64,
    _toc: &[u8],
) -> Result<(), ApiError> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn clear_patch(_app: &AppHandle) {}
