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

/// The pairing probe's logic version, for terminal verdicts.
///
/// A mismatch is terminal: the queue refuses the Book until it is unpaired.
/// That is only honest while the probe that produced it is the probe that
/// would run now. Bump this when a probe change could flip a verdict, so an
/// artifact from the old logic is re-probed instead of rejecting the pair
/// forever; completed chapters are kept.
///
/// 1 (implicit, before the field existed): compared the first `probed/duration`
/// of the text estimate and divided by its words. 2: searches a wider region
/// for the best window of the heard length and divides by the heard words.
/// 3: also records where that window starts, so a window's text can be chosen
/// from a measured correspondence instead of the proportional estimate. An
/// artifact from 2 keeps its verdict but has no anchor, so it is re-probed to
/// gain one. 4: a completed window refines the anchor by a damped residual
/// against the mapping it was given, not by its shift from the proportional
/// estimate. An artifact from 3 may carry an anchor the old double count had
/// already crept, so it is re-probed once to reset it; completed chapters keep
/// their timings. 5: the probe anchors at the first word of the run the
/// narration actually reads, not at the left edge of its fixed-width search
/// window, which on an opening with a publisher's announcement could sit in
/// unread front matter. An artifact from 4 is re-probed once; its completed
/// chapters are kept.
pub const ALIGN_PROBE_VERSION: u32 = 5;

/// The longest audio slice aligned in one go.
///
/// A container with no parsed chapter marks used to become one whole-book unit;
/// a 21-hour file then meant decoding and aligning 21 hours before Follow could
/// start. Ten minutes is long enough that the map stays ahead of a listener and
/// short enough to decode, align and write in one bounded piece.
pub const ALIGN_WINDOW_MS: i64 = 10 * 60 * 1000;

/// How far before the listener a fresh window starts.
///
/// The first sentence is usually just behind the reported playhead; leading it
/// means Follow can light the sentence already being spoken instead of waiting
/// for the next one.
pub const ALIGN_WINDOW_LEAD_MS: i64 = 30 * 1000;

/// Extend the map when the playhead is this close to its end.
pub const ALIGN_WINDOW_AHEAD_MS: i64 = 2 * 60 * 1000;

/// Text margin on each side of a window, as a fraction of the window's own
/// estimated text. Half a window again is generous without turning a ten-minute
/// alignment into a thirty-minute one; [`text_window`] documents what a too
/// narrow estimate does.
pub const ALIGN_WINDOW_TEXT_MARGIN: f64 = 0.5;

/// Conservative wall-clock estimate: milliseconds of work per audio millisecond.
///
/// ADR 0009 measured 0.97x realtime for the bundle on a host, and the phone
/// allowance over that host number is what made this three. Measured again on
/// 2026-12-01 with the encoder on three threads instead of one, the same work
/// runs at 0.20x on the host (0.76x at one thread, sentence starts identical),
/// so three described a pipeline the app no longer runs. ONNX Runtime 1.32
/// (2026-12-02) brings that to about 0.16x on the same host, so this is now
/// roughly six times the measured host rate. The allowance is deliberately not
/// shortened: the 24% is a host measurement on a machine with no VNNI, and the
/// ARM gain is unproven. It still covers a phone core a few times slower than a
/// host core and a window that only gets the idle class while the listener is
/// using the app. The honest way to replace it is to time one completed window
/// on a device and show that rate for the windows after it. Being pessimistic
/// is the point: a shorter real run is honest, a longer one is not.
pub const ALIGN_WINDOW_WALL_RATE: f64 = 1.0;

/// A bounded slice of a narration, in milliseconds from the narration's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignWindow {
    pub start_ms: i64,
    pub duration_ms: i64,
}

impl AlignWindow {
    pub fn end_ms(self) -> i64 {
        self.start_ms.saturating_add(self.duration_ms)
    }

