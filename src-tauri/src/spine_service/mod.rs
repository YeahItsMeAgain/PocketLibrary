//! Per-book spine generation and its on-disk cache.
//!
//! The Tauri commands are thin wrappers over `SpineService`. The heavy work
//! (image decode, ONNX inference, JPEG encode) happens on a blocking thread and
//! is guarded per book, so two UI calls cannot run the engine for the same book
//! at once. Results live under `<app data>/spine/books/<cache-key>/`, keyed by
//! the catalog content hash, a hash of the active cover bytes, the page count
//! and the model bundle id.
//!
//! Nothing here touches the network. Models come from `spine_assets`, which
//! fetches the hosted spine pack on first use (or reads the host-dev files)
//! and sets `ORT_DYLIB_PATH`.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::time::SystemTime;

#[cfg(test)]
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[cfg(test)]
use pocketlibrary_core::spine_cache::ARTIFACT_FILE;
use pocketlibrary_core::spine_cache::SpineCache;
use pocketlibrary_core::spine_cache::cache_key as spine_cache_key;
use pocketlibrary_core::spine_strip;
use pocketlibrary_core::{Api, ApiError, Book};
use pocketlibrary_spine::{BookInput, Engine, Models, Stage};
#[cfg(test)]
use pocketlibrary_spine::{SPINE_H, SPINE_W};

use crate::spine_assets::{self, SpineModelPaths};

/// Model bundle version. Part of the cache key and the status payload. One
/// source with the installed directory name: `spine_assets::BUNDLE_ID`.
pub const BUNDLE_ID: &str = crate::spine_assets::BUNDLE_ID;
/// Page estimate used when a book has no reliable page count.
const ESTIMATED_PAGES: u32 = 320;

// The wire shape lives in core with the projection that produces it, so the
// real generation → cache → strip path is host-testable. Re-exported here for
// the command signatures and the shell's tests.
#[cfg(test)]
pub use pocketlibrary_core::spine_strip::CropBox;
pub use pocketlibrary_core::spine_strip::{SpineArtifact, SpineCachedStrip};

/// Engine availability, surfaced by `spine_status`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpineStatus {
    /// "ready" | "bundled" | "missing" | "error"
    pub models: &'static str,
    pub bundle_id: &'static str,
    pub bytes: u64,
    /// Directory holding the model files, when it can be resolved.
    pub model_path: Option<String>,
    /// True when every required model file is present on disk.
    pub model_present: bool,
    pub error: Option<String>,
}

/// The managed Tauri state. Everything that needs I/O is lazy: a status call
/// resolves the models once, and the engine is only built on first generation.
pub struct SpineService {
    app_data_dir: PathBuf,
    cache: SpineCache,
    models: Mutex<Option<Result<SpineModelPaths, String>>>,
    engine: Mutex<Option<Arc<Engine>>>,
    in_flight: Mutex<HashSet<i64>>,
}

impl SpineService {
    pub fn new(app_data_dir: PathBuf) -> Self {
        let cache = SpineCache::new(&app_data_dir);
        Self {
            app_data_dir,
            cache,
            models: Mutex::new(None),
            engine: Mutex::new(None),
            in_flight: Mutex::new(HashSet::new()),
        }
    }

    /// Generate or reuse one book's spine. Call from a blocking thread.
    pub fn generate(&self, book_id: i64, api: &Api) -> Result<SpineArtifact, ApiError> {
        self.generate_with_progress(book_id, api, |_| {})
    }

