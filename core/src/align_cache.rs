//! On-disk alignment artifact cache: keys, atomic writes and the LRU budget.
//!
//! An artifact is one JSON document under `<app data>/align/books/<key>/`.
//! The key is a SHA-256 of the text's content hash, the narration's identity
//! and the aligner bundle id, exactly like the spine cache, so a new edition, a
//! replaced recording or a new model cannot reuse an old map.
//!
//! Chapters are written back one at a time. The write is a temp file plus a
//! rename, so a kill mid-chapter leaves the previously completed chapters
//! intact and never exposes half a document. A missing or corrupt document is
//! no entry; the queue simply starts that chapter again.

use std::fmt;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::align::{
    ALIGN_CONFIDENCE_THRESHOLD, ALIGN_PROBE_VERSION, AlignAnchor, AlignWindow, AlignmentVerdict,
};

/// Total bytes allowed across all cached alignment artifacts.
pub const ALIGN_CACHE_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

/// The document written last; its presence means a readable entry.
pub const ALIGN_ARTIFACT_FILE: &str = "alignment.json";

/// Bump when the artifact shape or its meaning changes for old readers.
///
/// Schema 2: a window entry keeps every confident sentence instead of only the
/// longest contiguous run.
///
/// A schema-2 sentence may also carry the EPUB spine section it came from and
/// its index in the book's flat sentence list. Those fields are additive and
/// optional, so a map written before them still loads: Follow searches the
/// whole book for that sentence instead of one section and otherwise behaves
/// the same. There is no reason to throw away otherwise valid timings — and a
/// re-alignment costs the listener minutes on the phone — so the schema stays
/// 2 and new entries gain the location.
pub const ALIGN_SCHEMA: u32 = 2;

/// The artifact key: content hash, narration identity, model bundle.
pub fn alignment_key(text_hash: &str, narration_id: &str, bundle_id: &str) -> String {
    sha256_hex(format!("{text_hash}\n{narration_id}\n{bundle_id}").as_bytes())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// One sentence inside a chapter, in milliseconds from the narration's start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentenceAlignment {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub confidence: f32,
    /// The EPUB spine section the sentence came from, when the map knows it.
    /// Older entries (and maps written before the field) leave it absent and
    /// Follow falls back to a whole-book search.
    #[serde(default)]
    pub section: Option<usize>,
    /// The sentence's index in the book's flat sentence list, for diagnostics
    /// and for ordering two matches in the same section.
    #[serde(default)]
    pub text_index: Option<usize>,
}

/// One completed chapter. A chapter that has no entry is still to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterAlignment {
    pub index: usize,
    pub title: String,
    /// The chapter's own offset in the narration.
    pub start_ms: i64,
    pub duration_ms: i64,
    pub confidence: f32,
    pub sentences: Vec<SentenceAlignment>,
}

/// The whole per-narration map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignmentArtifact {
    pub schema: u32,
    pub book_id: i64,
    pub text_hash: String,
    pub narration_id: String,
    pub bundle_id: String,
    /// Every chapter has an entry.
    pub complete: bool,
    /// Sentence-weighted mean of the chapters' confidences.
    pub book_confidence: f32,
    /// The pairing probe's token match against the narration's opening.
    #[serde(default)]
    pub pairing_confidence: Option<f32>,
    /// The probe's verdict. `None` is an artifact written before the probe.
    #[serde(default)]
    pub pairing: Option<AlignmentVerdict>,
    /// Which probe logic produced [`pairing`](Self::pairing). Missing on
    /// artifacts from before the field, which are version 1.
    #[serde(default)]
    pub pairing_probe: Option<u32>,
    /// Where the probed opening's words sit in the text, when the probe found
    /// them. Missing on an artifact from probe logic 1 or 2, which is why
    /// [`Self::needs_probe`] asks again rather than trusting a verdict with no
    /// anchor. An anchor from logic 3 may already have crept under the old
    /// refinement, so [`Self::needs_probe`] asks again to reset it.
    #[serde(default)]
    pub anchor: Option<AlignAnchor>,
    /// Completed chapters only, in listening order. Partial is the point.
    pub chapters: Vec<ChapterAlignment>,
    pub updated_at: i64,
}

