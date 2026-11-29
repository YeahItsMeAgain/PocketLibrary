//! Per-chapter alignment: text, audio, model, artifact write.
//!
//! The queue owns order and persistence; this service owns one chapter. It
//! extracts the book's sentences, selects the chapter's proportional slice,
//! decodes only that chapter, runs the CTC aligner and appends the completed
//! chapter to the atomic artifact. A completed chapter is never recomputed.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};

use pocketlibrary_core::align::{
    ALIGN_CONFIDENCE_THRESHOLD, AlignmentChapterSource, AlignmentSource, AlignmentVerdict,
};
use pocketlibrary_core::align_cache::{
    AlignCache, AlignmentArtifact, ChapterAlignment, SentenceAlignment, alignment_key,
};
use pocketlibrary_core::align_text::{BookText, extract_epub};
use pocketlibrary_core::diagnostics::{Diagnostics, Level};
use pocketlibrary_spine::align::{AlignPhase, Aligner, CtcAligner};

use crate::align_assets::{self, BUNDLE_ID};

/// The queue stops retrying a pair that the probe rejected.
pub const MISMATCH_PREFIX: &str = "mismatch:";

/// The managed model + text cache.
pub struct AlignService {
    app_data_dir: std::path::PathBuf,
    aligner: Mutex<Option<CtcAligner>>,
}

impl AlignService {
    pub fn new(app_data_dir: std::path::PathBuf) -> Self {
        Self {
            app_data_dir,
            aligner: Mutex::new(None),
        }
    }

    pub fn ensure_models(
        &self,
        cancel: &AtomicBool,
        progress: &std::sync::atomic::AtomicU64,
    ) -> Result<(), String> {
        align_assets::ensure_bundle(&self.app_data_dir, cancel, progress).map(|_| ())
    }

    fn text(&self, app: &AppHandle, book_id: i64) -> Result<BookText, String> {
        let bytes = read_book_bytes(app, book_id)?;
        extract_epub(&bytes).map_err(|error| error.to_string())
    }

    /// A cached artifact for this book, when one exists.
    pub fn artifact(
        &self,
        app: &AppHandle,
        book_id: i64,
    ) -> Result<Option<AlignmentArtifact>, String> {
        let Some(source) = alignment_source(app, book_id)? else {
            return Ok(None);
        };
        let text = self.text(app, book_id)?;
        let key = alignment_key(&text.hash, &source.identity, BUNDLE_ID);
        Ok(AlignCache::new(&self.app_data_dir).read(&key))
    }