    /// Generate with a coarse stage callback for the queue's progress events.
    pub fn generate_with_progress(
        &self,
        book_id: i64,
        api: &Api,
        mut progress: impl FnMut(Stage),
    ) -> Result<SpineArtifact, ApiError> {
        let book = find_book(api, book_id)?;
        let book = self.ensure_cover(book_id, book, api)?;
        let prepared = self.prepare(book_id, &book)?;

        // A cached artifact is only reusable when it is real shelf art. A
        // `fallback` verdict or an entry whose strip cannot decode must go
        // through the engine again; otherwise a failed book looks "done"
        // forever while the wall keeps the cloth spine.
        if let Some(artifact) = spine_strip::read_artifact(&prepared.dir)
            && spine_strip::shelf_strip(&prepared.dir).is_some()
        {
            return Ok(artifact);
        }

        if !self.begin(book_id) {
            // The first call may have completed between the cache check and the
            // guard; prefer its result over an "in progress" error.
            if let Some(artifact) = spine_strip::read_artifact(&prepared.dir) {
                return Ok(artifact);
            }
            return Err(api_error(
                "spine_in_progress",
                "A spine for this book is already being generated.",
            ));
        }
        let _guard = InFlight {
            service: self,
            book_id,
        };

        let engine = self.engine()?;
        let staged = self.cache.staged_dir(&prepared.key);
        self.cache.discard(&staged);

        engine
            .generate_with_progress(&prepared.input, &staged, &mut progress)
            .map_err(|error| {
                let detail = format!("{error:#}");
                eprintln!("pocketlibrary spine {book_id}: {detail}");
                // The attention row and Settings carry this message, and Copy
                // logs carries the full chain. Without it an engine failure on
                // the phone is indistinguishable from a missing cover.
                spine_assets::log(
                    &self.app_data_dir,
                    &format!("engine failure: book {book_id} error={detail}"),
                );
                self.cache.discard(&staged);
                let short: String = detail.chars().take(320).collect();
                api_error(
                    "spine_failed",
                    format!("The on-device spine engine failed: {short}"),
                )
            })?;

        // The cache keeps only runtime files. Working copies are not needed by
        // any renderer and would otherwise count against the LRU budget.
        for working in ["source.jpg", "mask.png"] {
            let _ = fs::remove_file(staged.join(working));
        }

        let artifact = match artifact_from_dir(&staged, book_id).and_then(|mut artifact| {
            artifact.pages_approximate = prepared.pages_approximate;
            self.cache
                .write(&staged, &artifact)
                .map_err(|error| cache_error(error.to_string()))?;
            Ok(artifact)
        }) {
            Ok(artifact) => artifact,
            Err(error) => {
                self.cache.discard(&staged);
                return Err(error);
            }
        };
        self.cache
            .install(&staged, &prepared.key)
            .map_err(|error| cache_error(error.to_string()))?;
        self.cache.trim(Some(&prepared.dir));
        log_spine_result(&self.app_data_dir, book_id, &artifact);
        Ok(artifact)
    }

    /// Drop a deleted book's cache entries. The artifact records the book id,
    /// so this still works after the cover file has gone.
    pub fn remove_cache(&self, book_id: i64) {
        self.cache.remove_book(book_id);
    }

    /// Invalidate the cached model resolution (and any engine built from it).
    /// Called when the spine pack installs: the next resolution re-derives
    /// paths from the filesystem instead of trusting a pre-install result.
    pub fn invalidate_models(&self) {
        if let Ok(mut slot) = self.models.lock() {
            *slot = None;
        }
        if let Ok(mut engine) = self.engine.lock() {
            *engine = None;
        }
    }

    /// True when this book already has a shelf-eligible strip the wall can
    /// paint. An artifact that exists but cannot project, or that carries a
    /// `fallback` verdict, is *not* cached: the worker must regenerate it.
    pub fn is_cached(&self, book_id: i64, api: &Api) -> bool {
        let Ok(book) = find_book(api, book_id) else {
            return false;
        };
        let Ok(prepared) = self.prepare(book_id, &book) else {
            return false;
        };
        spine_strip::shelf_strip(&prepared.dir).is_some()
    }

