//! The pairing probe: does the greedy transcript belong to this text?
//!
//! The forced aligner must place every book character somewhere, so it stays
//! confident on the wrong book. This probe lets the same acoustic model speak
//! for itself: decode the opening greedily, then measure how much of what it
//! heard the text accounts for, in order, in the best-fitting text window.
//!
//! It is the gate from ADR 0009. Separated from `align.rs` because the token
//! comparison is plain string work with its own failure modes, and because the
//! main aligner file is already at its size budget.

use anyhow::{bail, Result};

use crate::align::{AlignPhase, AudioClip, Cancelled, CtcAligner};

/// A transcript comparison over the narration's opening, without timings.
#[derive(Clone, Debug, PartialEq)]
pub struct PairingProbe {
    /// Matched heard tokens divided by the heard tokens in the probed span.
    ///
    /// The denominator is what the narrator said, not what the text estimate
    /// contains: a right pair whose text begins before or after the narration
    /// must not be punished for the words it did not read.
    pub confidence: f32,
    pub matched_tokens: usize,
    pub heard_tokens: usize,
    /// The sentence in `text` where the matched window starts.
    ///
    /// A right pair's opening words sit somewhere in the caller's search region;
    /// this is where. The shell turns it into a fraction of the book and keeps
    /// it with the verdict, so a window's text can be chosen from where the
    /// narration measurably is rather than from the proportional estimate.
    /// `None` when nothing matched: a pair with no words in common has no
    /// opening to point at.
    pub text_offset: Option<usize>,
}

/// How much of the narration's opening the pairing probe listens to.
///
/// One minute was too little evidence: an announcement or an intro can fill it,
/// and a low score makes the pair a terminal mismatch. The shell decodes a clip
/// of this length; both sides read this constant so they cannot drift apart.
pub const PROBE_MS: i64 = 180_000;
pub const PROBE_SECONDS: f32 = PROBE_MS as f32 / 1000.0;