    pub fn contains(self, position_ms: i64) -> bool {
        position_ms >= self.start_ms && position_ms < self.end_ms()
    }
}

/// The window that starts at, or just before, `position_ms` inside one unit.
///
/// The window never leaves the unit and never runs longer than `window_ms`. A
/// position at or past the end returns the unit's last full window, so a restart
/// at the very end still has text to align. A unit shorter than one window is
/// returned whole, which keeps the one-chapter case honest.
pub fn window_at(
    unit_start_ms: i64,
    unit_duration_ms: i64,
    position_ms: i64,
    window_ms: i64,
) -> AlignWindow {
    let start = unit_start_ms.max(0);
    let duration = unit_duration_ms.max(0);
    let window_ms = window_ms.max(1);
    if duration == 0 {
        return AlignWindow {
            start_ms: start,
            duration_ms: 0,
        };
    }
    if duration <= window_ms {
        return AlignWindow {
            start_ms: start,
            duration_ms: duration,
        };
    }

    let end = start.saturating_add(duration);
    let position = position_ms.clamp(start, end);
    let mut window_start = if position >= end {
        end.saturating_sub(window_ms)
    } else {
        position.saturating_sub(ALIGN_WINDOW_LEAD_MS).max(start)
    };
    // Near the end, pull the window back so it is full sized rather than a
    // short stub; the overlap is harmless because completed work is skipped.
    if window_start.saturating_add(window_ms) > end {
        window_start = end.saturating_sub(window_ms);
    }
    let window_start = window_start.max(start);
    AlignWindow {
        start_ms: window_start,
        duration_ms: window_ms.min(end.saturating_sub(window_start)),
    }
}

/// The first window to align for a unit that has no map yet.
///
/// A listener who is already playing when alignment starts is somewhere in the
/// Book, and [`window_at`] would centre the window on them. That buries the
/// opening: on *Ready Player One* a listener at 63.7 s produced the window
/// 33.7..633.7 s, so the prologue's first sentence at 12.7 s had no map and
/// Follow stayed off for the first half minute of the recording.
///
/// So an unmapped unit starts at its beginning whenever that window still
/// reaches the listener. Someone who has jumped deep into a long Book keeps
/// their own place instead: the opening is then covered later by the ordinary
/// contiguous extension, which is better than making them wait for audio they
/// have already passed.
pub fn first_window_at(
    unit_start_ms: i64,
    unit_duration_ms: i64,
    position_ms: i64,
    mapped: bool,
) -> AlignWindow {
    let start = unit_start_ms.max(0);
    if !mapped && position_ms < start.saturating_add(ALIGN_WINDOW_MS) {
        window_at(unit_start_ms, unit_duration_ms, start, ALIGN_WINDOW_MS)
    } else {
        window_at(
            unit_start_ms,
            unit_duration_ms,
            position_ms,
            ALIGN_WINDOW_MS,
        )
    }
}

/// Where the next window extension starts after a completed window.
///
/// The cursor is set to the window's audio end at queue time. Once the entry is
/// written, its last kept sentence is the real edge of the map: the aligner
/// cannot place text it did not hear, so the tail between that sentence and the
/// audio end has no Follow entry and must be re-covered rather than stepped
/// past. Clamp to the window itself so a stale or malformed entry cannot walk
/// the cursor backwards out of the audio, and fall back to the audio end when
/// the entry has no sentences.
pub fn extension_cursor(window: AlignWindow, last_kept_end_ms: Option<i64>) -> i64 {
    let end = window.end_ms();
    let floor = window.start_ms.saturating_add(1).min(end);
    last_kept_end_ms.unwrap_or(end).clamp(floor, end)
}