    /// True when the models are installed. Read-only: a cached success is
    /// trusted, but failures are never cached, so an empty slot re-checks
    /// the filesystem — a pack installed after a missing-model error (by a
    /// background download, or by a previous process) is seen without a
    /// relaunch. Never builds an ONNX session and never downloads.
    pub fn models_ready(&self) -> bool {
        self.models_ready_with(|dir| spine_assets::cache_ready(dir))
    }

    fn models_ready_with(&self, fs_ready: impl FnOnce(&Path) -> bool) -> bool {
        {
            let slot = match self.models.lock() {
                Ok(slot) => slot,
                Err(_) => return false,
            };
            if matches!(slot.as_ref(), Some(Ok(_))) {
                return true;
            }
        }
        fs_ready(&self.app_data_dir)
    }

    /// Read a cached artifact without running inference. Call from a blocking
    /// thread because hashing the cover touches disk.
    pub fn artifact(&self, book_id: i64, api: &Api) -> Result<Option<SpineArtifact>, ApiError> {
        let book = find_book(api, book_id)?;
        // No cover means no job and no cache entry; the UI paints its
        // typographic plate instead of showing an error.
        let Ok(prepared) = self.prepare(book_id, &book) else {
            return Ok(None);
        };
        Ok(spine_strip::read_artifact(&prepared.dir))
    }

    /// Project every complete cache entry into a strip. The result includes
    /// `fallback` entries for diagnostics; shelf callers must keep only
    /// `SpineCachedStrip::is_shelf_eligible` rows. This is the launch fast path:
    /// it scans `spine/books/*/artifact.json` directly, so it never runs
    /// inference and never hashes a cover. Corrupt entries, and entries whose
    /// strip cannot be decoded, are skipped.
    ///
    /// Every call writes one summary line to `spine/spine.log` so an empty
    /// wall can be explained from a diagnostics export.
    pub fn cached_strips(&self) -> Vec<SpineCachedStrip> {
        self.cached_strips_report().strips
    }

    /// The same projection, plus the root that was scanned and the projection
    /// counts. `list_books` uses this once per shelf load to stamp strips into
    /// the book payload and to log exactly what the wall was given.
    pub fn cached_strips_report(&self) -> spine_strip::CachedStrips {
        let report = spine_strip::cached_strips(self.cache.books_dir());
        let root_state = if report.root.is_dir() {
            "present"
        } else {
            "missing"
        };
        spine_assets::log(
            &self.app_data_dir,
            &format!(
                "hydrate: scanned {}, projected {}, skipped {}, shelf {}, fallback {}, root {} ({root_state})",
                report.scanned,
                report.projected,
                report.skipped,
                report.shelf_eligible_count(),
                report.fallback_count(),
                report.root.display()
            ),
        );
        report
    }

    /// The app-data root the cache and the spine log live under.
    pub fn app_data_dir(&self) -> &Path {
        &self.app_data_dir
    }

    /// The ids whose artifacts are readable on disk, even when they are not
    /// usable shelf strips. Settings uses this for its "Artifact" column.
    pub fn artifact_book_ids(&self) -> HashSet<i64> {
        spine_strip::artifact_book_ids(self.cache.books_dir())
    }

    /// The single definition of done: a book is finished only when it owns a
    /// shelf-eligible projected strip. This decodes the strip, so it agrees
    /// exactly with `list_books` and with the Settings shelf column.
    pub fn shelf_book_ids(&self) -> HashSet<i64> {
        spine_strip::shelf_book_ids(self.cache.books_dir())
    }

    /// Report the model bundle state. Read-only: never resolves, downloads
    /// or installs anything — the answer is re-derived from the filesystem
    /// on every call, so a freshly installed pack shows as ready at once.
    /// Never builds the engine.
    pub fn status(&self) -> SpineStatus {
        match spine_assets::ready_model_paths(&self.app_data_dir) {
            Some(paths) => SpineStatus {
                models: READY_STATE,
                bundle_id: BUNDLE_ID,
                bytes: bundle_bytes(&paths),
                model_path: paths.det.parent().map(|path| path.display().to_string()),
                model_present: models_present(&paths),
                error: None,
            },
            None => SpineStatus {
                models: "missing",
                bundle_id: BUNDLE_ID,
                bytes: 0,
                model_path: Some(self.models_dir().display().to_string()),
                model_present: false,
                error: Some("models missing".to_owned()),
            },
        }
    }