impl AlignmentArtifact {
    pub fn new(book_id: i64, text_hash: &str, narration_id: &str, bundle_id: &str) -> Self {
        Self {
            schema: ALIGN_SCHEMA,
            book_id,
            text_hash: text_hash.to_owned(),
            narration_id: narration_id.to_owned(),
            bundle_id: bundle_id.to_owned(),
            complete: false,
            book_confidence: 0.0,
            pairing_confidence: None,
            pairing: None,
            pairing_probe: None,
            anchor: None,
            chapters: Vec::new(),
            updated_at: unix_millis(),
        }
    }

    /// The cache key this artifact belongs to.
    pub fn cache_key(&self) -> String {
        alignment_key(&self.text_hash, &self.narration_id, &self.bundle_id)
    }

    pub fn chapter(&self, index: usize) -> Option<&ChapterAlignment> {
        self.chapters.iter().find(|chapter| chapter.index == index)
    }

    pub fn has_chapter(&self, index: usize) -> bool {
        self.chapter(index).is_some()
    }

    /// The completed entry for this exact audio window, when there is one.
    ///
    /// Windows are identified by their range, not by the unit's chapter index,
    /// because one unmarked file can produce many of them.
    pub fn window(&self, window: AlignWindow) -> Option<&ChapterAlignment> {
        self.chapters.iter().find(|chapter| {
            chapter.start_ms == window.start_ms && chapter.duration_ms == window.duration_ms
        })
    }

    /// The completed entry that covers a position, whatever its index is.
    ///
    /// Windows normally partition the audio, but a re-covered tail or a
    /// relaunch can leave two entries whose `[start, start + duration)` both
    /// contain a position. The first entry in order is then not necessarily
    /// the one with a sentence there: a finished window's dead tail would
    /// shadow the next window's map. When more than one entry covers the
    /// position, prefer the first whose own sentence span
    /// `[first.start_ms - 1 s, last.end_ms)` contains it; otherwise keep the
    /// existing first-match rule, which is what a gap between sentences needs.
    pub fn chapter_at(&self, position_ms: i64) -> Option<&ChapterAlignment> {
        let covers = |chapter: &ChapterAlignment| {
            position_ms >= chapter.start_ms
                && position_ms < chapter.start_ms.saturating_add(chapter.duration_ms.max(1))
        };
        let first = self.chapters.iter().find(|chapter| covers(chapter))?;
        let multiple = self
            .chapters
            .iter()
            .filter(|chapter| covers(chapter))
            .count()
            > 1;
        if !multiple {
            return Some(first);
        }
        self.chapters
            .iter()
            .filter(|chapter| covers(chapter))
            .find(|chapter| {
                let (Some(first_sentence), Some(last_sentence)) =
                    (chapter.sentences.first(), chapter.sentences.last())
                else {
                    return false;
                };
                position_ms >= first_sentence.start_ms.saturating_sub(1_000)
                    && position_ms < last_sentence.end_ms
            })
            .or(Some(first))
    }

    /// The window the completed entry at this position was aligned as.
    ///
    /// The queue's "what is already queued" cursor is process memory, so a
    /// relaunch forgets it; this is the durable answer to "is this audio
    /// already in the map", which is what stops a playhead from paying for a
    /// window twice.
    pub fn completed_window_at(&self, position_ms: i64) -> Option<AlignWindow> {
        self.chapter_at(position_ms).map(|chapter| AlignWindow {
            start_ms: chapter.start_ms,
            duration_ms: chapter.duration_ms,
        })
    }

    /// True when the map has a confident entry at this position.
    ///
    /// A partial artifact is usable where it covers; elsewhere Follow waits at
    /// the edge rather than guessing. A complete artifact keeps the old
    /// whole-book confidence rule so fully aligned books report as before.
    pub fn aligned_at(&self, position_ms: i64) -> bool {
        if self.pairing == Some(AlignmentVerdict::Mismatch) {
            return false;
        }
        if self.complete {
            return self.book_confidence >= ALIGN_CONFIDENCE_THRESHOLD;
        }
        self.chapter_at(position_ms).is_some_and(|chapter| {
            if chapter.confidence < ALIGN_CONFIDENCE_THRESHOLD {
                return false;
            }
            let (Some(first), Some(last)) = (chapter.sentences.first(), chapter.sentences.last())
            else {
                return false;
            };
            position_ms >= first.start_ms.saturating_sub(1_000) && position_ms < last.end_ms
        })
    }