/// The text fraction range for one window, with a margin on both sides.
///
/// The map is audio to text, so the true text offset is not known before the
/// first alignment. The window's position within its unit gives an estimate;
/// `margin` (as a fraction of the window's own text) widens it enough that a
/// normal speech-rate variation leaves the true start inside. The caller keeps
/// only the sentences that matched, so a wide margin costs time but cannot
/// invent text. A margin that is still too narrow shows up as no contiguous
/// matched run, which the shell surfaces rather than following a guess.
pub fn text_window(
    unit_start_ms: i64,
    unit_duration_ms: i64,
    window: AlignWindow,
    margin: f64,
) -> (f64, f64) {
    let total = unit_duration_ms.max(1) as f64;
    let start = ((window.start_ms - unit_start_ms).max(0) as f64 / total).clamp(0.0, 1.0);
    let end = ((window.end_ms() - unit_start_ms).max(0) as f64 / total).clamp(0.0, 1.0);
    let span = (end - start).max(0.0);
    let margin = (margin.max(0.0) * span).min(1.0);
    (
        (start - margin).clamp(0.0, 1.0),
        (end + margin).clamp(0.0, 1.0),
    )
}

/// How far each side of a window's text estimate the pairing probe searches.
///
/// The probe must not condemn a right pair because the text estimate is early.
/// The estimate is proportional, so an unread title page, praise pages or a
/// foreword shifts the real words backwards; missing or wrong chapter marks
/// shift them anywhere within their chapter. A twentieth of the book is wider
/// than the front matter in the books measured (Ready Player One's praise and
/// copyright pages are 0.54% of its text) and still small enough that a wrong
/// book has to contain most of the heard words in order to pass. The probe
/// scores a text window the length of what it heard, so widening the search
/// costs time but cannot inflate the score by giving it more words to hit.
pub const ALIGN_PROBE_TEXT_SEARCH: f64 = 0.05;

/// The text fraction range the pairing probe searches for a unit's opening.
///
/// The probe hears the first `probe_ms` of the unit; the text estimate for
/// those words is `unit_start_ms` to `unit_start_ms + probe_ms` on the book
/// timeline. That estimate is widened by `search` on both sides because the
/// narration need not begin exactly where proportional text says it does.
pub fn probe_text_span(
    unit_start_ms: i64,
    total_ms: i64,
    probe_ms: i64,
    search: f64,
) -> (f64, f64) {
    let total = total_ms.max(1) as f64;
    let start = (unit_start_ms.max(0) as f64 / total).clamp(0.0, 1.0);
    let end = ((unit_start_ms.max(0).saturating_add(probe_ms)) as f64 / total).clamp(0.0, 1.0);
    let search = search.max(0.0);
    (
        (start - search).clamp(0.0, 1.0),
        (end + search).clamp(0.0, 1.0),
    )
}

pub use crate::align_anchor::{
    ALIGN_ANCHORED_TEXT_MARGIN, AlignAnchor, AnchorWindow, anchor_residual,
};