    fn models_dir(&self) -> PathBuf {
        self.app_data_dir
            .join("spine")
            .join("models")
            .join(crate::spine_assets::MODEL_DIR_NAME)
    }

    /// Repair a missing cover before generation.
    ///
    /// A cache-cleared or moved cover used to fail the job anonymously. The
    /// catalog already knows how to restore one from the book file (or draw a
    /// deterministic plate), so run that path first. Only an actual failure to
    /// produce a readable cover file becomes `cover_missing`.
    fn ensure_cover(&self, book_id: i64, book: Book, api: &Api) -> Result<Book, ApiError> {
        let present = book
            .cover_path
            .as_deref()
            .map(Path::new)
            .is_some_and(Path::is_file);
        if present {
            return Ok(book);
        }
        spine_assets::log(
            &self.app_data_dir,
            &format!(
                "cover repair: book {book_id} title={:?} previous={:?}",
                book.title, book.cover_path
            ),
        );
        match api.get_book_detail(book_id, None) {
            Ok(detail) => {
                let restored = detail
                    .book
                    .cover_path
                    .as_deref()
                    .map(Path::new)
                    .is_some_and(Path::is_file);
                if restored {
                    spine_assets::log(
                        &self.app_data_dir,
                        &format!(
                            "cover repair: book {book_id} title={:?} code=ok path={:?}",
                            detail.book.title, detail.book.cover_path
                        ),
                    );
                    Ok(detail.book)
                } else {
                    spine_assets::log(
                        &self.app_data_dir,
                        &format!(
                            "cover repair: book {book_id} title={:?} code=needs-cover message=\"restore produced no file\"",
                            book.title
                        ),
                    );
                    Err(api_error(
                        "cover_missing",
                        "This book has no cover to build a spine from. Add a cover first.",
                    ))
                }
            }
            Err(error) => {
                spine_assets::log(
                    &self.app_data_dir,
                    &format!(
                        "cover repair: book {book_id} title={:?} code={} message={:?}",
                        book.title, error.code, error.message
                    ),
                );
                Err(api_error(
                    "cover_missing",
                    "This book has no cover to build a spine from. Add a cover first.",
                ))
            }
        }
    }

    fn prepare(&self, book_id: i64, book: &Book) -> Result<Prepared, ApiError> {
        let cover = require_cover(book_id, book.cover_path.as_deref().map(Path::new))?;
        let (pages, pages_approximate) = pages_of(book);
        let cover_bytes = fs::read(&cover).map_err(|error| {
            eprintln!(
                "pocketlibrary spine {book_id}: read cover {}: {error}",
                cover.display()
            );
            api_error(
                "cover_unreadable",
                "This book's cover could not be read, so no spine could be built.",
            )
        })?;
        let cover_hash = sha256_hex(&cover_bytes);
        let key = cache_key(&book.content_hash, &cover_hash, pages, BUNDLE_ID);
        let dir = self.cache.entry_dir(&key);

        Ok(Prepared {
            input: BookInput {
                cover,
                title: book.title.clone(),
                author: author_line(&book.authors),
                pages,
            },
            key,
            dir,
            pages_approximate,
        })
    }

    fn begin(&self, book_id: i64) -> bool {
        match self.in_flight.lock() {
            Ok(mut set) => set.insert(book_id),
            Err(_) => false,
        }
    }

    fn finish(&self, book_id: i64) {
        if let Ok(mut set) = self.in_flight.lock() {
            set.remove(&book_id);
        }
    }