    /// Align one chapter and write it into the artifact. Returns the chapter,
    /// whether it came from the cache or was just produced.
    pub fn align_chapter(
        &self,
        app: &AppHandle,
        book_id: i64,
        chapter_index: usize,
        cancel: &AtomicBool,
        on_phase: &mut dyn FnMut(AlignPhase),
    ) -> Result<ChapterAlignment, String> {
        let source = alignment_source(app, book_id)?
            .ok_or_else(|| "This Book has no narration to align.".to_owned())?;
        let units = source.units();
        let chapter = units
            .iter()
            .find(|chapter| chapter.index == chapter_index)
            .cloned()
            .ok_or_else(|| format!("narration chapter {chapter_index} does not exist"))?;
        let text = self.text(app, book_id)?;
        if text.is_empty() {
            return Err("The book has no readable text to align.".to_owned());
        }
        let key = alignment_key(&text.hash, &source.identity, BUNDLE_ID);
        let cache = AlignCache::new(&self.app_data_dir);
        let existing = cache.read(&key);
        if existing
            .as_ref()
            .is_some_and(|artifact| artifact.pairing == Some(AlignmentVerdict::Mismatch))
        {
            return Err(format!(
                "{MISMATCH_PREFIX} this narration does not match this text"
            ));
        }
        if let Some(artifact) = existing.as_ref()
            && let Some(done) = artifact.chapter(chapter_index)
        {
            return Ok(done.clone());
        }

        let Some(paths) = align_assets::model_paths(&self.app_data_dir) else {
            return Err("The alignment model is not installed yet.".to_owned());
        };
        let mut guard = self
            .aligner
            .lock()
            .map_err(|_| "The aligner lock is poisoned.".to_owned())?;
        if guard.is_none() {
            let aligner = CtcAligner::new(&paths.model, &paths.vocab, 2)
                .map_err(|error| format!("The alignment model could not be loaded: {error}"))?;
            *guard = Some(aligner);
        }
        let aligner = guard.as_mut().expect("aligner");

        on_phase(AlignPhase::Transcribing);
        let (start_ms, duration_ms) = decode_span(&source, &chapter);
        let audio = crate::align_audio::decode_chapter(app, &chapter.path, start_ms, duration_ms)?;
        let text_slice = chapter_text(&text, &source, &units, &chapter);
        if text_slice.is_empty() {
            return Err("No sentences fall inside this chapter.".to_owned());
        }

        let mut artifact = existing.unwrap_or_else(|| {
            AlignmentArtifact::new(book_id, &text.hash, &source.identity, BUNDLE_ID)
        });
        if artifact.pairing.is_none() {
            let probe = aligner
                .probe_pairing(&audio, text_slice, &mut |phase| {
                    on_phase(phase);
                    !cancel.load(Ordering::SeqCst)
                })
                .map_err(|error| {
                    if error
                        .downcast_ref::<pocketlibrary_spine::align::Cancelled>()
                        .is_some()
                    {
                        "cancelled".to_owned()
                    } else {
                        error.to_string()
                    }
                })?;
            artifact.record_pairing(probe.confidence);
            cache
                .write(&key, &artifact)
                .map_err(|error| error.to_string())?;
            log_align(
                app,
                if probe.confidence >= ALIGN_CONFIDENCE_THRESHOLD {
                    Level::Info
                } else {
                    Level::Warn
                },
                if probe.confidence >= ALIGN_CONFIDENCE_THRESHOLD {
                    "align.paired"
                } else {
                    "align.mismatch"
                },
                &format!(
                    "book {book_id} chapter {chapter_index} stage=transcribing bundle={BUNDLE_ID} \
                     confidence={:.3} threshold={ALIGN_CONFIDENCE_THRESHOLD:.3} \
                     matched={}/{} verdict={}",
                    probe.confidence,
                    probe.matched_tokens,
                    probe.book_tokens,
                    if probe.confidence >= ALIGN_CONFIDENCE_THRESHOLD {
                        AlignmentVerdict::Matched.as_str()
                    } else {
                        AlignmentVerdict::Mismatch.as_str()
                    }
                ),
            );
            if probe.confidence < ALIGN_CONFIDENCE_THRESHOLD {
                return Err(format!(
                    "{MISMATCH_PREFIX} this narration does not match this text"
                ));
            }
        }

        let alignment = aligner
            .align_with_progress(&audio, text_slice, &mut |phase| {
                on_phase(phase);
                !cancel.load(Ordering::SeqCst)
            })
            .map_err(|error| {
                if error
                    .downcast_ref::<pocketlibrary_spine::align::Cancelled>()
                    .is_some()
                {
                    "cancelled".to_owned()
                } else {
                    log_align(
                        app,
                        Level::Error,
                        "align.failed",
                        &format!(
                            "book {book_id} chapter {chapter_index} stage=matching \
                             bundle={BUNDLE_ID} error={error}"
                        ),
                    );
                    error.to_string()
                }
            })?;
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_owned());
        }

        let chapter_start = chapter.start_ms;
        let sentences = alignment
            .sentences
            .iter()
            .map(|sentence| SentenceAlignment {
                text: sentence.text.clone(),
                start_ms: chapter_start + (sentence.start_s * 1000.0).round() as i64,
                end_ms: chapter_start + (sentence.end_s * 1000.0).round() as i64,
                confidence: sentence.confidence,
            })
            .collect::<Vec<_>>();
        let completed = ChapterAlignment {
            index: chapter_index,
            title: chapter.title.clone(),
            start_ms: chapter_start,
            duration_ms: chapter.duration_ms,
            confidence: alignment.confidence,
            sentences,
        };

        artifact.upsert_chapter(completed.clone());
        artifact.finish(units.len());
        cache
            .write(&key, &artifact)
            .map_err(|error| error.to_string())?;
        cache.trim(Some(&cache.entry_dir(&key)));
        if artifact.complete {
            let verdict = artifact.verdict();
            log_align(
                app,
                if verdict == AlignmentVerdict::Mismatch {
                    Level::Warn
                } else {
                    Level::Info
                },
                "align.verdict",
                &format!(
                    "book {book_id} stage=matching bundle={BUNDLE_ID} \
                     confidence={:.3} sentences={} verdict={}",
                    artifact.book_confidence,
                    artifact
                        .chapters
                        .iter()
                        .map(|chapter| chapter.sentences.len())
                        .sum::<usize>(),
                    verdict.as_str()
                ),
            );
        }
        Ok(completed)
    }

    pub fn remove_book(&self, book_id: i64) {
        AlignCache::new(&self.app_data_dir).remove_book(book_id);
    }
}

