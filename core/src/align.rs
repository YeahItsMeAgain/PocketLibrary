//! Shared shapes for aligning a narration to the book's own text.
//!
//! The alignment engine lives in the shell (it needs audio decoding and ONNX
//! Runtime); this module only owns the data the shell and the catalog agree on.
//! The artifact itself is in [`crate::align_cache`], the work order in
//! [`crate::align_queue`], and EPUB text extraction in [`crate::align_text`].

use serde::{Deserialize, Serialize};

/// The lowest confidence that still means "this narration is this text".
///
/// The probe and the forced aligner measure different things, so this is a
/// conservative floor for both. ADR 0009 records the host measurement and the
/// device re-calibration that still stands.
pub const ALIGN_CONFIDENCE_THRESHOLD: f32 = 0.45;

/// What the pair is, once enough of it has been measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlignmentVerdict {
    /// The artifact is not complete yet; Follow stays off.
    Pending,
    /// This narration matches this text; Follow may use the timings.
    Matched,
    /// This narration does not match this text; never use it for Follow.
    Mismatch,
}

impl AlignmentVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Matched => "matched",
            Self::Mismatch => "mismatch",
        }
    }
}

/// One narration chapter as the alignment worker needs it.
///
/// A container supplies chapter marks; a folder set supplies one file per
/// chapter. `path` is library-relative and never crosses the command wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignmentChapterSource {
    pub index: usize,
    pub title: String,
    pub path: String,
    pub start_ms: i64,
    pub duration_ms: i64,
}

/// The narration half of an alignment key, plus the chapters to work through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignmentSource {
    pub book_id: i64,
    /// The narration's own content hash. A replaced recording gets a new key.
    pub identity: String,
    pub shape: String,
    /// Library-relative narration path (container or folder representative).
    pub path: String,
    pub duration_ms: Option<i64>,
    pub chapters: Vec<AlignmentChapterSource>,
}

impl AlignmentSource {
    /// Chapters with a usable duration, falling back to one whole-file unit.
    ///
    /// A container whose chapter marks are not parsed yet still aligns; it just
    /// resumes at the whole book instead of at the last chapter.
    pub fn units(&self) -> Vec<AlignmentChapterSource> {
        let usable: Vec<_> = self
            .chapters
            .iter()
            .filter(|chapter| chapter.duration_ms > 0)
            .enumerate()
            .map(|(index, chapter)| AlignmentChapterSource {
                index,
                title: chapter.title.clone(),
                path: chapter.path.clone(),
                start_ms: chapter.start_ms,
                duration_ms: chapter.duration_ms,
            })
            .collect();
        if !usable.is_empty() {
            return usable;
        }
        vec![AlignmentChapterSource {
            index: 0,
            title: "Book".to_owned(),
            path: self.path.clone(),
            start_ms: 0,
            duration_ms: self.duration_ms.unwrap_or(0).max(0),
        }]
    }
}
