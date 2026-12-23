//! Per-chapter alignment: text, audio, model, artifact write.
//!
//! The queue owns order and persistence; this service owns one chapter. It
//! extracts the book's sentences, selects the chapter's proportional slice,
//! decodes only that chapter, runs the CTC aligner and appends the completed
//! chapter to the atomic artifact. A completed chapter is never recomputed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager};

use pocketlibrary_core::align::{
    ALIGN_CONFIDENCE_THRESHOLD, ALIGN_PROBE_TEXT_SEARCH, ALIGN_WINDOW_TEXT_MARGIN, AlignAnchor,
    AlignWindow, AlignmentChapterSource, AlignmentSource, AlignmentVerdict, AnchorWindow,
    anchor_residual, probe_text_span, window_text_span,
};
use pocketlibrary_core::align_cache::{
    AlignCache, AlignmentArtifact, ChapterAlignment, SentenceAlignment, alignment_key,
};
use pocketlibrary_core::align_text::{BookText, extract_epub, sentence_fraction};
use pocketlibrary_core::diagnostics::{Diagnostics, Level};
use pocketlibrary_spine::align::{
    AlignPhase, AlignedSentence, Aligner, CtcAligner, kept_window_sentences, window_has_enough_kept,
};

use crate::align_assets::{self, BUNDLE_ID};

/// The queue stops retrying a pair that the probe rejected.
pub const MISMATCH_PREFIX: &str = "mismatch:";

/// How much of a chapter the pairing probe listens to.
///
/// The engine owns the length; the clip decoded here and the audio the probe
/// transcribes must be the same three minutes.
///
/// One minute was too short: a publisher's announcement, a music bed or a
/// narrator's introduction fills it often enough that the probe condemned
/// pairs that were right, and the verdict is terminal until the Book is
/// unpaired. Three minutes is a scene, and it costs seconds on the phone.
pub const PAIRING_PROBE_MS: i64 = pocketlibrary_spine::pairing::PROBE_MS;

/// A queue file from before windowing asked for a whole unmarked book; the
/// worker drops that job and queues the playhead window instead.
pub const WINDOWED_PREFIX: &str = "windowed:";

/// A parsed EPUB, kept until the catalogue says its bytes changed.
struct CachedText {
    /// The catalogue's identity for the file this was parsed from.
    content_hash: String,
    text: Arc<BookText>,
}

/// The artifact read for one Book under one key.
struct CachedArtifact {
    /// The alignment key the answer was read under; a re-pair, a replaced
    /// EPUB or a new model bundle makes the next question miss.
    key: String,
    /// `None` means "read and there is no artifact", which is also worth
    /// remembering: it is the common answer for a Book that just started.
    artifact: Option<Arc<AlignmentArtifact>>,
}

/// Repeated questions about the same Book, answered without the EPUB or SQLite.
///
/// `artifact()` is asked on every playhead decision (once every five seconds
/// while a Book plays), and each answer used to re-read the catalogue row and
/// parse the whole EPUB. The text only changes when the file does, and the
/// catalogue's content hash is how that is noticed, so the parse is kept here
/// and the artifact is kept under the key it was read with.
#[derive(Default)]
struct BookCaches {
    texts: Mutex<HashMap<i64, CachedText>>,
    artifacts: Mutex<HashMap<i64, CachedArtifact>>,
}

/// How many Books keep their parsed text resident.
///
/// Alignment is one Book at a time and the Flip asks about the one being read,
/// so a second entry covers switching between the two. A whole book's
/// sentences are several megabytes, and a phone already holds the aligner, so
/// keeping every Book a long session touched would be the wrong trade.
const BOOK_CACHE_ENTRIES: usize = 2;

/// Keep a bounded number of Books; pick any other entry to make room.
fn make_room<K: std::hash::Hash + Eq + Copy, V>(entries: &mut HashMap<K, V>, keep: K) {
    if entries.len() >= BOOK_CACHE_ENTRIES && !entries.contains_key(&keep) {
        if let Some(oldest) = entries.keys().next().copied() {
            entries.remove(&oldest);
        }
    }
}

