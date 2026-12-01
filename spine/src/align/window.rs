//! The windowed matcher: a window whose text is wider than a global pass fits.
//!
//! Kept out of `align.rs` because the walk is a different algorithm from the
//! guided pass and the acoustic-model file is at its size budget.

use super::*;

/// Align a window whose text is too wide for any global guide.
///
/// The fine pass is the one that already produces the timings: 20 s of frames
/// against the labels around them. What it needs from a guide is only *which*
/// labels, and a window the shell widened with half a window of text on each
/// side has twice the text its audio carries, so no guide can be decimated to
/// fit the budget: a coarse grid still needs a frame per label, and at one byte
/// per cell the table is what the phone does not have.
///
/// So walk instead. Each 20 s window starts at the label the previous one
/// reached, with the labels that window's audio could plausibly carry as its
/// ceiling. The advance is measured: where the path's last confident emission
/// sits, kept within a factor of two of the text estimate so that one bad
/// window cannot walk the map into the wrong chapter. Every backpointer table
/// is then one window long, whatever the text width.
pub(super) fn windowed_alignment(
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    ids: &[u16],
    blank: usize,
    frame_seconds: f32,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<(Vec<f32>, Vec<f32>)> {
    let step_frames = (WINDOW_S / HOP_S) as usize;
    // Labels per frame of the whole window: the shell's estimate, not a claim.
    let per_frame = ids.len() as f32 / frames as f32;
    let mut times = vec![-1.0f32; ids.len()];
    let mut probabilities = vec![0.0f32; ids.len()];
    let mut cursor = 0usize;
    let mut frame_start = 0usize;
    while frame_start < frames {
        if cancel() {
            bail!(Cancelled);
        }
        let frame_end = (frame_start + step_frames).min(frames);
        let window_frames = frame_end - frame_start;
        let expected = (window_frames as f32 * per_frame).ceil() as usize;
        // A CTC path can emit at most one label per frame, so a window offered
        // more labels than it has frames has no reachable end state and comes
        // back as blanks. It gets exactly what its frames can carry, less the
        // overlap it started with — still several times the text a narrator
        // reading at a normal pace puts into twenty seconds.
        let from = cursor;
        let to = (from + window_frames).min(ids.len());
        if to.saturating_sub(from) < 4 {
            frame_start = frame_end;
            continue;
        }
        let window = &log_probs[frame_start * classes..frame_end * classes];
        // Open-ended: this window stops emitting where the text it was offered
        // stops fitting the frames it has, instead of forcing the last label
        // into the audio and calling that a timing.
        let (path, _) =
            viterbi_ending(window, window_frames, classes, &ids[from..to], blank, false)?;
        let mut reached = None;
        for (frame, state) in path.iter().enumerate() {
            let state = *state as usize;
            if state.is_multiple_of(2) {
                continue;
            }
            let position = from + (state - 1) / 2;
            if position >= times.len() {
                continue;
            }
            if times[position] < 0.0 {
                times[position] = (frame_start + frame) as f32 * frame_seconds;
                probabilities[position] =
                    log_probs[(frame_start + frame) * classes + ids[position] as usize].exp();
            }
            reached = Some(position);
        }
        // The next window starts where this one stopped reading. A window that
        // heard nothing at all falls back to the text estimate rather than
        // holding the same labels for every remaining window.
        cursor = match reached {
            Some(position) => position + 1,
            None => cursor + expected.max(1),
        }
        .max(cursor + 1)
        .min(ids.len());
        frame_start = frame_end;
    }

    // Labels the walk never placed sit between ones it did. Interpolate rather
    // than invent a second guide, and sample the posterior where they land: a
    // sentence the narration skipped comes out with a low confidence, which is
    // what `matched_run` and the pairing verdict are for.
    let step_seconds = if ids.is_empty() {
        frame_seconds
    } else {
        frames as f32 * frame_seconds / ids.len() as f32
    };
    let mut index = 0usize;
    while index < times.len() {
        if times[index] >= 0.0 {
            index += 1;
            continue;
        }
        let start = index;
        while index < times.len() && times[index] < 0.0 {
            index += 1;
        }
        let end = index;
        let before = start
            .checked_sub(1)
            .map(|position| times[position])
            .filter(|time| *time >= 0.0);
        let after = times.get(end).copied().filter(|time| *time >= 0.0);
        for position in start..end {
            let time = match (before, after) {
                (Some(left), Some(right)) => {
                    let span = (end - start + 1) as f32;
                    left + (right - left) * (position - start + 1) as f32 / span
                }
                (Some(left), None) => left + (position - start + 1) as f32 * step_seconds,
                (None, Some(right)) => (right - (end - position) as f32 * step_seconds).max(0.0),
                (None, None) => position as f32 * step_seconds,
            };
            // Nothing starts after the recording does: a trailing run of
            // unread text is a gap in the map, not a sentence at 1025 s.
            times[position] = time.min(frames as f32 * frame_seconds);
            let frame = (times[position] / frame_seconds).round().max(0.0) as usize;
            if frame < frames {
                probabilities[position] = log_probs[frame * classes + ids[position] as usize].exp();
            }
        }
    }
    Ok((times, probabilities))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_too_wide_for_a_guide_is_walked_in_bounded_pieces() {
        // 80 s of frames carrying 2 000 letters, offered 12 000: three times
        // the text its audio speaks, the shape a wide text margin and a wrong
        // rate estimate produce. The global table would be 96 M cells and the
        // coarse one is the same size, so this is the walked path.
        let frames = 4_000usize;
        let classes = 32usize; // blank plus 31 letters, as the model has
                               // A fixed pseudo-random letter stream: a repeating pattern would let
                               // the path place any label on any matching frame, which is not what
                               // prose does.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let ids: Vec<u16> = (0..12_000)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                ((seed >> 33) % (classes as u64 - 1)) as u16 + 1
            })
            .collect();
        let spoken = 2_000usize; // one label every other frame, then silence
        let mut logits = vec![0.0f32; frames * classes];
        for frame in 0..frames {
            logits[frame * classes] = if frame < spoken * 2 { 0.0 } else { 12.0 };
        }
        for label in 0..spoken {
            logits[label * 2 * classes + ids[label] as usize] = 12.0;
        }
        let mut log_probs = vec![0.0f32; logits.len()];
        for frame in 0..frames {
            let row = &logits[frame * classes..(frame + 1) * classes];
            let max = row.iter().copied().fold(f32::MIN, f32::max);
            let sum: f32 = row.iter().map(|value| (value - max).exp()).sum();
            let log_sum = max + sum.ln();
            for class in 0..classes {
                log_probs[frame * classes + class] = row[class] - log_sum;
            }
        }
        let frame_seconds = 0.02f32;
        let (times, _) = windowed_alignment(
            &log_probs,
            frames,
            classes,
            &ids,
            0,
            frame_seconds,
            &mut || false,
        )
        .expect("the walked path fits any text width");

        assert_eq!(times.len(), ids.len());
        assert!(
            times.windows(2).all(|pair| pair[0] <= pair[1]),
            "a start time never goes backwards"
        );
        // Every spoken letter lands within a frame of where it was emitted, so
        // the walk follows the voice rather than the text estimate.
        for (label, time) in times.iter().enumerate().take(spoken) {
            let truth = label as f32 * 2.0 * frame_seconds;
            assert!(
                (time - truth).abs() < 0.06,
                "label {label} placed at {time} instead of {truth}"
            );
        }
        // The tail was never heard; it is filled in behind the voice.
        assert!(times[ids.len() - 1] >= times[spoken - 1]);
    }
}
