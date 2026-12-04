//! Where the narration's words sit in the text, and how a window moves that map.
//!
//! The anchor is measured once from the pairing probe's opening and then set
//! and refined by completed windows. It lives beside [`crate::align`] because
//! the window arithmetic there needs it, but the refinement rule and its
//! evidence are their own concern: given the previous anchor, a window's
//! residuals and its support, what is the next anchor.

use serde::{Deserialize, Serialize};

use crate::align::ALIGN_PROBE_TEXT_SEARCH;

/// Where the narration's opening words actually sit in the text.
///
/// The proportional estimate assumes the text and the voice start together. A
/// book whose EPUB opens with praise pages, copyright or a foreword does not:
/// on *Ready Player One* chapter one begins at 0.54% of the text while the
/// estimate for the first three minutes ends at 0.42%, and a window that began
/// at the estimate spent most of its audio on words the narrator never reads.
///
/// The pairing probe already finds those words, because it must to score the
/// pair. Recording where it found them lets every window start from a measured
/// correspondence instead of a guess. It belongs to the pair — text hash plus
/// narration identity — exactly as the verdict does, so it is stored in the
/// same artifact and survives restarts.
///
/// It is measured on one unit's opening, so it describes that unit's start and
/// nothing else: [`AlignAnchor::shift`] ignores it for another unit rather than
/// applying a guess.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignAnchor {
    /// The unit whose opening was probed.
    pub unit_index: usize,
    pub unit_start_ms: i64,
    /// The fraction of the book's text where that opening's words begin.
    pub text_fraction: f64,
    /// How much evidence stands behind it: the probe's matched words, or a
    /// window's confident sentences after a refinement.
    pub support: usize,
    /// Whether a completed window has replaced the probe's opening guess.
    ///
    /// The probe measures where words sit in a three-minute opening, which is
    /// not yet a mapping for the whole unit: the opening may be unread front
    /// matter. [`AlignAnchor::refined`] uses the first completed window to
    /// compose the two once, and only then refines by residual. Missing on
    /// artifacts from before the field, which are re-probed anyway.
    #[serde(default)]
    pub confirmed: bool,
}

/// The text margin a window keeps once an anchor has measured where its words
/// are.
///
/// The wide margin exists because the proportional estimate could be minutes
/// off before anything had been measured; half a window of text either side is
/// what makes an unanchored window robust. With an anchor the window starts at
/// measured words, so the only remaining uncertainty is how the narration's
/// pace drifts over the next minutes. A tenth of the window covers that; a half
/// would put five minutes of unread text in front of the first sentence, which
/// the matcher then has to place somewhere.
pub const ALIGN_ANCHORED_TEXT_MARGIN: f64 = 0.1;

/// The furthest an anchor may move the proportional estimate.
///
/// An anchor is only trusted inside the region the probe searched: outside it
/// there is no evidence, and a wrong unit or a corrupted artifact must not drag
/// a window into another chapter. It is the same width as
/// [`ALIGN_PROBE_TEXT_SEARCH`], so the two cannot drift apart.
pub const ALIGN_ANCHOR_MAX_SHIFT: f64 = ALIGN_PROBE_TEXT_SEARCH;

/// The least a window must have placed confidently before it may move the
/// anchor.
///
/// Three sentences was the old floor, and it let a first window whose audio
/// opens with a publisher's announcement move the map with ten scattered
/// matches. Eight sentences is more than a handful and still reachable from a
/// ten-minute window that really matches; a handful is not a measurement.
pub const ALIGN_ANCHOR_MIN_SUPPORT: usize = 8;

/// The share of a window's own text that must be placed confidently before
/// that window may move an anchor a completed window has already confirmed.
///
/// A quarter, as the issue arrived at. A window that placed fewer than a
/// quarter of the text it was given has an announcement, unread front matter
/// or the wrong slice in it, and the median of its matches is biased by
/// whatever the narrator did not read. A tenth is the hard floor below which
/// nothing may move at all, even when eight sentences agree.
pub const ALIGN_ANCHOR_MIN_SHARE: f64 = 0.25;