impl BookCaches {
    fn text(&self, book_id: i64, content_hash: &str) -> Option<Arc<BookText>> {
        let texts = self
            .texts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        texts
            .get(&book_id)
            .filter(|cached| cached.content_hash == content_hash)
            .map(|cached| Arc::clone(&cached.text))
    }

    fn remember_text(&self, book_id: i64, content_hash: &str, text: &Arc<BookText>) {
        let mut texts = self
            .texts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        make_room(&mut texts, book_id);
        texts.insert(
            book_id,
            CachedText {
                content_hash: content_hash.to_owned(),
                text: Arc::clone(text),
            },
        );
    }

    /// `None` is a miss; `Some(None)` is a remembered "no artifact on disk".
    fn artifact(&self, book_id: i64, key: &str) -> Option<Option<Arc<AlignmentArtifact>>> {
        let artifacts = self
            .artifacts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        artifacts
            .get(&book_id)
            .filter(|cached| cached.key == key)
            .map(|cached| cached.artifact.clone())
    }

    fn remember_artifact(&self, book_id: i64, key: &str, artifact: Option<Arc<AlignmentArtifact>>) {
        let mut artifacts = self
            .artifacts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        make_room(&mut artifacts, book_id);
        artifacts.insert(
            book_id,
            CachedArtifact {
                key: key.to_owned(),
                artifact,
            },
        );
    }

    fn forget(&self, book_id: i64) {
        self.texts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&book_id);
        self.artifacts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&book_id);
    }
}

/// The managed model + text cache.
pub struct AlignService {
    app_data_dir: std::path::PathBuf,
    aligner: Mutex<Option<CtcAligner>>,
    caches: BookCaches,
}

impl AlignService {
    pub fn new(app_data_dir: std::path::PathBuf) -> Self {
        Self {
            app_data_dir,
            aligner: Mutex::new(None),
            caches: BookCaches::default(),
        }
    }

    pub fn ensure_models(
        &self,
        cancel: &AtomicBool,
        progress: &std::sync::atomic::AtomicU64,
    ) -> Result<(), String> {
        align_assets::ensure_bundle(&self.app_data_dir, cancel, progress).map(|_| ())
    }

    /// Drop the loaded model. Called when the queue empties, so a phone is not
    /// holding the ONNX session's memory between listens; the next window loads
    /// it again from the installed file.
    pub fn release_aligner(&self) {
        if let Ok(mut guard) = self.aligner.lock() {
            *guard = None;
        }
    }

    /// The book's sentences, parsed once per content hash.
    ///
    /// The hash comes from the catalogue, so a replaced EPUB (which a rescan
    /// records) invalidates the parse; the bytes and the parse itself are the
    /// expensive part and are not repeated for the same file.
    fn text(&self, app: &AppHandle, book_id: i64) -> Result<Arc<BookText>, String> {
        let Some(api) = app.try_state::<pocketlibrary_core::Api>() else {
            return Err("The library is still opening.".to_owned());
        };
        let content_hash = api
            .book(book_id)
            .map_err(|error| error.message)?
            .content_hash;
        if let Some(text) = self.caches.text(book_id, &content_hash) {
            return Ok(text);
        }
        // The parse is the expensive part, so record what it cost the phone
        // once per Book. Counts and milliseconds, never the words.
        let started = std::time::Instant::now();
        let bytes = read_book_bytes(app, book_id)?;
        let text = Arc::new(extract_epub(&bytes).map_err(|error| error.to_string())?);
        log_align(
            app,
            Level::Info,
            "align.text",
            &format!(
                "book {book_id} bytes={} sentences={} parse_ms={}",
                bytes.len(),
                text.len(),
                started.elapsed().as_millis()
            ),
        );
        self.caches.remember_text(book_id, &content_hash, &text);
        Ok(text)
    }