/// Record one alignment fact. Counts, stages and confidences only: never the
/// book text or anything the aligner heard.
fn log_align(app: &AppHandle, level: Level, event: &str, message: &str) {
    if let Some(diagnostics) = app.try_state::<std::sync::Arc<Diagnostics>>() {
        diagnostics.append(level, event, message);
    }
}

fn alignment_source(app: &AppHandle, book_id: i64) -> Result<Option<AlignmentSource>, String> {
    app.state::<pocketlibrary_core::Api>()
        .alignment_source(book_id)
        .map_err(|error| error.message)
}

/// A folder set seeks inside each file; a container seeks to its chapter mark.
fn decode_span(source: &AlignmentSource, chapter: &AlignmentChapterSource) -> (i64, i64) {
    if source.shape == "mp3-set" {
        (0, chapter.duration_ms)
    } else {
        (chapter.start_ms.max(0), chapter.duration_ms)
    }
}

/// The chapter's share of the audio selects the same share of the text.
fn chapter_text<'a>(
    text: &'a BookText,
    source: &AlignmentSource,
    units: &[AlignmentChapterSource],
    chapter: &AlignmentChapterSource,
) -> &'a [String] {
    let total = source
        .duration_ms
        .filter(|duration| *duration > 0)
        .or_else(|| {
            let sum: i64 = units.iter().map(|unit| unit.duration_ms).sum();
            (sum > 0).then_some(sum)
        })
        .unwrap_or(chapter.duration_ms.max(1))
        .max(1);
    let start = (chapter.start_ms as f64 / total as f64).clamp(0.0, 1.0);
    let end = ((chapter.start_ms + chapter.duration_ms) as f64 / total as f64).clamp(0.0, 1.0);
    text.chapter_slice(start, end.max(start))
}

#[cfg(target_os = "android")]
fn read_book_bytes(app: &AppHandle, book_id: i64) -> Result<Vec<u8>, String> {
    use tauri_plugin_android_fs::AndroidFsExt as _;

    let api = app.state::<pocketlibrary_core::Api>();
    let token = api
        .library_folder()
        .map_err(|error| error.message)?
        .ok_or_else(|| "no library folder has been chosen".to_owned())?;
    let root = crate::parse_folder_token(&token);
    if !crate::grant_is_valid(app, &root) {
        return Err("the library folder is no longer accessible".to_owned());
    }
    let path = api.book_path(book_id).map_err(|error| error.message)?;
    let source = crate::SafSource::new(app.android_fs(), root);
    source
        .read_path_limited(&path, crate::MAX_BOOK_BYTES)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "This book is too large to read for alignment.".to_owned())
}

#[cfg(not(target_os = "android"))]
fn read_book_bytes(app: &AppHandle, book_id: i64) -> Result<Vec<u8>, String> {
    let api = app.state::<pocketlibrary_core::Api>();
    let path = api.book_path(book_id).map_err(|error| error.message)?;
    let root = std::env::var_os("ALIGN_LIBRARY_DIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Set ALIGN_LIBRARY_DIR to align books on a host.".to_owned())?;
    std::fs::read(root.join(path)).map_err(|error| format!("read {path}: {error}"))
}