    fn model_paths(&self) -> Result<SpineModelPaths, ApiError> {
        self.model_paths_with(|| {
            // Generation is an explicit user action (the automatic queue is
            // gated by the read-only `models_ready`), so resolving here may
            // fetch the pack; it is never cancelled from this path.
            let cancel = AtomicBool::new(false);
            let progress = AtomicU64::new(0);
            spine_assets::ensure_models(&self.app_data_dir, &cancel, &progress)
        })
    }

    /// The cached-success slot: a successful resolution is reused, a failed
    /// one is forgotten immediately, so the next call re-resolves against
    /// the filesystem instead of replaying a stale missing-model error.
    fn model_paths_with(
        &self,
        ensure: impl FnOnce() -> Result<SpineModelPaths, String>,
    ) -> Result<SpineModelPaths, ApiError> {
        let mut slot = self
            .models
            .lock()
            .map_err(|_| api_error("spine_models", "The spine model state could not be read."))?;
        if let Some(Ok(paths)) = slot.as_ref() {
            return Ok(paths.clone());
        }
        match ensure() {
            Ok(paths) => {
                *slot = Some(Ok(paths.clone()));
                Ok(paths)
            }
            Err(error) => {
                eprintln!("pocketlibrary spine: models unavailable: {error}");
                *slot = None;
                Err(api_error(
                    "spine_models_missing",
                    "The spine engine is not ready yet. Its models are missing.",
                ))
            }
        }
    }

    fn engine(&self) -> Result<Arc<Engine>, ApiError> {
        let mut slot = self
            .engine
            .lock()
            .map_err(|_| api_error("spine_engine", "The spine engine could not be started."))?;
        if let Some(engine) = slot.as_ref() {
            return Ok(Arc::clone(engine));
        }
        let paths = self.model_paths()?;
        let det_log = paths.det.clone();
        let engine = Engine::new(Models {
            det: paths.det,
            rec: paths.rec,
            keys: paths.keys,
            migan: Some(paths.migan),
        })
        .map_err(|error| {
            let detail = format!("{error:#}");
            eprintln!("pocketlibrary spine: engine failed to load: {detail}");
            spine_assets::log(
                &self.app_data_dir,
                &format!("engine load failure: error={detail} models={det_log:?}"),
            );
            let short: String = detail.chars().take(320).collect();
            api_error(
                "spine_engine",
                format!("The on-device spine engine could not start: {short}"),
            )
        })?;
        let engine = Arc::new(engine);
        *slot = Some(Arc::clone(&engine));
        Ok(engine)
    }
}

struct Prepared {
    input: BookInput,
    key: String,
    dir: PathBuf,
    pages_approximate: bool,
}

struct InFlight<'a> {
    service: &'a SpineService,
    book_id: i64,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.service.finish(self.book_id);
    }
}

/// The cache key from the spec: content hash, cover bytes, page count, bundle.
/// The definition lives in `pocketlibrary_core::spine_cache`; this stays for
/// callers and tests that use the shell-side name.
pub fn cache_key(content_hash: &str, cover_hash: &str, pages: u32, bundle_id: &str) -> String {
    spine_cache_key(content_hash, cover_hash, pages, bundle_id)
}

/// A real positive page count, or a clamped estimate with a flag for the
/// artifact. EPUBs are reflowable and commonly have no page count.
fn pages_of(book: &Book) -> (u32, bool) {
    match book.page_count {
        Some(pages) if pages > 0 => (pages.clamp(1, i64::from(u32::MAX)) as u32, false),
        _ => (ESTIMATED_PAGES, true),
    }
}

fn author_line(authors: &[String]) -> String {
    authors.join(", ")
}

fn find_book(api: &Api, book_id: i64) -> Result<Book, ApiError> {
    api.book(book_id)
}