    /// The artifact for this Book under its current key, from the cache when
    /// the key has not moved.
    fn cached_artifact(
        &self,
        app: &AppHandle,
        book_id: i64,
    ) -> Result<Option<Arc<AlignmentArtifact>>, String> {
        let Some(source) = alignment_source(app, book_id)? else {
            return Ok(None);
        };
        let text = self.text(app, book_id)?;
        let key = alignment_key(&text.hash, &source.identity, BUNDLE_ID);
        if let Some(cached) = self.caches.artifact(book_id, &key) {
            return Ok(cached);
        }
        let artifact = AlignCache::new(&self.app_data_dir).read(&key).map(Arc::new);
        self.caches
            .remember_artifact(book_id, &key, artifact.clone());
        Ok(artifact)
    }

    /// A cached artifact for this book, when one exists.
    pub fn artifact(
        &self,
        app: &AppHandle,
        book_id: i64,
    ) -> Result<Option<AlignmentArtifact>, String> {
        Ok(self
            .cached_artifact(app, book_id)?
            .map(|artifact| (*artifact).clone()))
    }

    /// The completed window around `position`, without cloning the artifact.
    pub fn completed_window(
        &self,
        app: &AppHandle,
        book_id: i64,
        position: i64,
    ) -> Result<Option<AlignWindow>, String> {
        Ok(self
            .cached_artifact(app, book_id)?
            .and_then(|artifact| artifact.completed_window_at(position)))
    }

    /// The completed window that mostly covers `candidate`, if any.
    ///
    /// A playhead window is derived from the position, so the same ten minutes
    /// can be asked for with different bounds. Asking the artifact by position
    /// misses a candidate that starts before the completed window; overlap is
    /// the question that decides whether the audio is already mapped.
    pub fn covering_window(
        &self,
        app: &AppHandle,
        book_id: i64,
        candidate: AlignWindow,
    ) -> Result<Option<AlignWindow>, String> {
        let Some(artifact) = self.cached_artifact(app, book_id)? else {
            return Ok(None);
        };
        let completed: Vec<AlignWindow> = artifact
            .chapters
            .iter()
            .map(|chapter| AlignWindow {
                start_ms: chapter.start_ms,
                duration_ms: chapter.duration_ms,
            })
            .collect();
        Ok(pocketlibrary_core::align_queue::covered_window(
            candidate, &completed,
        ))
    }

