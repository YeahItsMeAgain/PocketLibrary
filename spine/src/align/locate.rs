//! Where a window's narration starts inside its wider text slice.
//!
//! The slice keeps a margin before the measured words, and a repeated window
//! overlaps the previous one, so its opening sentences were spoken *before*
//! this audio began. The forced walk cannot skip them — every label must be
//! emitted in order — so the aligner locates the first sentence that really
//! sounds in the opening and drops the text before it. `locate_start` is the
//! per-sentence probe; `locate_window` chooses among the opening's candidates.

use anyhow::{bail, Result};

use super::{viterbi, Cancelled, CtcAligner};

/// Where this window's narration starts inside the text slice.
///
/// The slice is deliberately wider than the window's audio. Leading text
/// was spoken before this audio began, and the walk cannot skip it: every
/// label must be emitted in order, so a minute of margin costs a minute of
/// the window. Score the first substantial sentences over the opening and
/// start at the earliest one that really sounds there.
pub(super) fn locate_window(
    aligner: &CtcAligner,
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    text: &[String],
    frame_seconds: f32,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<(usize, usize)> {
    let mut scored: Vec<(usize, usize, f32)> = Vec::new();
    let mut words_seen = 0usize;
    for (index, sentence) in text.iter().enumerate() {
        let words = sentence.split_whitespace().count();
        if words <= 5 {
            continue;
        }
        let probe = aligner.text_ids(std::slice::from_ref(sentence));
        if probe.ids.is_empty() {
            continue;
        }
        let (frame, score) = locate_start(
            log_probs,
            frames,
            classes,
            &probe.ids,
            words,
            aligner.blank as usize,
            frame_seconds,
            cancel,
        )?;
        scored.push((index, frame, score));
        words_seen += words;
        // A tenth of a window is about 150 words; past a couple of hundred
        // the window's own prose must have started.
        if scored.len() >= 16 || words_seen >= 240 {
            break;
        }
    }
    let Some(&(first_index, first_frame, _)) = scored.first() else {
        return Ok((0, 0));
    };
    let best = scored
        .iter()
        .map(|(_, _, score)| *score)
        .fold(f32::MIN, f32::max);
    // Prefer the earliest sentence that aligns nearly as well as the best:
    // unspoken margin scores far below prose that is actually in the audio,
    // and a later sentence that is also spoken in the opening must not
    // displace the first one.
    for &(index, frame, score) in &scored {
        if score >= best - 0.75 {
            // A chapter heading is one or two short blocks and *is* read
            // aloud before the first prose. Keep those; a longer list of
            // short lines is a contents page the narrator never reads.
            let start = if index == first_index && index <= 3 {
                0
            } else {
                index
            };
            return Ok((start, frame));
        }
    }
    Ok((first_index, first_frame))
}

/// Slide the probe sentence over the first 45 s and keep the best-scoring
/// window, then start the full alignment two seconds before it. Returns the
/// start frame and the path's mean log-probability per label, which tells a
/// sentence that is really in the audio from one that is not.
#[allow(clippy::too_many_arguments)]
pub(super) fn locate_start(
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    probe: &[u16],
    words: usize,
    blank: usize,
    frame_seconds: f32,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<(usize, f32)> {
    let duration = frames as f32 * frame_seconds;
    let tokens = words.max(1) as f32;
    let window_s = (0.42 * tokens + 3.0).clamp(12.0, 26.0).min(duration);
    let window_frames = (window_s / frame_seconds).round() as usize;
    if window_frames <= probe.len() + 2 {
        return Ok((0, f32::MIN));
    }
    let limit = (45.0f32.min(duration - window_s).max(0.0) / frame_seconds).round() as usize;
    let mut best = f32::MIN;
    let mut best_frame = 0usize;
    for frame_start in (0..=limit).step_by((1.0 / frame_seconds).round().max(1.0) as usize) {
        if cancel() {
            bail!(Cancelled);
        }
        let frame_end = (frame_start + window_frames).min(frames);
        if frame_end.saturating_sub(frame_start) <= probe.len() + 2 {
            continue;
        }
        let window = &log_probs[frame_start * classes..frame_end * classes];
        let (_, score) = viterbi(window, frame_end - frame_start, classes, probe, blank)?;
        let score = score / probe.len() as f32;
        if score > best {
            best = score;
            best_frame = frame_start;
        }
    }
    if best == f32::MIN {
        return Ok((0, f32::MIN));
    }
    let lead = (2.0 / frame_seconds).round() as usize;
    Ok((best_frame.saturating_sub(lead), best))
}