/// The share of a window's own text that must be placed confidently before
/// the first completed window may set the anchor in place of the probe's
/// opening guess.
///
/// This one is lower than [`ALIGN_ANCHOR_MIN_SHARE`] on purpose. The first
/// window is the only one that can correct a probe anchor measured on an
/// opening it could not map — *Ready Player One*'s first window places 11 of
/// 86 sentences because its audio opens with a publisher's announcement, and
/// waiting for a quarter would leave the next window on the probe's guess.
/// The absolute floor is still a tenth and eight sentences; below that the
/// probe anchor stands and the next window tries to set it instead.
pub const ALIGN_ANCHOR_INITIAL_MIN_SHARE: f64 = 0.1;

/// The number of confident sentences that counts as fully supported.
///
/// Below it a confirmed step is scaled down by support: a window with twelve
/// matches is heard, but it does not command the map as strongly as one with
/// eighty. The first window that sets the anchor is gated instead of weighted,
/// because half of a wrong opening is still the wrong opening.
pub const ALIGN_ANCHOR_FULL_SUPPORT: usize = 32;

/// The share of a measured residual the anchor takes in one step.
///
/// A full median step is what made a 0.0009 change in the first window's
/// measurement move the map by the same amount and cost the next window
/// thirteen confident sentences. A half step lands between the anchor and the
/// new measurement, so one noisy window cannot throw the next slice across a
/// scene; the windows after it close the rest.
pub const ALIGN_ANCHOR_DAMPING: f64 = 0.5;

/// The furthest a confirmed refinement may move the anchor, as a share of that
/// window's own text.
///
/// [`ALIGN_ANCHOR_MAX_SHIFT`] is the outer ceiling — the probe's search width.
/// This is the inner one: a fortieth of a ten-minute window's text is about
/// fifteen seconds of narration, a sentence or two. A window that measured a
/// larger correction is a window that matched the wrong text or crossed a
/// skipped passage; the smaller step still follows it, but only after the
/// windows after it agree. The first window that sets the anchor is not under
/// this cap: it is the one measurement that replaces the probe's guess, and
/// half of it is already conservative.
pub const ALIGN_ANCHOR_MAX_STEP_SHARE: f64 = 0.025;

/// The unit a completed window belongs to.
///
/// The anchor is measured on one unit's opening and says nothing about another
/// unit, so a refinement carries the unit it was measured on and refuses one
/// that does not match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorWindow {
    pub unit_index: usize,
    pub unit_start_ms: i64,
    pub unit_duration_ms: i64,
    pub total_ms: i64,
}

/// How far one confidently placed sentence sits from the mapping in force.
///
/// `text_fraction` is where the sentence's text really is; `heard_ms` is where
/// the aligner heard it; `applied_shift` is the anchor the window's slice was
/// already moved by. Subtracting the proportional estimate *and* the applied
/// shift makes this a residual: zero means the window agrees with the mapping
/// it was given, and the negative of the anchor means the mapping is wrong.
/// The old rule subtracted only the estimate, so it counted the applied anchor
/// twice and the map crept by roughly its own size after every window.
pub fn anchor_residual(
    text_fraction: f64,
    heard_ms: i64,
    unit_start_ms: i64,
    unit_duration_ms: i64,
    applied_shift: f64,
) -> f64 {
    let unit_duration = unit_duration_ms.max(1) as f64;
    let proportional = (heard_ms - unit_start_ms).max(0) as f64 / unit_duration;
    text_fraction - proportional - applied_shift
}

impl AlignAnchor {
    /// Whether this anchor was measured on the unit a window belongs to.
    ///
    /// Only a unit that is the whole narration qualifies. There the unit's text
    /// fractions and the book's are the same number, which is what the anchor
    /// measures; a unit inside a longer book would need its own measurement,
    /// and applying this one to it would be a guess dressed as evidence. That
    /// is also the case the anchor exists for: an unmarked narration is one
    /// unit, and its proportional estimate is the one with nothing to check it.
    pub fn applies_to(&self, window: AnchorWindow) -> bool {
        let spans_book = window.unit_start_ms.max(0) == 0
            && window.unit_duration_ms.max(0) as f64 >= window.total_ms.max(1) as f64 * 0.99;
        spans_book
            && self.unit_index == window.unit_index
            && self.unit_start_ms == window.unit_start_ms
    }