/// A clear, UI-facing error when a book has no cover file to work from.
fn require_cover(book_id: i64, cover_path: Option<&Path>) -> Result<PathBuf, ApiError> {
    let path = cover_path.ok_or_else(|| missing_cover(book_id))?;
    if !path.is_file() {
        return Err(missing_cover(book_id));
    }
    Ok(path.to_path_buf())
}

fn missing_cover(book_id: i64) -> ApiError {
    eprintln!("pocketlibrary spine {book_id}: no cover file");
    api_error(
        "cover_missing",
        "This book has no cover to build a spine from. Add a cover first.",
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Build the wire artifact from the seven engine files in `dir`.
pub fn artifact_from_dir(dir: &Path, book_id: i64) -> Result<SpineArtifact, ApiError> {
    spine_strip::artifact_from_dir(dir, book_id).map_err(cache_error)
}

/// How long a single spine log line may carry QA reasons before trimming.
const MAX_RESULT_REASONS_CHARS: usize = 320;

/// Write the book's route and QA verdict to `spine/spine.log`.
///
/// One line per generation, whether it came from the automatic worker or an
/// explicit Generate. The values come from the artifact built from the staged
/// `run.json` / `qa.json`, so they match what was actually installed. This is
/// the line that answers "what did QA decide for book N?" without a rebuild.
fn log_spine_result(app_data_dir: &Path, book_id: i64, artifact: &SpineArtifact) {
    let reasons = artifact.decision_reasons();
    let mut rendered = format!("{reasons:?}");
    if rendered.chars().count() > MAX_RESULT_REASONS_CHARS {
        let first = reasons.first().cloned().unwrap_or_default();
        let short: String = first
            .chars()
            .take(MAX_RESULT_REASONS_CHARS.saturating_sub(4))
            .collect();
        rendered = format!("{:?}", vec![short]);
    }
    let line = format!(
        "spine result: book {book_id} route={} verdict={} mask={:.1} reasons={rendered}",
        artifact.route, artifact.verdict, artifact.mask_percent
    );
    eprintln!("pocketlibrary spine {line}");
    spine_assets::log(app_data_dir, &line);
}

fn bundle_bytes(paths: &SpineModelPaths) -> u64 {
    [&paths.det, &paths.rec, &paths.keys, &paths.migan]
        .into_iter()
        .filter_map(|path| fs::metadata(path).ok())
        .map(|meta| meta.len())
        .sum()
}

fn models_present(paths: &SpineModelPaths) -> bool {
    [&paths.det, &paths.rec, &paths.keys, &paths.migan]
        .into_iter()
        .all(|path| path.is_file())
}

#[cfg(target_os = "android")]
const READY_STATE: &str = "bundled";
#[cfg(not(target_os = "android"))]
const READY_STATE: &str = "ready";

#[allow(dead_code)]
fn classify_model_error(error: &str) -> &'static str {
    let lower = error.to_ascii_lowercase();
    if lower.contains("missing") || lower.contains("not found") || lower.contains("does not exist")
    {
        "missing"
    } else {
        "error"
    }
}

/// Short, user-safe reason for a model failure.
///
/// The raw detail (filesystem paths, hashes, JNI messages) is written to
/// `spine/spine.log`; it must never reach the WebView.
#[allow(dead_code)]
fn user_safe_model_error(error: &str) -> &'static str {
    let lower = error.to_ascii_lowercase();
    if lower.contains("missing") || lower.contains("not found") || lower.contains("does not exist")
    {
        "models missing"
    } else if lower.contains("size mismatch")
        || lower.contains("sha256 mismatch")
        || lower.contains("incomplete")
        || lower.contains("download")
    {
        "download incomplete"
    } else {
        "models could not be loaded"
    }
}

fn api_error(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError {
        code,
        message: message.into(),
    }
}

fn cache_error(detail: String) -> ApiError {
    eprintln!("pocketlibrary spine cache: {detail}");
    api_error(
        "spine_cache",
        "The spine cache could not be updated. Please try again.",
    )
}

#[cfg(test)]
mod tests;