    /// Replace or append one completed chapter, then recompute the confidence.
    pub fn upsert_chapter(&mut self, chapter: ChapterAlignment) {
        match self
            .chapters
            .iter_mut()
            .find(|existing| existing.index == chapter.index)
        {
            Some(existing) => *existing = chapter,
            None => self.chapters.push(chapter),
        }
        self.chapters.sort_by_key(|chapter| chapter.index);
        self.updated_at = unix_millis();
        self.recompute_confidence();
    }

    /// Sentence-weighted mean, so a long chapter is not outvoted by a short one.
    pub fn recompute_confidence(&mut self) {
        let mut weighted = 0.0f64;
        let mut sentences = 0usize;
        for chapter in &self.chapters {
            for sentence in &chapter.sentences {
                weighted += f64::from(sentence.confidence.clamp(0.0, 1.0));
                sentences += 1;
            }
        }
        self.book_confidence = if sentences == 0 {
            0.0
        } else {
            (weighted / sentences as f64) as f32
        };
    }

    /// Mark the book complete when every expected chapter is present.
    pub fn finish(&mut self, expected_chapters: usize) {
        self.complete = expected_chapters > 0 && self.chapters.len() >= expected_chapters;
        self.recompute_confidence();
        self.updated_at = unix_millis();
    }

    /// Record the pairing probe's token match and where it found the words.
    ///
    /// The anchor is only stored for a matched pair: a verdict that the words
    /// came from somewhere else says nothing about where this narration starts,
    /// and a mismatch is terminal anyway.
    pub fn record_pairing(&mut self, confidence: f32, anchor: Option<AlignAnchor>) {
        let confidence = confidence.clamp(0.0, 1.0);
        self.pairing_confidence = Some(confidence);
        let matched = confidence >= ALIGN_CONFIDENCE_THRESHOLD;
        self.pairing = Some(if matched {
            AlignmentVerdict::Matched
        } else {
            AlignmentVerdict::Mismatch
        });
        self.anchor = anchor.filter(|_| matched);
        self.pairing_probe = Some(ALIGN_PROBE_VERSION);
        self.updated_at = unix_millis();
    }

    /// Whether the probe must run before this Book can be aligned.
    ///
    /// No verdict yet, or a verdict from logic that could not record an anchor
    /// or left one the old refinement had already moved. Either way the
    /// completed chapters stay; re-probing gives the remaining windows a
    /// measured start instead of a proportional or crept one.
    pub fn needs_probe(&self) -> bool {
        self.pairing.is_none() || self.pairing_probe != Some(ALIGN_PROBE_VERSION)
    }

    /// Drop a terminal mismatch that a different probe logic produced.
    ///
    /// The verdict is only as good as the question that produced it. After a
    /// probe change that could flip a verdict, an old mismatch must be asked
    /// again rather than blocking the Book forever; the chapters already
    /// aligned stay. Returns whether the verdict was cleared.
    pub fn forget_stale_mismatch(&mut self) -> bool {
        if self.pairing == Some(AlignmentVerdict::Mismatch)
            && self.pairing_probe != Some(ALIGN_PROBE_VERSION)
        {
            self.pairing = None;
            self.pairing_confidence = None;
            self.updated_at = unix_millis();
            return true;
        }
        false
    }

    /// The pair's verdict. A failed probe wins even before every chapter is in;
    /// a complete artifact needs both the probe (when present) and its own
    /// confidence above the threshold.
    pub fn verdict(&self) -> AlignmentVerdict {
        if self.pairing == Some(AlignmentVerdict::Mismatch) {
            return AlignmentVerdict::Mismatch;
        }
        if !self.complete {
            return AlignmentVerdict::Pending;
        }
        if self.book_confidence < ALIGN_CONFIDENCE_THRESHOLD {
            return AlignmentVerdict::Mismatch;
        }
        AlignmentVerdict::Matched
    }
}

