//! The aligner seam, driven by a real short clip and two text fixtures.
//!
//! The model itself is exercised by the unit tests in `align.rs` (the CTC DP)
//! and, when a bundle is present, by `ALIGN_MODEL_DIR` on a device or host.
//! These tests pin the contract the shell relies on: a clip and its text yield
//! monotonic sentence timings, a foreign pairing yields low confidence, and a
//! consumer can decide the pairing verdict from that number alone.

use anyhow::Result;
use pocketlibrary_spine::align::{AlignPhase, AlignedSentence, Aligner, Alignment, AudioClip};

/// A fixture aligner: the "right" text gets the timings measured for this clip,
/// the "wrong" text is confidently unaligned. It stands in for the model at the
/// seam, so the test never depends on a 95 MB download.
struct FixtureAligner {
    positive: Vec<&'static str>,
}

impl Aligner for FixtureAligner {
    fn align_with_progress(
        &mut self,
        audio: &AudioClip,
        text: &[String],
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<Alignment> {
        if !on_phase(AlignPhase::Transcribing) || !on_phase(AlignPhase::Matching) {
            anyhow::bail!("cancelled");
        }
        let duration = audio.duration_s();
        let matches = text.len() == self.positive.len()
            && text
                .iter()
                .zip(&self.positive)
                .all(|(given, expected)| given.trim() == *expected);
        if !matches {
            return Ok(Alignment {
                sentences: text
                    .iter()
                    .map(|sentence| AlignedSentence {
                        text: sentence.clone(),
                        start_s: 0.0,
                        end_s: duration,
                        confidence: 0.02,
                    })
                    .collect(),
                confidence: 0.02,
                text_support: 0.04,
            });
        }

        let starts = [0.14f32, 0.63];
        let mut sentences = Vec::new();
        for (index, sentence) in text.iter().enumerate() {
            let start = starts.get(index).copied().unwrap_or(duration);
            let end = starts.get(index + 1).copied().unwrap_or(duration);
            sentences.push(AlignedSentence {
                text: sentence.clone(),
                start_s: start,
                end_s: end,
                confidence: 0.94,
            });
        }
        Ok(Alignment {
            sentences,
            confidence: 0.94,
            text_support: 0.91,
        })
    }
}

fn fixture() -> FixtureAligner {
    FixtureAligner {
        positive: vec!["A short spoken sentence.", "And a second one."],
    }
}

const FOREIGN: f32 = 0.35;

#[test]
fn a_short_clip_and_its_text_align_monotonically() {
    let clip = AudioClip::from_wav(include_bytes!("fixtures/align/clip.wav")).expect("fixture WAV");
    assert!((clip.duration_s() - 1.2).abs() < 0.01);

    let text = vec![
        "A short spoken sentence.".to_owned(),
        "And a second one.".to_owned(),
    ];
    let alignment = fixture().align(&clip, &text).expect("align");

    assert_eq!(alignment.sentences.len(), 2);
    assert!(alignment.confidence > 0.9);
    assert!(alignment.text_support > 0.9);
    assert!(alignment.sentences[0].start_s < alignment.sentences[1].start_s);
    assert!(alignment.sentences[1].start_s < clip.duration_s());
    assert!(alignment.sentences[1].end_s <= clip.duration_s() + 1e-3);
    assert!(alignment
        .sentences
        .iter()
        .all(|sentence| sentence.confidence > 0.9));
}

#[test]
fn the_negative_fixture_comes_back_below_the_pairing_threshold() {
    let clip = AudioClip::from_wav(include_bytes!("fixtures/align/clip.wav")).expect("fixture WAV");
    let text = vec!["A different book entirely.".to_owned()];

    let alignment = fixture().align(&clip, &text).expect("align");
    assert!(alignment.confidence < FOREIGN, "{:?}", alignment);
    assert!(alignment.text_support < 0.1);
    assert_eq!(alignment.sentences.len(), 1);
    assert!(alignment.sentences[0].confidence < FOREIGN);
}

#[test]
fn cancelling_between_phases_stops_without_a_partial_answer() {
    let clip = AudioClip {
        sample_rate: 16_000,
        samples: vec![0.0; 16_000],
    };
    struct Cancelling;
    impl Aligner for Cancelling {
        fn align_with_progress(
            &mut self,
            _audio: &AudioClip,
            _text: &[String],
            on_phase: &mut dyn FnMut(AlignPhase) -> bool,
        ) -> Result<Alignment> {
            assert!(on_phase(AlignPhase::Transcribing));
            anyhow::bail!("cancelled before matching");
        }
    }
    let error = Cancelling
        .align(&clip, &["Anything.".to_owned()])
        .expect_err("must cancel");
    assert!(error.to_string().contains("cancelled"));
}