impl CtcAligner {
    /// Transcribe the opening `limit_s` seconds greedily, as normalised words.
    ///
    /// The harness and the pairing probe use the same decode: a human can read
    /// this transcript and say whether the model heard the recording.
    pub fn transcribe(
        &mut self,
        audio: &AudioClip,
        limit_s: f32,
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<Vec<String>> {
        Ok(self.greedy_opening(audio, limit_s, on_phase)?.0)
    }

    fn greedy_opening(
        &mut self,
        audio: &AudioClip,
        limit_s: f32,
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<(Vec<String>, f32)> {
        let audio = audio.at_16k();
        let duration = audio.duration_s();
        if duration < 8.0 {
            bail!("the narration is too short to probe");
        }
        if !on_phase(AlignPhase::Transcribing) {
            return Err(anyhow::Error::new(Cancelled));
        }
        let (log_probs, frames, classes) =
            self.encode(&audio.samples, &mut || !on_phase(AlignPhase::Transcribing))?;
        let probed_seconds = duration.min(limit_s);
        let probe_frames = ((probed_seconds / duration) * frames as f32)
            .ceil()
            .max(1.0) as usize;
        let probe_frames = probe_frames.min(frames);
        let transcript = greedy_transcript(
            &log_probs[..probe_frames * classes],
            probe_frames,
            classes,
            &self.labels,
            self.blank as usize,
        );
        Ok((transcript, probed_seconds))
    }

    /// Transcribe the opening and ask how much of it the text accounts for.
    ///
    /// `text` is a *search region*, not a sentence count: the caller widens the
    /// proportional estimate because a title page, praise pages or a foreword
    /// push the narrated words later than the estimate says. The probe then
    /// finds the text window, about as long as what it heard, that accounts for
    /// the most heard words in order. The confidence divides by the *heard*
    /// words: a right pair with front matter still scores high, whereas dividing
    /// by the estimate's words condemned it for words the narrator never read.
    pub fn probe_pairing(
        &mut self,
        audio: &AudioClip,
        text: &[String],
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<PairingProbe> {
        if text.is_empty() {
            bail!("the narration is too short to probe");
        }
        let (transcript, _) = self.greedy_opening(audio, PROBE_SECONDS, on_phase)?;
        let heard = transcript.len();
        let book_words: Vec<String> = text
            .iter()
            .flat_map(|sentence| tokenise_words(sentence))
            .collect();
        if book_words.is_empty() || heard == 0 {
            return Ok(PairingProbe {
                confidence: 0.0,
                matched_tokens: 0,
                heard_tokens: heard,
                text_offset: None,
            });
        }
        let (matched, word_start) = best_window(&book_words, &transcript);
        Ok(PairingProbe {
            confidence: matched as f32 / heard as f32,
            matched_tokens: matched,
            heard_tokens: heard,
            text_offset: (matched > 0).then(|| sentence_at_word(text, word_start)),
        })
    }
}

/// The most transcript tokens any text window of about the transcript's own
/// length accounts for, in order.
///
/// The window is fixed at the heard length so a wider search region cannot
/// raise the score by offering more words; only a genuinely better location
/// can. Candidates step by a twentieth of a window, so a true start is never
/// missed by more than that, and the step grows for a large region to bound
/// the work at about a thousand LCS passes.
/// The same search, reporting where the best window starts as well.
fn best_window(book_words: &[String], transcript: &[String]) -> (usize, usize) {
    let heard = transcript.len();
    if book_words.is_empty() || heard == 0 {
        return (0, 0);
    }
    let width = heard.min(book_words.len());
    let overlap = (width / 20).max(1);
    let step = overlap.max(book_words.len() / 1024);
    let mut best = 0usize;
    let mut best_start = 0usize;
    let mut start = 0usize;
    loop {
        let end = (start + width).min(book_words.len());
        let matched = longest_common_tokens(&book_words[start..end], transcript);
        if matched > best {
            best = matched;
            best_start = start;
        }
        if best == width {
            break;
        }
        if start + width >= book_words.len() {
            break;
        }
        start += step;
    }
    // The last window may end exactly at the book's end; a stride that skips
    // it would leave the final words of a short region unsearched.
    let last = book_words.len().saturating_sub(width);
    let matched = longest_common_tokens(&book_words[last..last + width], transcript);
    if matched > best {
        best = matched;
        best_start = last;
    }
    (best, best_start)
}

/// Which sentence of `text` holds the word at `word_index`.
///
/// The search works in words and the caller indexes sentences, so the two are
/// counted with the same tokeniser in the same order.
fn sentence_at_word(text: &[String], word_index: usize) -> usize {
    let mut seen = 0usize;
    for (index, sentence) in text.iter().enumerate() {
        seen += tokenise_words(sentence).len();
        if seen > word_index {
            return index;
        }
    }
    text.len().saturating_sub(1)
}

/// Greedy CTC decode into normalised words.
fn greedy_transcript(
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    labels: &[char],
    blank: usize,
) -> Vec<String> {
    let mut raw = String::new();
    let mut previous = usize::MAX;
    for frame in 0..frames {
        let row = &log_probs[frame * classes..(frame + 1) * classes];
        let mut best = 0usize;
        for (index, value) in row.iter().enumerate() {
            if *value > row[best] {
                best = index;
            }
        }
        if best == blank || best == previous {
            previous = best;
            continue;
        }
        previous = best;
        if let Some(character) = labels.get(best) {
            if *character == '|' || character.is_whitespace() {
                raw.push(' ');
            } else {
                raw.push(*character);
            }
        }
    }
    tokenise_words(&raw)
}

/// Lowercase ASCII words, matching the bench's book-token normalisation.
fn tokenise_words(text: &str) -> Vec<String> {
    let text = text.replace('\u{2019}', "'");
    text.split(|character: char| !character.is_ascii_alphanumeric() && character != '\'')
        .filter_map(|word| {
            let normalised: String = word
                .chars()
                .filter(|character| character.is_ascii_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect();
            (!normalised.is_empty()).then_some(normalised)
        })
        .collect()
}

/// Longest common subsequence length over two short token lists.
fn longest_common_tokens(book: &[String], transcript: &[String]) -> usize {
    if book.is_empty() || transcript.is_empty() {
        return 0;
    }
    let mut previous = vec![0usize; transcript.len() + 1];
    let mut current = vec![0usize; transcript.len() + 1];
    for word in book {
        for (index, heard) in transcript.iter().enumerate() {
            current[index + 1] = if word == heard {
                previous[index] + 1
            } else {
                previous[index + 1].max(current[index])
            };
        }
        std::mem::swap(&mut previous, &mut current);
        current.fill(0);
    }
    previous[transcript.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_finds_the_heard_words_after_unread_front_matter() {
        let heard = tokenise_words(
            "Everyone my age remembers where they were and what they were doing when they first \
             heard about the contest.",
        );
        let mut region = tokenise_words("Praise for the novel. Copyright page. Dedication.");
        region.extend(heard.clone());
        region.extend(tokenise_words(
            "More text afterwards that the narrator has not reached yet.",
        ));
        assert_eq!(
            best_window(&region, &heard).0,
            heard.len(),
            "the search must step past the front matter the narrator skipped"
        );
        // And the words it points at are the heard ones, not the praise page:
        // an anchor taken from here starts the Book where the voice does.
        let (_, word_start) = best_window(&region, &heard);
        assert_eq!(
            word_start,
            tokenise_words("Praise for the novel. Copyright page. Dedication.").len(),
            "the anchor must sit where the narrator starts, not at the front matter"
        );
    }

    #[test]
    fn the_anchor_is_the_first_sentence_of_the_matched_words() {
        let text = vec![
            "Praise for the novel.".to_owned(),
            "Copyright page.".to_owned(),
            "Everyone my age remembers where they were.".to_owned(),
            "You know what that is?".to_owned(),
        ];
        let heard =
            tokenise_words("Everyone my age remembers where they were. You know what that is?");
        let (_, word_start) = best_window(&tokenise_words(&text.join(" ")), &heard);
        assert_eq!(sentence_at_word(&text, word_start), 2);
    }

    #[test]
    fn a_foreign_book_does_not_cover_the_heard_words() {
        let heard = tokenise_words(
            "Everyone my age remembers where they were and what they were doing when they first \
             heard about the contest.",
        );
        let foreign = tokenise_words(
            "It is a truth universally acknowledged that a single man in possession of a good \
             fortune must be in want of a wife.",
        );
        assert!(
            best_window(&foreign, &heard).0 * 2 < heard.len(),
            "a different novel must stay well below the pairing threshold"
        );
    }

    #[test]
    fn a_greedy_transcript_separates_the_right_book_from_a_foreign_one() {
        // Labels 1..=3 spell A, B, C; 4 is the word separator; 0 is blank.
        let labels = ['\0', 'A', 'B', 'C', '|'];
        let classes = labels.len();
        // Frames for "A B C": A, blank, separator, B, blank, separator, C.
        let mut logits = vec![0.0f32; 7 * classes];
        for (frame, label) in [(0, 1usize), (1, 0), (2, 4), (3, 2), (4, 0), (5, 4), (6, 3)] {
            logits[frame * classes + label] = 12.0;
        }
        let mut log_probs = vec![0.0f32; logits.len()];
        for frame in 0..7 {
            let max = logits[frame * classes..(frame + 1) * classes]
                .iter()
                .copied()
                .fold(f32::MIN, f32::max);
            let sum: f32 = logits[frame * classes..(frame + 1) * classes]
                .iter()
                .map(|value| (value - max).exp())
                .sum();
            let log_sum = max + sum.ln();
            for class in 0..classes {
                log_probs[frame * classes + class] = logits[frame * classes + class] - log_sum;
            }
        }

        let transcript = greedy_transcript(&log_probs, 7, classes, &labels, 0);
        assert_eq!(transcript, vec!["a", "b", "c"]);
        assert_eq!(
            longest_common_tokens(&tokenise_words("A B C."), &transcript),
            3
        );
        assert_eq!(
            longest_common_tokens(&tokenise_words("An unrelated story entirely."), &transcript),
            0
        );
    }

    #[test]
    fn word_tokens_drop_punctuation_and_case() {
        assert_eq!(
            tokenise_words("\u{201c}The lamp\u{2019}s light, before rain!\u{201d}"),
            vec!["the", "lamps", "light", "before", "rain"]
        );
    }
}