    /// How far this anchor moves the proportional estimate for a window.
    pub fn shift(&self, window: AnchorWindow) -> f64 {
        if !self.applies_to(window) {
            return 0.0;
        }
        // The unit starts at zero on the book timeline, so the proportional
        // estimate puts its words at fraction zero.
        self.text_fraction
            .clamp(-ALIGN_ANCHOR_MAX_SHIFT, ALIGN_ANCHOR_MAX_SHIFT)
    }

    /// The anchor a completed window implies, from the residuals it measured.
    ///
    /// `residuals` are each kept sentence's [`anchor_residual`]; `considered`
    /// is how many sentences the window's text slice held; `text_width` is the
    /// fraction of the book that slice spans. The median residual is where the
    /// window says the mapping should be.
    ///
    /// An anchor the probe made and no window has confirmed is set once: the
    /// window's median residual is the correction to the anchor, because
    /// [`anchor_residual`] already subtracts the shift the slice was given. A
    /// confirmed anchor is refined by a damped, support-weighted step with a
    /// width cap, so a noisy window cannot throw the next slice.
    ///
    /// `None` when the window belongs to another unit, when there is too little
    /// evidence, or when the correction is larger than the probe could have
    /// found — that is a sign the window matched the wrong text, not that the
    /// Book drifted.
    pub fn refined(
        &self,
        window: AnchorWindow,
        residuals: &[f64],
        considered: usize,
        text_width: f64,
    ) -> Option<Self> {
        if !self.applies_to(window) {
            return None;
        }
        let mut sorted: Vec<f64> = residuals
            .iter()
            .copied()
            .filter(|residual| residual.is_finite())
            .collect();
        let support = sorted.len();
        let share = support as f64 / considered.max(1) as f64;
        // A confirmed anchor needs a quarter of the window; the first window
        // that sets it needs only a tenth, because a probe anchor measured on
        // an unread opening is worse than a thin measurement of the real one.
        let share_floor = if self.confirmed {
            ALIGN_ANCHOR_MIN_SHARE
        } else {
            ALIGN_ANCHOR_INITIAL_MIN_SHARE
        };
        if support < ALIGN_ANCHOR_MIN_SUPPORT || share < share_floor {
            return None;
        }
        sorted.sort_by(|left, right| left.partial_cmp(right).expect("finite residuals"));
        let median = sorted[support / 2];

        // `median` is already measured against the mapping the slice was given
        // ([`anchor_residual`] subtracts the applied shift), so it is the
        // correction to the anchor, not an absolute opening. On a correct
        // window it is near zero and the probe's measurement stands. The old
        // rule added the probe's own offset back before halving, so a window
        // that agreed with its slice still walked the map forward by half the
        // probe's offset — on *Ready Player One* 0.00527 became 0.00781 and the
        // next window's slice started 114 s of text late.
        let step = if self.confirmed {
            if median.abs() > ALIGN_ANCHOR_MAX_SHIFT {
                return None;
            }
            // Support scales the step: a window that barely cleared the
            // quarter moves the map less than one that placed most of its
            // text. Damping keeps the step between the anchor and the new
            // measurement, and the width cap keeps any single window to a
            // sentence or two of the next slice. Both are needed: the first
            // handles a noisy median, the second a window that matched a
            // whole passage in the wrong place.
            let weight = (support as f64 / ALIGN_ANCHOR_FULL_SUPPORT as f64).clamp(0.0, 1.0);
            let cap = (text_width.max(0.0) * ALIGN_ANCHOR_MAX_STEP_SHARE)
                .clamp(0.0, ALIGN_ANCHOR_MAX_SHIFT);
            (median * ALIGN_ANCHOR_DAMPING * weight).clamp(-cap, cap)
        } else {
            // The first window takes half the correction: its support is the
            // thinnest evidence that may move an anchor at all, and the
            // result must still lie inside the probe's search.
            if median.abs() > ALIGN_ANCHOR_MAX_SHIFT {
                return None;
            }
            median * ALIGN_ANCHOR_DAMPING
        };
        let fraction = self.text_fraction + step;
        if !(0.0..=1.0).contains(&fraction) {
            return None;
        }
        Some(Self {
            text_fraction: fraction,
            support,
            confirmed: true,
            ..*self
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::align::{
        ALIGN_WINDOW_MS, ALIGN_WINDOW_TEXT_MARGIN, text_window, window_at, window_text_span,
    };

    const MINUTE: i64 = 60_000;

    fn anchor() -> AlignAnchor {
        AlignAnchor {
            unit_index: 0,
            unit_start_ms: 0,
            // Ready Player One's chapter one: 0.54% of the text, with the
            // proportional estimate for a three-minute opening at ~0.0042.
            text_fraction: 0.0054,
            support: 343,
            confirmed: true,
        }
    }

    /// The probe's own anchor: measured on the opening, not yet a mapping for
    /// any completed window.
    fn probe_anchor() -> AlignAnchor {
        AlignAnchor {
            text_fraction: 0.00442,
            support: 351,
            confirmed: false,
            ..anchor()
        }
    }

    /// The unit the anchor above was measured on: one fifteen-hour narration.
    fn whole_book() -> AnchorWindow {
        let total = 15 * 60 * MINUTE;
        AnchorWindow {
            unit_index: 0,
            unit_start_ms: 0,
            unit_duration_ms: total,
            total_ms: total,
        }
    }

    /// The text width of one ten-minute window on that unit, with the anchored
    /// margin, which is what the step cap is a share of.
    fn window_width() -> f64 {
        let total = 15 * 60 * MINUTE;
        let window = window_at(0, total, 600 * MINUTE, ALIGN_WINDOW_MS);
        let (from, to) = window_text_span(
            0,
            0,
            total,
            total,
            window,
            ALIGN_WINDOW_TEXT_MARGIN,
            Some(&anchor()),
        );
        to - from
    }

    #[test]
    fn an_anchor_moves_the_window_where_the_probe_found_the_words() {
        let total = 15 * 60 * MINUTE;
        let window = window_at(0, total, 0, ALIGN_WINDOW_MS);
        let (plain_from, plain_to) = window_text_span(0, 0, total, total, window, 0.5, None);
        let (anchored_from, anchored_to) =
            window_text_span(0, 0, total, total, window, 0.5, Some(&anchor()));
        // It starts where the voice starts, not at the book's first page.
        assert!((anchored_from - anchor().text_fraction).abs() < 1e-9);
        // And it keeps only the margin that covers a pace change: a tenth of a
        // window either side instead of half of one.
        let (narrow_from, narrow_to) = text_window(0, total, window, ALIGN_ANCHORED_TEXT_MARGIN);
        assert!((anchored_from - (narrow_from + anchor().text_fraction)).abs() < 1e-9);
        assert!((anchored_to - (narrow_to + anchor().text_fraction)).abs() < 1e-9);
        let width = anchored_to - anchored_from;
        assert!(
            width < plain_to - plain_from,
            "an anchored window is narrower"
        );
        assert!(
            width >= window.duration_ms as f64 / total as f64,
            "but never narrower than the audio's own text"
        );
    }

    #[test]
    fn an_anchor_only_belongs_to_the_unit_it_was_measured_on() {
        let total = 15 * 60 * MINUTE;
        let window = window_at(0, total, 0, ALIGN_WINDOW_MS);
        let (plain_from, plain_to) = window_text_span(0, 0, total, total, window, 0.5, None);
        // Another unit index leaves the proportional estimate alone: the anchor
        // measured one opening and says nothing about another unit's.
        let other_unit = window_text_span(1, 0, total, total, window, 0.5, Some(&anchor()));
        assert_eq!(other_unit, (plain_from, plain_to));
        // So does a unit that is only part of the narration, even at the same
        // unit index and start: its text fractions are its own.
        let part_plain = window_text_span(0, 0, 60 * MINUTE, total, window, 0.5, None);
        let part = window_text_span(0, 0, 60 * MINUTE, total, window, 0.5, Some(&anchor()));
        assert_eq!(part, part_plain);
        // And a unit that starts later.
        let later = window_at(30 * MINUTE, 60 * MINUTE, 30 * MINUTE, ALIGN_WINDOW_MS);
        let later_plain = window_text_span(0, 30 * MINUTE, 60 * MINUTE, total, later, 0.5, None);
        let later_anchored = window_text_span(
            0,
            30 * MINUTE,
            60 * MINUTE,
            total,
            later,
            0.5,
            Some(&anchor()),
        );
        assert_eq!(later_anchored, later_plain);
    }

    #[test]
    fn an_anchor_cannot_move_the_estimate_further_than_the_probe_searched() {
        let mut far = anchor();
        far.text_fraction = 0.5;
        let total = 15 * 60 * MINUTE;
        let window = window_at(0, total, 0, ALIGN_WINDOW_MS);
        let (from, _) = window_text_span(0, 0, total, total, window, 0.5, Some(&far));
        assert!(
            (from - ALIGN_ANCHOR_MAX_SHIFT).abs() < 1e-9,
            "a corrupted anchor moves the map by the search width, not to half the book"
        );
    }

    #[test]
    fn a_residual_is_measured_against_the_mapping_the_window_was_given() {
        // Ten minutes into a fifteen-hour narration, the proportional estimate
        // puts the words at a tenth of the book; the anchor moved the slice by
        // 0.0004 on top of that.
        let total = 15 * 60 * MINUTE;
        let heard = 10 * MINUTE;
        let proportional = heard as f64 / total as f64;
        let residual = anchor_residual(proportional + 0.0004, heard, 0, total, 0.0004);
        assert!(residual.abs() < 1e-12, "the window agrees with its mapping");
        // The same text with no anchor applied is the local offset: a residual
        // of the anchor the slice was shifted by, not twice that.
        let unshifted = anchor_residual(proportional + 0.0004, heard, 0, total, 0.0);
        assert!((unshifted - 0.0004).abs() < 1e-12);
    }

    #[test]
    fn a_supported_window_walks_the_anchor_to_its_measurement() {
        let mut anchor = anchor();
        let target = anchor.text_fraction + 0.001;
        let width = window_width();
        let mut steps = Vec::new();
        for _ in 0..12 {
            // A fresh window measures the same target every time, and most of
            // its text is confident.
            let residual = target - anchor.text_fraction;
            let refined = anchor
                .refined(whole_book(), &[residual; 60], 120, width)
                .expect("half the window is well supported");
            steps.push(refined.text_fraction - anchor.text_fraction);
            anchor = refined;
        }
        // It closes the gap by half a step at a time, never jumps past it, and
        // settles on the measured value rather than overshooting it.
        assert!(anchor.text_fraction <= target + 1e-12);
        assert!((anchor.text_fraction - target).abs() < 2e-4);
        assert!(steps.iter().all(|step| *step > 0.0));
        assert!(
            steps.windows(2).all(|pair| pair[0] >= pair[1]),
            "the steps shrink as the gap closes: {steps:?}"
        );
    }

    #[test]
    fn the_first_completed_window_corrects_the_probe_anchor_by_its_residual() {
        let probe = probe_anchor();
        let width = window_width();
        // A window whose slice and audio agree measures residuals near zero.
        // The correction is that residual, not a second helping of the probe's
        // own offset: 0.00442 + 0.00021 / 2.
        let first = vec![0.00021; 71];
        let set = probe
            .refined(whole_book(), &first, 95, width)
            .expect("seventy-one of ninety-five is above the initial tenth");
        assert!(set.confirmed);
        assert!((set.text_fraction - 0.004_525).abs() < 1e-9);
        // A window that measured its words a little later moves the anchor by
        // exactly half of that residual and no more.
        let moved = probe
            .refined(whole_book(), &[0.001; 60], 90, width)
            .expect("a well-supported first window");
        assert!((moved.text_fraction - (0.00442 + 0.0005)).abs() < 1e-9);
        // The next window measures no residual from that anchor, so it stays:
        // setting happens once and does not creep.
        let held = set
            .refined(whole_book(), &[0.0; 53], 92, width)
            .expect("a well-supported window");
        assert!(held.confirmed);
        assert!((held.text_fraction - set.text_fraction).abs() < 1e-12);
        // A first window under a tenth leaves the probe anchor alone; the next
        // window tries to set it instead.
        assert!(
            probe
                .refined(whole_book(), &[-0.001; 8], 90, width)
                .is_none()
        );
        assert!(!probe.confirmed);
    }

    #[test]
    fn support_scales_the_step_and_a_poor_window_moves_nothing() {
        let anchor = anchor();
        let width = window_width();
        // The same residual from a marginal window and a well-supported one:
        // both are believed, but not equally.
        let marginal = anchor
            .refined(whole_book(), &[0.0004; 8], 32, width)
            .expect("a quarter of the window is the floor");
        let strong = anchor
            .refined(whole_book(), &[0.0004; 32], 32, width)
            .expect("a fully supported window");
        assert!(marginal.text_fraction > anchor.text_fraction);
        assert!(
            marginal.text_fraction < strong.text_fraction,
            "support weights the step, it does not just gate it"
        );
        // A confirmed anchor is not moved by the thin support that Ready
        // Player One's first window provides: its audio opens with an
        // announcement no text matches.
        let first_window: Vec<f64> = vec![-0.002; 10];
        assert!(
            anchor
                .refined(whole_book(), &first_window, 86, width)
                .is_none()
        );
        // A window that placed under a tenth of its text does not move the map,
        // even when eight sentences agree.
        assert!(
            anchor
                .refined(whole_book(), &[0.001; 8], 90, width)
                .is_none()
        );
        // Fewer than a handful is a coincidence, not a correspondence.
        assert!(
            anchor
                .refined(whole_book(), &[0.001; 7], 16, width)
                .is_none()
        );
    }

    #[test]
    fn a_window_from_another_unit_or_file_cannot_move_the_anchor() {
        let anchor = anchor();
        let width = window_width();
        let evidence = [0.001; 40];
        let elsewhere = AnchorWindow {
            unit_index: 1,
            ..whole_book()
        };
        assert!(anchor.refined(elsewhere, &evidence, 80, width).is_none());
        assert!(
            probe_anchor()
                .refined(elsewhere, &evidence, 80, width)
                .is_none()
        );
        // A unit that starts later, or is only part of the narration, has its
        // own text fractions and cannot inherit this measurement.
        let later = AnchorWindow {
            unit_start_ms: 60 * MINUTE,
            ..whole_book()
        };
        assert!(anchor.refined(later, &evidence, 80, width).is_none());
        let part = AnchorWindow {
            unit_duration_ms: 60 * MINUTE,
            ..whole_book()
        };
        assert!(anchor.refined(part, &evidence, 80, width).is_none());
        assert_eq!(anchor.shift(elsewhere), 0.0);
        assert_eq!(anchor.shift(whole_book()), 0.0054);
    }

    #[test]
    fn one_window_cannot_move_the_next_slice_more_than_a_sentence_or_two() {
        let anchor = anchor();
        let width = window_width();
        // A median this large is within the probe's search but far more than a
        // ten-minute window can justify: it is a window that matched the wrong
        // passage. It gets the capped step, not the jump.
        let refined = anchor
            .refined(whole_book(), &[0.02; 80], 100, width)
            .expect("a full window is supported");
        let step = refined.text_fraction - anchor.text_fraction;
        assert!((step - width * ALIGN_ANCHOR_MAX_STEP_SHARE).abs() < 1e-12);
        assert!(step < 0.001, "a sentence or two, not a scene");
        // Beyond the probe's search it is not this text at all.
        assert!(
            anchor
                .refined(whole_book(), &[0.2; 80], 100, width)
                .is_none()
        );
    }

    #[test]
    fn a_wrong_sentence_does_not_move_the_median() {
        let anchor = anchor();
        let width = window_width();
        let mut residuals = vec![0.0004; 39];
        residuals.push(-0.02);
        let refined = anchor
            .refined(whole_book(), &residuals, 80, width)
            .expect("thirty-nine of forty sentences agree");
        assert!(refined.text_fraction > anchor.text_fraction);
        assert_eq!(refined.support, 40);
    }
}