/// The text fraction range for one window, anchored when there is an anchor.
///
/// The window keeps its margin: the anchor moves the estimate, it does not
/// narrow it. Rate variation over a ten-minute window is what the margin is
/// for, and the anchor is a constant offset measured at the unit's opening.
pub fn window_text_span(
    unit_index: usize,
    unit_start_ms: i64,
    unit_duration_ms: i64,
    total_ms: i64,
    window: AlignWindow,
    margin: f64,
    anchor: Option<&AlignAnchor>,
) -> (f64, f64) {
    let identity = AnchorWindow {
        unit_index,
        unit_start_ms,
        unit_duration_ms,
        total_ms,
    };
    let applies = anchor.is_some_and(|anchor| anchor.applies_to(identity));
    // An anchored range starts where the probe measured the words, so it keeps
    // only the margin that covers a pace change: half a window of unread text
    // in front of the first sentence is what the wide margin costs, and the
    // matcher has to place all of it somewhere.
    let margin = if applies {
        ALIGN_ANCHORED_TEXT_MARGIN
    } else {
        margin
    };
    let (start, end) = text_window(unit_start_ms, unit_duration_ms, window, margin);
    let shift = anchor.map_or(0.0, |anchor| anchor.shift(identity));
    (
        (start + shift).clamp(0.0, 1.0),
        (end + shift).clamp(0.0, 1.0),
    )
}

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

    /// True when the work comes in units too long to align in one pass.
    ///
    /// This is the Dune case: a 22-hour m4b whose only "chapter" covers the
    /// whole file, whether its marks were never parsed or parsed as one. Ruling
    /// on the unit length rather than on the mark count is what keeps it
    /// windowed: one unit of 22 hours is the same work as no unit at all, and
    /// aligning it whole would decode and transcribe for days before the first
    /// sentence was known. A normally chaptered narration keeps the
    /// chapter-by-chapter path so its artifacts and progress mean what they
    /// did.
    ///
    /// A folder set is units only by accident: a ripper that splits a book into
    /// two 8-hour parts makes each part a unit, and such a part cannot be
    /// decoded whole either. The file's own length decides, exactly as for a
    /// container's chapter.
    pub fn needs_windows(&self) -> bool {
        self.units()
            .iter()
            .any(|unit| unit.duration_ms > ALIGN_WINDOW_MS)
    }

    /// The opening of one unit, in that unit's own file.
    ///
    /// The pairing probe listens to the start of the chapter the listener is
    /// in, not to the start of the Book: a folder set's file begins at zero
    /// however far into the Book the chapter sits, and seeking to the Book
    /// offset inside it lands hours past the words being compared.
    pub fn unit_opening(&self, unit: &AlignmentChapterSource, limit_ms: i64) -> (i64, i64) {
        let (start, _) = self.decode_span(unit, None);
        (start, limit_ms.max(1).min(unit.duration_ms.max(1)))
    }

    /// The span to hand the decoder for one unit.
    ///
    /// A container's chapter marks are offsets in one file, so the window's
    /// book-timeline start is also the seek target. A folder set gives every
    /// file its own timeline, so a window is measured from the unit's own
    /// start; without that, a window from part four would seek into part four
    /// at part one's offset.
    pub fn decode_span(
        &self,
        unit: &AlignmentChapterSource,
        window: Option<AlignWindow>,
    ) -> (i64, i64) {
        match (self.shape.as_str(), window) {
            ("mp3-set", Some(window)) => {
                ((window.start_ms - unit.start_ms).max(0), window.duration_ms)
            }
            ("mp3-set", None) => (0, unit.duration_ms),
            (_, Some(window)) => (window.start_ms.max(0), window.duration_ms),
            (_, None) => (unit.start_ms.max(0), unit.duration_ms),
        }
    }

    /// The unit the listener is in.
    ///
    /// A window starts inside the chapter that holds the voice, never at the
    /// first chapter of the file. A position past the last unit's end lands on
    /// that last unit; one before the first lands on the first.
    pub fn unit_at(&self, position_ms: i64) -> Option<AlignmentChapterSource> {
        let units = self.units();
        let position = position_ms.max(0);
        units
            .iter()
            .find(|unit| {
                position >= unit.start_ms
                    && position < unit.start_ms.saturating_add(unit.duration_ms)
            })
            .or_else(|| units.iter().find(|unit| unit.start_ms > position))
            .or_else(|| units.last())
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60_000;

    fn unit() -> AlignmentSource {
        AlignmentSource {
            book_id: 1,
            identity: "n".to_owned(),
            shape: "m4b".to_owned(),
            path: "book.m4b".to_owned(),
            duration_ms: Some(21 * 60 * MINUTE),
            chapters: Vec::new(),
        }
    }

    #[test]
    fn an_unmapped_book_starts_its_first_window_at_the_beginning() {
        // The phone log that prompted this: play began at 63.7 s, so the window
        // was 33.7..633.7 s and the prologue's first sentence at 12.7 s had no
        // map. Follow stayed off for the first half minute of the recording.
        let hour = 60 * MINUTE;
        let unmapped = first_window_at(0, hour, 63_700, false);
        assert_eq!(unmapped.start_ms, 0);
        assert_eq!(unmapped.duration_ms, ALIGN_WINDOW_MS);

        // A listener deep into the Book keeps their own place: starting at zero
        // would not reach them, and the opening is covered later.
        let deep = first_window_at(0, hour, 30 * MINUTE, false);
        assert_eq!(deep.start_ms, 30 * MINUTE - ALIGN_WINDOW_LEAD_MS);

        // Once anything is mapped the playhead leads again.
        let mapped = first_window_at(0, hour, 63_700, true);
        assert_eq!(mapped.start_ms, 63_700 - ALIGN_WINDOW_LEAD_MS);
    }

    #[test]
    fn the_probe_searches_wider_than_its_estimate() {
        // Ready Player One: the estimate for the first three minutes is
        // 0.000..0.0032 of the book, but chapter one does not start until
        // 0.0054 because the praise and copyright pages are never read.
        let (start, end) = probe_text_span(0, 940 * MINUTE, 3 * MINUTE, 0.05);
        assert_eq!(start, 0.0);
        assert!(end >= 0.053, "the search must reach chapter one, got {end}");
        // A later unit keeps the same width on both sides.
        let (start, end) = probe_text_span(500 * MINUTE, 940 * MINUTE, 3 * MINUTE, 0.05);
        assert!((start - (500.0 / 940.0 - 0.05)).abs() < 1e-9);
        assert!((end - (503.0 / 940.0 + 0.05)).abs() < 1e-9);
    }

    #[test]
    fn the_probe_search_never_leaves_the_book() {
        assert_eq!(probe_text_span(0, 60 * MINUTE, MINUTE, 0.5).0, 0.0);
        assert_eq!(
            probe_text_span(59 * MINUTE, 60 * MINUTE, MINUTE, 0.5).1,
            1.0
        );
    }

    #[test]
    fn a_short_unit_is_one_whole_window() {
        let window = window_at(0, 5 * MINUTE, 12 * MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(
            window,
            AlignWindow {
                start_ms: 0,
                duration_ms: 5 * MINUTE
            }
        );
    }

    #[test]
    fn a_window_starts_just_before_the_playhead_within_the_unit() {
        let window = window_at(0, 21 * 60 * MINUTE, 120 * MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(window.start_ms, 120 * MINUTE - ALIGN_WINDOW_LEAD_MS);
        assert_eq!(window.duration_ms, ALIGN_WINDOW_MS);
    }

    #[test]
    fn the_first_window_does_not_start_before_the_unit() {
        let window = window_at(10 * MINUTE, 60 * MINUTE, 10 * MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(window.start_ms, 10 * MINUTE);
        assert_eq!(window.duration_ms, ALIGN_WINDOW_MS);
    }

    #[test]
    fn a_position_past_the_end_returns_the_last_full_window() {
        let window = window_at(0, 21 * MINUTE, 99 * MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(window.end_ms(), 21 * MINUTE);
        assert_eq!(window.duration_ms, ALIGN_WINDOW_MS);
    }

    #[test]
    fn a_window_extends_from_its_last_kept_sentence_within_its_own_bounds() {
        let window = AlignWindow {
            start_ms: 600_000,
            duration_ms: 600_000,
        };
        // The normal case: the last kept sentence ends before the audio does,
        // so the next window starts at the map's edge.
        assert_eq!(extension_cursor(window, Some(1_150_000)), 1_150_000);
        // An entry with no sentences keeps the old behaviour.
        assert_eq!(extension_cursor(window, None), 1_200_000);
        // A stale end cannot walk behind the window or past its audio.
        assert_eq!(extension_cursor(window, Some(0)), 600_001);
        assert_eq!(extension_cursor(window, Some(9_999_999)), 1_200_000);
        // A zero-length window cannot produce a cursor outside itself.
        assert_eq!(
            extension_cursor(
                AlignWindow {
                    start_ms: 600_000,
                    duration_ms: 0,
                },
                Some(1),
            ),
            600_000
        );
    }

    #[test]
    fn a_window_never_straddles_the_unit_boundary() {
        // A window requested near the end of the first chapter stops there
        // instead of decoding into the next chapter's bytes.
        let window = window_at(0, 10 * MINUTE, 9 * MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(
            window,
            AlignWindow {
                start_ms: 0,
                duration_ms: 10 * MINUTE
            }
        );
        assert_eq!(window.end_ms(), 10 * MINUTE);
    }

    #[test]
    fn a_zero_length_unit_is_not_given_invented_audio() {
        let window = window_at(5 * MINUTE, 0, 5 * MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(
            window,
            AlignWindow {
                start_ms: 5 * MINUTE,
                duration_ms: 0
            }
        );
    }

    #[test]
    fn text_fractions_are_the_window_position_plus_a_bounded_margin() {
        let window = window_at(0, 100 * MINUTE, 50 * MINUTE, 10 * MINUTE);
        let (start, end) = text_window(0, 100 * MINUTE, window, 0.5);
        // The window covers 0.495..0.595; half a window again each side is
        // 0.05, giving 0.445..0.645.
        assert!((start - 0.445).abs() < 1e-9);
        assert!((end - 0.645).abs() < 1e-9);
        assert!(start >= 0.0 && end <= 1.0);
    }

    #[test]
    fn text_fractions_clamp_at_the_book_edges() {
        let first = window_at(0, 100 * MINUTE, 0, 10 * MINUTE);
        assert_eq!(text_window(0, 100 * MINUTE, first, 0.5).0, 0.0);
        let last = window_at(0, 100 * MINUTE, 100 * MINUTE, 10 * MINUTE);
        assert_eq!(text_window(0, 100 * MINUTE, last, 0.5).1, 1.0);
    }

    #[test]
    fn a_window_with_the_whole_unit_maps_to_the_whole_text() {
        let window = window_at(0, 5 * MINUTE, MINUTE, ALIGN_WINDOW_MS);
        assert_eq!(text_window(0, 5 * MINUTE, window, 0.5), (0.0, 1.0));
    }

    #[test]
    fn a_unit_longer_than_a_window_needs_windows() {
        assert!(unit().needs_windows());

        let mut marked = unit();
        marked.chapters = vec![
            AlignmentChapterSource {
                index: 0,
                title: "One".to_owned(),
                path: "book.m4b".to_owned(),
                start_ms: 0,
                duration_ms: 30 * MINUTE,
            },
            AlignmentChapterSource {
                index: 1,
                title: "Two".to_owned(),
                path: "book.m4b".to_owned(),
                start_ms: 30 * MINUTE,
                duration_ms: 30 * MINUTE,
            },
        ];
        assert!(
            marked.needs_windows(),
            "a thirty-minute mark is more than one bounded window"
        );

        let mut short = unit();
        short.duration_ms = Some(5 * MINUTE);
        assert!(!short.needs_windows());

        // A folder set of short parts is units already and stays on the
        // chapter path; one long part is windowed like any other long unit.
        let mut parts = unit();
        parts.shape = "mp3-set".to_owned();
        parts.duration_ms = Some(10 * MINUTE);
        parts.chapters = vec![
            AlignmentChapterSource {
                index: 0,
                title: "Part 1".to_owned(),
                path: "Part 1.mp3".to_owned(),
                start_ms: 0,
                duration_ms: 10 * MINUTE,
            },
            AlignmentChapterSource {
                index: 1,
                title: "Part 2".to_owned(),
                path: "Part 2.mp3".to_owned(),
                start_ms: 10 * MINUTE,
                duration_ms: 10 * MINUTE,
            },
        ];
        assert!(!parts.needs_windows());

        let mut long_parts = parts.clone();
        long_parts.chapters[1].duration_ms = 940 * MINUTE;
        assert!(
            long_parts.needs_windows(),
            "a folder whose second file is 15 hours long cannot be decoded whole"
        );
    }

    #[test]
    fn a_set_window_is_measured_from_its_own_file() {
        let mut source = unit();
        source.shape = "mp3-set".to_owned();
        source.chapters = vec![
            AlignmentChapterSource {
                index: 0,
                title: "Part 1".to_owned(),
                path: "Part 1.mp3".to_owned(),
                start_ms: 0,
                duration_ms: 60 * MINUTE,
            },
            AlignmentChapterSource {
                index: 1,
                title: "Part 2".to_owned(),
                path: "Part 2.mp3".to_owned(),
                start_ms: 60 * MINUTE,
                duration_ms: 940 * MINUTE,
            },
        ];
        let part_two = source.units()[1].clone();
        let window = window_at(
            part_two.start_ms,
            part_two.duration_ms,
            part_two.start_ms + 5 * MINUTE,
            ALIGN_WINDOW_MS,
        );
        // The book timeline says 65 minutes in; the file itself is a lead
        // before that, not 65 minutes in.
        assert_eq!(
            source.decode_span(&part_two, Some(window)),
            (window.start_ms - part_two.start_ms, window.duration_ms)
        );
        assert_eq!(
            source.decode_span(&part_two, Some(window)).0,
            5 * MINUTE - ALIGN_WINDOW_LEAD_MS
        );
        assert_eq!(source.decode_span(&part_two, None), (0, 940 * MINUTE));
        // The pairing probe listens to the start of the chapter's own file,
        // not to the book offset that would land hours past it.
        assert_eq!(source.unit_opening(&part_two, 3 * MINUTE), (0, 3 * MINUTE));

        let mut container_source = source.clone();
        container_source.shape = "m4b".to_owned();
        let mut container = part_two.clone();
        container.path = "book.m4b".to_owned();
        container.start_ms = 60 * MINUTE;
        assert_eq!(
            container_source.unit_opening(&container, 3 * MINUTE),
            (60 * MINUTE, 3 * MINUTE)
        );
        // Never past the end of a short unit.
        container.duration_ms = MINUTE;
        assert_eq!(
            container_source.unit_opening(&container, 3 * MINUTE),
            (60 * MINUTE, MINUTE)
        );
    }

    #[test]
    fn one_chapter_mark_covering_the_whole_file_is_windows_too() {
        // Dune's m4b reports a single 22-hour "chapter". Counting marks said
        // "chaptered" and aligned the whole file in one job; the unit's length
        // is what matters, so the same file is windowed either way.
        let mut whole_file_as_one_chapter = unit();
        whole_file_as_one_chapter.duration_ms = Some(22 * 60 * MINUTE);
        whole_file_as_one_chapter.chapters = vec![AlignmentChapterSource {
            index: 0,
            title: "Dune".to_owned(),
            path: "book.m4b".to_owned(),
            start_ms: 0,
            duration_ms: 22 * 60 * MINUTE,
        }];
        assert!(whole_file_as_one_chapter.needs_windows());
        assert_eq!(whole_file_as_one_chapter.units().len(), 1);
    }

    #[test]
    fn real_chapters_short_enough_to_decode_stay_on_the_chapter_path() {
        let mut chaptered = unit();
        chaptered.chapters = (0..3)
            .map(|index| AlignmentChapterSource {
                index,
                title: format!("Chapter {}", index + 1),
                path: "book.m4b".to_owned(),
                start_ms: index as i64 * 5 * MINUTE,
                duration_ms: 5 * MINUTE,
            })
            .collect();
        assert!(
            !chaptered.needs_windows(),
            "five-minute marks are each their own unit"
        );
    }
}