/// A cache operation failed in a way the caller should surface.
#[derive(Debug)]
pub enum AlignCacheError {
    Io {
        context: String,
        source: std::io::Error,
    },
    Json {
        context: String,
        source: serde_json::Error,
    },
}

impl fmt::Display for AlignCacheError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::Json { context, source } => write!(formatter, "{context}: {source}"),
        }
    }
}

impl std::error::Error for AlignCacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
        }
    }
}

fn io_error(context: impl Into<String>, source: std::io::Error) -> AlignCacheError {
    AlignCacheError::Io {
        context: context.into(),
        source,
    }
}

/// Handle to `<app data>/align/books`.
#[derive(Clone, Debug)]
pub struct AlignCache {
    books_dir: PathBuf,
    limit: u64,
}

impl AlignCache {
    /// The production layout and budget.
    pub fn new(app_data_dir: &Path) -> Self {
        Self::with_limit(
            app_data_dir.join("align").join("books"),
            ALIGN_CACHE_LIMIT_BYTES,
        )
    }

    /// A cache rooted anywhere, with an explicit budget. Host tests use this.
    pub fn with_limit(books_dir: impl Into<PathBuf>, limit: u64) -> Self {
        Self {
            books_dir: books_dir.into(),
            limit,
        }
    }

    pub fn books_dir(&self) -> &Path {
        &self.books_dir
    }

    pub fn limit(&self) -> u64 {
        self.limit
    }

    pub fn entry_dir(&self, key: &str) -> PathBuf {
        self.books_dir.join(key)
    }

    /// Read a usable artifact. The stored key must still match the directory,
    /// so a copied or renamed entry is rejected rather than trusted.
    pub fn read(&self, key: &str) -> Option<AlignmentArtifact> {
        let text = fs::read_to_string(self.entry_dir(key).join(ALIGN_ARTIFACT_FILE)).ok()?;
        let artifact: AlignmentArtifact = serde_json::from_str(&text).ok()?;
        (artifact.schema == ALIGN_SCHEMA && artifact.cache_key() == key).then_some(artifact)
    }