    /// Align one chapter, or one bounded window of an unmarked narration, and
    /// write it into the artifact. Returns the completed entry, whether it came
    /// from the cache or was just produced.
    pub fn align_chapter(
        &self,
        app: &AppHandle,
        book_id: i64,
        chapter_index: usize,
        window: Option<AlignWindow>,
        cancel: &AtomicBool,
        on_phase: &mut dyn FnMut(AlignPhase),
    ) -> Result<ChapterAlignment, String> {
        let source = alignment_source(app, book_id)?
            .ok_or_else(|| "This Book has no narration to align.".to_owned())?;
        if window.is_none() && source.needs_windows() {
            return Err(format!(
                "{WINDOWED_PREFIX} this narration is aligned in bounded windows"
            ));
        }
        let units = source.units();
        let chapter = units
            .iter()
            .find(|chapter| chapter.index == chapter_index)
            .cloned()
            .ok_or_else(|| format!("narration chapter {chapter_index} does not exist"))?;
        let window = window
            .map(|window| clamp_window(window, &chapter))
            .transpose()?;
        // The queue asks for this Book every few seconds, so the parse is the
        // same one `artifact()` already made; `text` is an `Arc` for that.
        let text = self.text(app, book_id)?;
        if text.is_empty() {
            return Err("The book has no readable text to align.".to_owned());
        }
        let key = alignment_key(&text.hash, &source.identity, BUNDLE_ID);
        let cache = AlignCache::new(&self.app_data_dir);
        let mut existing = cache.read(&key);
        if let Some(artifact) = existing.as_mut() {
            // A mismatch is terminal, but only the probe that produced it can
            // justify that. An upgrade may have fixed the question, so ask it
            // again instead of leaving the Book condemned.
            artifact.forget_stale_mismatch();
        }
        if existing
            .as_ref()
            .is_some_and(|artifact| artifact.pairing == Some(AlignmentVerdict::Mismatch))
        {
            return Err(format!(
                "{MISMATCH_PREFIX} this narration does not match this text"
            ));
        }
        if let Some(artifact) = existing.as_ref() {
            let done = match window {
                Some(window) => artifact.window(window),
                None => artifact.chapter(chapter_index),
            };
            if let Some(done) = done {
                return Ok(done.clone());
            }
        }

        let Some(paths) = align_assets::model_paths(&self.app_data_dir) else {
            return Err("The alignment model is not installed yet.".to_owned());
        };
        if let Some(free) = crate::priority::available_memory_bytes() {
            // The model plus a ten-minute window's samples needs a few hundred
            // megabytes. Refusing with a sentence is better than being killed
            // by the system mid-window, which looks like a crash.
            if free < 400 * 1024 * 1024 {
                return Err(format!(
                    "not enough free memory to align right now ({} MB free)",
                    free / (1024 * 1024)
                ));
            }
        }
        let mut guard = self
            .aligner
            .lock()
            .map_err(|_| "The aligner lock is poisoned.".to_owned())?;
        if guard.is_none() {
            // The worker thread is in the kernel's idle class and the encoder's
            // threads inherit it, so more of them only costs the phone its spare
            // big cores while the interface is busy; `encoder_threads` is where
            // the threads stop paying and how many cores it leaves alone.
            let threads = pocketlibrary_spine::ort_env::encoder_threads();
            let aligner = CtcAligner::new(&paths.model, &paths.vocab, threads)
                .map_err(|error| format!("The alignment model could not be loaded: {error}"))?;
            *guard = Some(aligner);
        }
        let aligner = guard.as_mut().expect("aligner");

        on_phase(AlignPhase::Transcribing);
        let (start_ms, duration_ms) = source.decode_span(&chapter, window);
        let audio = crate::align_audio::decode_chapter(app, &chapter.path, start_ms, duration_ms)?;
        let window_seconds = audio.duration_s();
        let mut artifact = existing.unwrap_or_else(|| {
            AlignmentArtifact::new(book_id, &text.hash, &source.identity, BUNDLE_ID)
        });
        if artifact.needs_probe() {
            // The probe listens to the narration's opening, not the window's.
            // A first window deep in a 21-hour file must still compare the pair
            // against the words the book itself starts with; the text margin is
            // there for alignment, not for the probe. It is three minutes of
            // audio, not one: a publisher's announcement or a music bed fills
            // the first minute often enough that a minute was condemning good
            // pairs, and the verdict is terminal until the Book is unpaired.
            let opening_audio = match window {
                Some(_) => {
                    let (opening_start, opening_ms) =
                        source.unit_opening(&chapter, PAIRING_PROBE_MS);
                    Some(crate::align_audio::decode_chapter(
                        app,
                        &chapter.path,
                        opening_start,
                        opening_ms,
                    )?)
                }
                None => None,
            };
            let probe_audio = opening_audio.as_ref().unwrap_or(&audio);
            // The estimate is proportional, so front matter the narrator skips
            // makes it early. Search a wider span either side of it and let the
            // probe find the window these words are actually in; a wrong pair
            // still has to match them in order.
            let (probe_start, probe_end) = probe_text_span(
                chapter.start_ms,
                book_total_ms(&source, &units, &chapter),
                PAIRING_PROBE_MS.min(chapter.duration_ms.max(1)),
                ALIGN_PROBE_TEXT_SEARCH,
            );
            let probe_text = text.chapter_slice(probe_start, probe_end);
            let probe = aligner
                .probe_pairing(probe_audio, probe_text, &mut |phase| {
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
            // Where the probe found these words is the one measured fact about
            // how the narration lines up with the text. Keep it with the
            // verdict: it is a property of the pair, not of this window, and a
            // window that starts in the praise pages is a window that spends
            // its audio on words nobody reads.
            let anchor = probe.text_offset.map(|offset| AlignAnchor {
                unit_index: chapter.index,
                unit_start_ms: chapter.start_ms,
                text_fraction: sentence_fraction(&probe_text, offset, probe_start, probe_end),
                support: probe.matched_tokens,
                confirmed: false,
            });
            artifact.record_pairing(probe.confidence, anchor);
            cache
                .write(&key, &artifact)
                .map_err(|error| error.to_string())?;
            // The verdict is already durable, including a mismatch that is
            // about to end this call; the Flip must see it without another
            // EPUB parse.
            self.caches
                .remember_artifact(book_id, &key, Some(Arc::new(artifact.clone())));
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
                    probe.heard_tokens,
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

        let mut window_span: Option<(f64, f64)> = None;
        let total_ms = book_total_ms(&source, &units, &chapter);
        let (text_slice, slice_range): (&[String], std::ops::Range<usize>) = match window {
            Some(window) => {
                let (start, end) = window_text_span(
                    chapter.index,
                    chapter.start_ms,
                    chapter.duration_ms,
                    total_ms,
                    window,
                    ALIGN_WINDOW_TEXT_MARGIN,
                    artifact.anchor.as_ref(),
                );
                let range = text.sentence_range(start, end);
                log_align(
                    app,
                    Level::Info,
                    "align.window",
                    &format!(
                        "book {book_id} window {}..{} text {start:.5}..{end:.5} \
                         anchor={} sentences={}",
                        window.start_ms,
                        window.end_ms(),
                        artifact.anchor.map_or_else(
                            || "none".to_owned(),
                            |anchor| format!("{:.5}", anchor.text_fraction)
                        ),
                        range.len()
                    ),
                );
                window_span = Some((start, end));
                (&text.sentences[range.clone()], range)
            }
            None => {
                let range = chapter_text_range(&text, &source, &units, &chapter);
                (&text.sentences[range.clone()], range)
            }
        };
        if text_slice.is_empty() {
            return Err("No sentences fall inside this chapter window.".to_owned());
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

        // A window's text slice is deliberately wider than its audio. Keep
        // every sentence the aligner placed confidently inside the window, in
        // the aligner's order, rather than only the longest contiguous run: a
        // single low-confidence sentence is a break in the map, not the end of
        // the window, and discarding everything after it left minutes of audio
        // with no Follow entry. The margin still costs time but cannot invent
        // text: only sentences above the floor are kept.
        let kept: Vec<(usize, &AlignedSentence)> = match window {
            Some(_) => {
                let kept = kept_window_sentences(
                    &alignment.sentences,
                    window_seconds,
                    ALIGN_CONFIDENCE_THRESHOLD,
                );
                if !window_has_enough_kept(kept.len(), text_slice.len()) {
                    return Err(
                        "The text estimate for this alignment window did not match the audio."
                            .to_owned(),
                    );
                }
                kept.into_iter()
                    .map(|index| (index, &alignment.sentences[index]))
                    .collect()
            }
            None => alignment.sentences.iter().enumerate().collect(),
        };

        let chapter_start = window.map_or(chapter.start_ms, |window| window.start_ms);
        let sentences = kept
            .iter()
            .map(|(index, sentence)| {
                let text_index = slice_range.start + index;
                SentenceAlignment {
                    text: sentence.text.clone(),
                    start_ms: chapter_start + (sentence.start_s * 1000.0).round() as i64,
                    end_ms: chapter_start + (sentence.end_s * 1000.0).round() as i64,
                    confidence: sentence.confidence,
                    section: text.section_of(text_index),
                    text_index: Some(text_index),
                }
            })
            .collect::<Vec<_>>();
        let confidence = if sentences.is_empty() {
            0.0
        } else {
            sentences
                .iter()
                .map(|sentence| sentence.confidence)
                .sum::<f32>()
                / sentences.len() as f32
        };
        let completed = ChapterAlignment {
            // A window is identified by its start time; a chapter keeps its
            // unit index, as it always did.
            index: window.map_or(chapter_index, |window| window.start_ms as usize),
            title: chapter.title.clone(),
            start_ms: chapter_start,
            duration_ms: window.map_or(chapter.duration_ms, |window| window.duration_ms),
            confidence,
            sentences,
        };

        // A constant anchor describes the narration's opening. Fifteen hours
        // later the book may have an index, a note or an abridged passage the
        // text does not, and the offset moves. A completed window is a fresh
        // measurement of the same correspondence: take the median residual over
        // its confident sentences, damped and capped, so one stray match or one
        // announcement cannot throw the next window.
        if let (Some(window), Some((slice_from, slice_to))) = (window, window_span) {
            if let Some(refined) = refine_anchor(
                &artifact,
                &chapter,
                total_ms,
                window,
                (slice_from, slice_to),
                text_slice,
                &kept,
            ) {
                log_align(
                    app,
                    Level::Info,
                    "align.anchor",
                    &format!(
                        "book {book_id} window {} anchor {:.5} -> {:.5}                          matched={} kept={}",
                        window.start_ms,
                        artifact.anchor.map_or(0.0, |anchor| anchor.text_fraction),
                        refined.text_fraction,
                        refined.support,
                        kept.len()
                    ),
                );
                artifact.anchor = Some(refined);
            }
        }
        artifact.upsert_chapter(completed.clone());
        if window.is_none() {
            artifact.finish(units.len());
        }
        cache
            .write(&key, &artifact)
            .map_err(|error| error.to_string())?;
        // The completed window is what the next playhead decision asks about,
        // so the answer replaces the cached one rather than being re-read.
        self.caches
            .remember_artifact(book_id, &key, Some(Arc::new(artifact.clone())));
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
        self.caches.forget(book_id);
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
    let Some(api) = app.try_state::<pocketlibrary_core::Api>() else {
        return Err("The library is still opening.".to_owned());
    };
    api.alignment_source(book_id).map_err(|error| error.message)
}

/// What a completed window says about where the narration is in the text.
///
/// Each sentence it placed confidently pairs a text fraction with the audio
/// time the aligner gave it. The residual is that pairing against the mapping
/// the window was actually given — proportional estimate plus the anchor's
/// shift — not against the estimate alone. `AlignAnchor::refined` takes the
/// median, damps the step and caps it; a confirmed window whose support does
/// not account for a quarter of its slice moves nothing, while the first
/// window that sets the anchor needs a tenth.
fn refine_anchor(
    artifact: &AlignmentArtifact,
    unit: &AlignmentChapterSource,
    total_ms: i64,
    window: AlignWindow,
    span: (f64, f64),
    slice: &[String],
    kept: &[(usize, &AlignedSentence)],
) -> Option<AlignAnchor> {
    let current = artifact.anchor?;
    let identity = AnchorWindow {
        unit_index: unit.index,
        unit_start_ms: unit.start_ms,
        unit_duration_ms: unit.duration_ms,
        total_ms,
    };
    let applied = current.shift(identity);
    let (from, to) = span;
    let residuals: Vec<f64> = kept
        .iter()
        .map(|(position, sentence)| {
            let text = sentence_fraction(slice, *position, from, to);
            let heard_ms = window.start_ms + (sentence.start_s * 1000.0).round() as i64;
            anchor_residual(text, heard_ms, unit.start_ms, unit.duration_ms, applied)
        })
        .collect();
    current.refined(identity, &residuals, slice.len(), to - from)
}

/// Keep a queued window inside its unit; a stale queue must not seek past it.
fn clamp_window(window: AlignWindow, unit: &AlignmentChapterSource) -> Result<AlignWindow, String> {
    let unit_end = unit.start_ms.saturating_add(unit.duration_ms.max(0));
    let start = window.start_ms.max(unit.start_ms).min(unit_end);
    let end = window.end_ms().max(start).min(unit_end);
    let duration = end - start;
    if duration <= 0 {
        return Err("The alignment window is empty.".to_owned());
    }
    Ok(AlignWindow {
        start_ms: start,
        duration_ms: duration,
    })
}

/// The chapter's share of the audio selects the same share of the text.
fn chapter_text_range(
    text: &BookText,
    source: &AlignmentSource,
    units: &[AlignmentChapterSource],
    chapter: &AlignmentChapterSource,
) -> std::ops::Range<usize> {
    let total = book_total_ms(source, units, chapter);
    let start = (chapter.start_ms as f64 / total as f64).clamp(0.0, 1.0);
    let end = ((chapter.start_ms + chapter.duration_ms) as f64 / total as f64).clamp(0.0, 1.0);
    text.sentence_range(start, end.max(start))
}

/// The book's duration on the timeline the text fractions are measured in.
fn book_total_ms(
    source: &AlignmentSource,
    units: &[AlignmentChapterSource],
    chapter: &AlignmentChapterSource,
) -> i64 {
    source
        .duration_ms
        .filter(|duration| *duration > 0)
        .or_else(|| {
            let sum: i64 = units.iter().map(|unit| unit.duration_ms).sum();
            (sum > 0).then_some(sum)
        })
        .unwrap_or(chapter.duration_ms.max(1))
        .max(1)
}

#[cfg(target_os = "android")]
fn read_book_bytes(app: &AppHandle, book_id: i64) -> Result<Vec<u8>, String> {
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
    let path = api.book_path(book_id).map_err(|error| error.message)?;
    let source = crate::SafSource::new(app.android_fs(), root);
    source
        .read_path_limited(&path, crate::MAX_BOOK_BYTES)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "This book is too large to read for alignment.".to_owned())
}

#[cfg(not(target_os = "android"))]
fn read_book_bytes(app: &AppHandle, book_id: i64) -> Result<Vec<u8>, String> {
    let Some(api) = app.try_state::<pocketlibrary_core::Api>() else {
        return Err("The library is still opening.".to_owned());
    };
    let path = api.book_path(book_id).map_err(|error| error.message)?;
    let root = std::env::var_os("ALIGN_LIBRARY_DIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Set ALIGN_LIBRARY_DIR to align books on a host.".to_owned())?;
    std::fs::read(root.join(path)).map_err(|error| format!("read {path}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parsed_book_is_reused_until_its_bytes_change() {
        let caches = BookCaches::default();
        let text = Arc::new(BookText::from_sentences(vec!["First.".to_owned()]));
        caches.remember_text(7, "hash-a", &text);

        let hit = caches.text(7, "hash-a").expect("same bytes are a hit");
        assert!(Arc::ptr_eq(&hit, &text), "the parse itself was kept");
        assert!(
            caches.text(7, "hash-b").is_none(),
            "a replaced EPUB must be parsed again"
        );
        assert!(
            caches.text(8, "hash-a").is_none(),
            "a Book's text belongs to that Book"
        );
    }

    #[test]
    fn an_artifact_answer_is_reused_only_under_its_own_key() {
        let caches = BookCaches::default();
        // "Read it and there is none" is a real answer for a fresh Book.
        caches.remember_artifact(7, "key-a", None);
        assert_eq!(
            caches.artifact(7, "key-a").map(|cached| cached.is_none()),
            Some(true)
        );
        assert!(
            caches.artifact(7, "key-b").is_none(),
            "a re-pair, a new bundle or a replaced EPUB must ask again"
        );

        caches.forget(7);
        assert!(
            caches.artifact(7, "key-a").is_none(),
            "removing the Book clears its answer"
        );
        assert!(caches.text(7, "hash-a").is_none());
    }
}