    /// Write the artifact atomically: temp file, fsync, rename.
    ///
    /// A reader either sees the previous document or the new one; a crash
    /// leaves at worst a stray hidden temp file that the next write replaces.
    pub fn write(&self, key: &str, artifact: &AlignmentArtifact) -> Result<(), AlignCacheError> {
        let dir = self.entry_dir(key);
        fs::create_dir_all(&dir)
            .map_err(|error| io_error(format!("create {}", dir.display()), error))?;
        let text =
            serde_json::to_string_pretty(artifact).map_err(|error| AlignCacheError::Json {
                context: "serialise alignment artifact".to_owned(),
                source: error,
            })?;
        let target = dir.join(ALIGN_ARTIFACT_FILE);
        let staged = dir.join(format!(".{ALIGN_ARTIFACT_FILE}.tmp-{}", std::process::id()));
        {
            let mut file = File::create(&staged)
                .map_err(|error| io_error(format!("create {}", staged.display()), error))?;
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|error| io_error(format!("write {}", staged.display()), error))?;
        }
        if let Err(error) = fs::rename(&staged, &target) {
            let _ = fs::remove_file(&staged);
            return Err(io_error(format!("install {}", target.display()), error));
        }
        Ok(())
    }

    /// Add one chapter to the artifact and write it back atomically.
    ///
    /// The caller owns the read-modify-write because it already holds the
    /// artifact from the resume check. Completed chapters are on disk before
    /// the next chapter starts, which is the crash-safe resume point.
    pub fn write_chapter(
        &self,
        mut artifact: AlignmentArtifact,
        chapter: ChapterAlignment,
    ) -> Result<AlignmentArtifact, AlignCacheError> {
        let key = artifact.cache_key();
        artifact.upsert_chapter(chapter);
        self.write(&key, &artifact)?;
        Ok(artifact)
    }

    /// Drop every entry whose artifact records `book_id`.
    pub fn remove_book(&self, book_id: i64) {
        let Ok(entries) = fs::read_dir(&self.books_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let belongs = fs::read_to_string(path.join(ALIGN_ARTIFACT_FILE))
                .ok()
                .and_then(|text| serde_json::from_str::<AlignmentArtifact>(&text).ok())
                .is_some_and(|artifact| artifact.book_id == book_id);
            if belongs {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }

    /// Keep the cache under its budget, evicting the oldest entries first.
    pub fn trim(&self, keep: Option<&Path>) {
        crate::spine_cache::trim_cache(&self.books_dir, self.limit, keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(index: usize, confidence: f32) -> ChapterAlignment {
        ChapterAlignment {
            index,
            title: format!("Chapter {}", index + 1),
            start_ms: index as i64 * 60_000,
            duration_ms: 60_000,
            confidence,
            sentences: vec![
                SentenceAlignment {
                    text: format!("First sentence of {index}."),
                    start_ms: index as i64 * 60_000,
                    end_ms: index as i64 * 60_000 + 2_000,
                    confidence,
                    section: None,
                    text_index: None,
                },
                SentenceAlignment {
                    text: format!("Second sentence of {index}."),
                    start_ms: index as i64 * 60_000 + 2_000,
                    end_ms: index as i64 * 60_000 + 4_000,
                    confidence,
                    section: None,
                    text_index: None,
                },
            ],
        }
    }

    #[test]
    fn key_is_stable_and_sensitive_to_each_part() {
        let base = alignment_key("text", "narration", "align-v1");
        assert_eq!(base, alignment_key("text", "narration", "align-v1"));
        assert_eq!(base.len(), 64);
        assert_ne!(base, alignment_key("other", "narration", "align-v1"));
        assert_ne!(base, alignment_key("text", "other", "align-v1"));
        assert_ne!(base, alignment_key("text", "narration", "align-v2"));
    }

    #[test]
    fn a_changed_key_does_not_reuse_the_artifact() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(temp.path());
        let key = alignment_key("text", "narration", "align-v1");
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.upsert_chapter(chapter(0, 0.9));
        cache.write(&key, &artifact).expect("write artifact");

        assert!(cache.read(&key).is_some());
        let changed_text = alignment_key("text2", "narration", "align-v1");
        let changed_narration = alignment_key("text", "narration2", "align-v1");
        let changed_model = alignment_key("text", "narration", "align-v2");
        assert!(cache.read(&changed_text).is_none());
        assert!(cache.read(&changed_narration).is_none());
        assert!(cache.read(&changed_model).is_none());
    }

    #[test]
    fn an_artifact_from_an_older_rule_is_not_reused() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(temp.path());
        let key = alignment_key("text", "narration", "align-v1");
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.upsert_chapter(chapter(0, 0.9));
        // A schema-1 window kept only its longest confident run; the current
        // rule keeps the whole kept span, so it is not reused.
        artifact.schema = 1;
        cache.write(&key, &artifact).expect("write old artifact");
        assert!(
            cache.read(&key).is_none(),
            "an older rule's map is re-aligned, not trusted"
        );

        artifact.schema = ALIGN_SCHEMA;
        cache
            .write(&key, &artifact)
            .expect("write current artifact");
        assert!(cache.read(&key).is_some());
    }

    #[test]
    fn chapters_round_trip_and_update_confidence() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(temp.path());
        let key = alignment_key("text", "narration", "align-v1");
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.upsert_chapter(chapter(0, 0.8));
        artifact.upsert_chapter(chapter(1, 0.4));
        cache.write(&key, &artifact).expect("write");

        let read = cache.read(&key).expect("read");
        assert_eq!(read.chapters.len(), 2);
        assert_eq!(read.chapter(1).expect("chapter 1").title, "Chapter 2");
        assert!((read.book_confidence - 0.6).abs() < 1e-6);
        assert!(!read.complete);

        // Replacing a chapter does not duplicate it.
        let mut updated = read.clone();
        updated.upsert_chapter(chapter(1, 0.9));
        assert_eq!(updated.chapters.len(), 2);
        assert!((updated.book_confidence - 0.85).abs() < 1e-6);
    }

    #[test]
    fn a_corrupt_or_foreign_document_is_not_an_entry() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(temp.path());
        let key = alignment_key("text", "narration", "align-v1");
        let dir = cache.entry_dir(&key);
        fs::create_dir_all(&dir).expect("entry dir");
        fs::write(dir.join(ALIGN_ARTIFACT_FILE), "{ not json").expect("corrupt");
        assert!(cache.read(&key).is_none());

        // A valid document moved under the wrong directory is rejected.
        let other = alignment_key("other", "narration", "align-v1");
        let other_dir = cache.entry_dir(&other);
        fs::create_dir_all(&other_dir).expect("other dir");
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.upsert_chapter(chapter(0, 0.8));
        fs::write(
            other_dir.join(ALIGN_ARTIFACT_FILE),
            serde_json::to_string(&artifact).expect("json"),
        )
        .expect("write");
        assert!(cache.read(&other).is_none());
    }

    #[test]
    fn write_chapter_keeps_completed_chapters() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(temp.path());
        let key = alignment_key("text", "narration", "align-v1");
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.upsert_chapter(chapter(0, 0.8));
        cache.write(&key, &artifact).expect("write first");

        let updated = cache
            .write_chapter(artifact.clone(), chapter(1, 0.6))
            .expect("write second");
        assert_eq!(updated.chapters.len(), 2);
        assert!(updated.has_chapter(0));
        assert!(updated.has_chapter(1));
    }

    #[test]
    fn the_verdict_waits_for_a_complete_book_and_rejects_low_confidence() {
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.upsert_chapter(chapter(0, 0.9));
        assert_eq!(artifact.verdict(), AlignmentVerdict::Pending);
        assert!(!artifact.complete);

        artifact.finish(1);
        assert_eq!(artifact.verdict(), AlignmentVerdict::Matched);

        // A complete book below the floor is a mismatch, never approximate
        // following.
        let mut low = AlignmentArtifact::new(8, "text", "narration", "align-v1");
        low.upsert_chapter(chapter(0, 0.2));
        low.finish(1);
        assert_eq!(low.verdict(), AlignmentVerdict::Mismatch);
    }

    #[test]
    fn a_failed_probe_wins_even_before_the_book_is_complete() {
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.record_pairing(0.04, None);
        assert_eq!(artifact.pairing, Some(AlignmentVerdict::Mismatch));
        assert_eq!(artifact.pairing_confidence, Some(0.04));
        assert_eq!(artifact.verdict(), AlignmentVerdict::Mismatch);

        // A probe that matches cannot rescue a forced alignment whose own
        // confidence is below the floor.
        let mut rescued = AlignmentArtifact::new(8, "text", "narration", "align-v1");
        rescued.record_pairing(0.96, None);
        rescued.upsert_chapter(chapter(0, 0.1));
        rescued.finish(1);
        assert_eq!(rescued.verdict(), AlignmentVerdict::Mismatch);

        let mut good = AlignmentArtifact::new(9, "text", "narration", "align-v1");
        good.record_pairing(0.96, None);
        good.upsert_chapter(chapter(0, 0.9));
        good.finish(1);
        assert_eq!(good.verdict(), AlignmentVerdict::Matched);
    }

    #[test]
    fn a_partial_window_is_usable_only_where_it_covers() {
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.record_pairing(0.96, None);
        artifact.upsert_chapter(ChapterAlignment {
            index: 600_000,
            title: "Part 2".to_owned(),
            start_ms: 600_000,
            duration_ms: 120_000,
            confidence: 0.8,
            sentences: vec![SentenceAlignment {
                text: "A windowed sentence.".to_owned(),
                start_ms: 610_000,
                end_ms: 620_000,
                confidence: 0.8,
                section: None,
                text_index: None,
            }],
        });
        assert!(!artifact.complete);
        assert!(
            artifact
                .window(AlignWindow {
                    start_ms: 600_000,
                    duration_ms: 120_000
                })
                .is_some()
        );
        assert!(artifact.aligned_at(615_000));
        assert!(
            !artifact.aligned_at(650_000),
            "past the last matched sentence"
        );
        assert!(!artifact.aligned_at(100_000), "outside the aligned edge");
        // The map is the durable record of what is already aligned: the queue
        // asks it before re-deriving a playhead window after a relaunch.
        assert_eq!(
            artifact.completed_window_at(615_000),
            Some(AlignWindow {
                start_ms: 600_000,
                duration_ms: 120_000
            })
        );
        assert_eq!(
            artifact.completed_window_at(720_000),
            None,
            "past the window"
        );
        assert_eq!(
            artifact.completed_window_at(599_999),
            None,
            "before the window"
        );
        // A completed book still uses the whole-book rule.
        assert_eq!(artifact.verdict(), AlignmentVerdict::Pending);
    }

    #[test]
    fn an_overlapping_entry_with_a_sentence_at_the_position_wins_the_first_match() {
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.record_pairing(0.96, None);
        // The earlier window covers 0..600000 and its map ends at 200000.
        artifact.upsert_chapter(ChapterAlignment {
            index: 0,
            title: "Book".to_owned(),
            start_ms: 0,
            duration_ms: 600_000,
            confidence: 0.8,
            sentences: vec![SentenceAlignment {
                text: "The earlier window's sentence.".to_owned(),
                start_ms: 100_000,
                end_ms: 200_000,
                confidence: 0.8,
                section: None,
                text_index: None,
            }],
        });
        // A re-covered tail starts at 500000 and has a sentence in the overlap.
        artifact.upsert_chapter(ChapterAlignment {
            index: 500_000,
            title: "Book".to_owned(),
            start_ms: 500_000,
            duration_ms: 600_000,
            confidence: 0.8,
            sentences: vec![SentenceAlignment {
                text: "The re-covered tail's sentence.".to_owned(),
                start_ms: 550_000,
                end_ms: 560_000,
                confidence: 0.8,
                section: None,
                text_index: None,
            }],
        });

        // Both entries cover 550000; the earlier one has no sentence there and
        // its dead tail must not shadow the later entry's map.
        assert_eq!(
            artifact.chapter_at(550_000).map(|chapter| chapter.index),
            Some(500_000)
        );
        assert!(artifact.aligned_at(550_000));

        // Both cover 520000 but neither has a sentence there: the existing
        // first-match rule still wins, so the gap stays the earlier entry's.
        assert_eq!(
            artifact.chapter_at(520_000).map(|chapter| chapter.index),
            Some(0)
        );

        // Outside the overlap the only covering entry is returned.
        assert_eq!(
            artifact.chapter_at(150_000).map(|chapter| chapter.index),
            Some(0)
        );
        assert_eq!(
            artifact.chapter_at(900_000).map(|chapter| chapter.index),
            Some(500_000)
        );
    }

    #[test]
    fn an_anchor_is_kept_with_the_pair_and_asked_again_when_it_is_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(dir.path());
        let key = alignment_key("text", "narration", "bundle");
        let mut artifact = AlignmentArtifact::new(1, "text", "narration", "bundle");
        let anchor = AlignAnchor {
            unit_index: 0,
            unit_start_ms: 0,
            text_fraction: 0.0054,
            support: 343,
            confirmed: false,
        };
        artifact.record_pairing(0.81, Some(anchor));
        assert_eq!(artifact.anchor, Some(anchor));
        cache.write(&key, &artifact).expect("write");
        let read = cache.read(&key).expect("read");
        assert_eq!(read.anchor, Some(anchor), "the anchor survives a restart");
        assert!(
            !read.needs_probe(),
            "a current verdict with an anchor asks nothing again"
        );

        // An anchor written before the `confirmed` field existed reads as
        // unconfirmed: probe logic 4 re-probes it anyway, and treating it as
        // confirmed would let a crept value pass for a measured one.
        let mut legacy: serde_json::Value = serde_json::to_value(&artifact).expect("json anchor");
        legacy["anchor"]
            .as_object_mut()
            .expect("anchor object")
            .remove("confirmed");
        let legacy: AlignmentArtifact = serde_json::from_value(legacy).expect("legacy anchor");
        assert_eq!(legacy.anchor.map(|anchor| anchor.confirmed), Some(false));

        // A verdict from older probe logic keeps its chapters but has no
        // anchor, so the pair is asked again to gain one.
        let mut old = artifact.clone();
        old.pairing_probe = Some(2);
        old.anchor = None;
        assert!(old.needs_probe());
        // A mismatch never carries an anchor: the words were somewhere else.
        let mut mismatched = AlignmentArtifact::new(1, "text", "narration", "bundle");
        mismatched.record_pairing(0.12, Some(anchor));
        assert_eq!(mismatched.anchor, None);
        assert_eq!(mismatched.pairing, Some(AlignmentVerdict::Mismatch));
    }

    #[test]
    fn pairing_round_trips_and_old_artifacts_fall_back_to_alignment_confidence() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = AlignCache::new(temp.path());
        let key = alignment_key("text", "narration", "align-v1");
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.record_pairing(0.2, None);
        cache.write(&key, &artifact).expect("write");
        let read = cache.read(&key).expect("read");
        assert_eq!(read.pairing, Some(AlignmentVerdict::Mismatch));
        assert_eq!(read.pairing_confidence, Some(0.2));

        // An older document has no probe fields; its whole-book confidence is
        // still enough to decide.
        let mut legacy: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&artifact).expect("json")).expect("value");
        let object = legacy.as_object_mut().expect("object");
        object.remove("pairing");
        object.remove("pairingConfidence");
        object.remove("pairingProbe");
        object.insert("complete".to_owned(), serde_json::Value::Bool(true));
        object.insert("bookConfidence".to_owned(), serde_json::json!(0.8));
        let legacy: AlignmentArtifact = serde_json::from_value(legacy).expect("legacy");
        assert_eq!(legacy.pairing, None);
        assert_eq!(legacy.verdict(), AlignmentVerdict::Matched);
    }

    #[test]
    fn a_mismatch_from_an_older_probe_is_asked_again() {
        let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
        artifact.record_pairing(0.2, None);
        assert_eq!(artifact.verdict(), AlignmentVerdict::Mismatch);
        assert!(
            !artifact.forget_stale_mismatch(),
            "the current probe's verdict is still evidence"
        );

        // An artifact written before the probe changed carries an older
        // version (or none at all). The pair must be asked again, and its
        // completed chapters must survive.
        artifact.pairing_probe = Some(ALIGN_PROBE_VERSION - 1);
        artifact.upsert_chapter(chapter(0, 0.9));
        assert!(artifact.forget_stale_mismatch());
        assert_eq!(artifact.pairing, None);
        assert_eq!(artifact.pairing_confidence, None);
        assert_eq!(artifact.verdict(), AlignmentVerdict::Pending);
        assert!(artifact.has_chapter(0), "aligned chapters are kept");

        artifact.record_pairing(0.2, None);
        artifact.pairing_probe = None;
        assert!(artifact.forget_stale_mismatch(), "missing means version 1");
        assert_eq!(artifact.pairing, None);
    }

    #[test]
    fn trim_evicts_oldest_entries_and_respects_the_keep_argument() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        let mut dirs = Vec::new();
        for (index, seconds) in [(0, 10u64), (1, 20), (2, 30)] {
            let dir = root.join(format!("entry-{index}"));
            fs::create_dir_all(&dir).expect("dir");
            let file = dir.join(ALIGN_ARTIFACT_FILE);
            fs::write(&file, vec![0u8; 4]).expect("file");
            let modified = UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            File::options()
                .write(true)
                .open(&file)
                .expect("open")
                .set_modified(modified)
                .expect("mtime");
            dirs.push(dir);
        }

        let cache = AlignCache::with_limit(root, 8);
        cache.trim(None);
        assert!(!dirs[0].exists(), "least recently used goes first");
        assert!(dirs[1].exists());
        assert!(dirs[2].exists());

        let keep = dirs[1].clone();
        let protected = root.join("entry-old");
        fs::create_dir_all(&protected).expect("protected");
        fs::write(protected.join(ALIGN_ARTIFACT_FILE), vec![0u8; 4]).expect("protected file");
        File::options()
            .write(true)
            .open(protected.join(ALIGN_ARTIFACT_FILE))
            .expect("open")
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1))
            .expect("mtime");
        let cache = AlignCache::with_limit(root, 8);
        cache.trim(Some(&keep));
        assert!(keep.exists(), "the chapter being written is retained");
        assert!(!protected.exists(), "the next oldest is evicted instead");
    }
}
