//! Reproduce the pairing probe on a real Book, end to end.
//!
//! Ignored by default because it needs the vendored 95 MB model and a real
//! EPUB/MP3 pair. Run it on any Book to see what the phone would decide:
//!
//! ```text
//! ALIGN_MODELS_DIR=/tmp/align-models \
//! ORT_DYLIB_PATH=/path/to/libonnxruntime.so \
//! ALIGN_PROBE_EPUB="/home/mark/tmp/Author/Title/Title.epub" \
//! ALIGN_PROBE_MP3="/home/mark/tmp/Author/Title/Title.mp3" \
//!   cargo test -p pocketlibrary_core --test align_probe -- --ignored --nocapture
//! ```
//!
//! `ALIGN_PROBE_SECONDS` sets the probed span (default 180, the shell's
//! `PAIRING_PROBE_MS`). The report is, in order: container properties, the
//! decoded duration, the greedy transcript, the proportional text estimate,
//! the probe's own numbers and verdict, and finally where the transcript's
//! words actually sit in the EPUB — so a wrong estimate can be told apart
//! from a wrong transcript, a wrong decode or a genuinely wrong pair.

use std::collections::HashMap;

use pocketlibrary_core::align::{
    ALIGN_CONFIDENCE_THRESHOLD, ALIGN_PROBE_TEXT_SEARCH, ALIGN_WINDOW_MS, ALIGN_WINDOW_TEXT_MARGIN,
    AlignmentChapterSource, AlignmentSource, AlignmentVerdict, probe_text_span, text_window,
    window_at,
};
use pocketlibrary_core::align_text::{BookText, extract_epub};
use pocketlibrary_spine::align::{Aligner, CtcAligner};
use pocketlibrary_spine::audio::{decode_path, describe_path};

const DEFAULT_SECONDS: i64 = 180;

#[test]
#[ignore = "needs ALIGN_PROBE_EPUB, ALIGN_PROBE_MP3 and ALIGN_MODELS_DIR"]
fn a_real_book_reaches_a_verdict() {
    let Ok(epub_path) = std::env::var("ALIGN_PROBE_EPUB") else {
        eprintln!("set ALIGN_PROBE_EPUB and ALIGN_PROBE_MP3; skipping");
        return;
    };
    let mp3_path = std::env::var("ALIGN_PROBE_MP3").expect("ALIGN_PROBE_MP3");
    let models = std::path::PathBuf::from(
        std::env::var("ALIGN_MODELS_DIR").expect("ALIGN_MODELS_DIR holds model.onnx"),
    );
    let seconds: i64 = std::env::var("ALIGN_PROBE_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_SECONDS);

    println!("\n=== files ===");
    for path in [&epub_path, &mp3_path] {
        let bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        println!("{path}\n  {bytes} bytes");
    }

    println!("\n=== container ===");
    let info = describe_path(std::path::Path::new(&mp3_path)).expect("describe mp3");
    println!("{info:?}");
    let total_ms = info.duration_ms.unwrap_or(0).max(1);

    println!("\n=== decoded opening ===");
    let audio =
        decode_path(std::path::Path::new(&mp3_path), 0, seconds * 1000).expect("decode opening");
    println!(
        "decoded {:.3} s, {} Hz, {} samples, RMS {:.4}",
        audio.duration_s(),
        audio.sample_rate,
        audio.samples.len(),
        rms(&audio.samples)
    );

    let book: BookText =
        extract_epub(&std::fs::read(&epub_path).expect("read epub")).expect("extract epub");
    println!(
        "\n=== text ===\n{} sentences, {} chars",
        book.len(),
        book.sentences
            .iter()
            .map(|s| s.chars().count())
            .sum::<usize>()
    );
    println!("first sentence: {:?}", book.sentences.first());

    // What the shell does for the first window: the proportional opening
    // estimate, widened either side so front matter the narrator skips does
    // not put the real words outside the search region.
    let units = source(&mp3_path, total_ms).units();
    let unit = units.first().expect("one unit").clone();
    let (start_ms, duration_ms) = source(&mp3_path, total_ms).unit_opening(&unit, seconds * 1000);
    let probe_audio = decode_path(std::path::Path::new(&mp3_path), start_ms, duration_ms)
        .expect("decode probe span");
    let (fraction_start, fraction_end) = probe_text_span(
        unit.start_ms,
        total_ms,
        duration_ms,
        ALIGN_PROBE_TEXT_SEARCH,
    );
    let probe_text = book.chapter_slice(fraction_start, fraction_end).to_vec();
    let region_words: usize = probe_text
        .iter()
        .map(|sentence| tokenise(sentence).len())
        .sum();
    println!(
        "\n=== probe search region ===\n{:.5}..{:.5} of the book: {} sentences, {} words",
        fraction_start,
        fraction_end,
        probe_text.len(),
        region_words
    );
    for sentence in probe_text.iter().take(2) {
        println!(
            "  first: {}",
            sentence.chars().take(110).collect::<String>()
        );
    }
    for sentence in probe_text.iter().rev().take(2).rev() {
        println!(
            "  last:  {}",
            sentence.chars().take(110).collect::<String>()
        );
    }

    println!("\n=== model ===");
    let mut aligner = CtcAligner::new(&models.join("model.onnx"), &models.join("vocab.json"), 2)
        .expect("load aligner");
    let transcript = aligner
        .transcribe(&probe_audio, seconds as f32, &mut |_| true)
        .expect("transcribe");
    println!(
        "\n=== greedy transcript ({} words) ===\n{}",
        transcript.len(),
        wrap(&transcript.join(" "), 100)
    );

    let probe = aligner
        .probe_pairing(&probe_audio, &probe_text, &mut |_| true)
        .expect("probe");
    let verdict = if probe.confidence >= ALIGN_CONFIDENCE_THRESHOLD {
        AlignmentVerdict::Matched
    } else {
        AlignmentVerdict::Mismatch
    };
    println!(
        "\n=== probe ===\nconfidence {:.3} (threshold {:.3}), matched {}/{}, verdict {}",
        probe.confidence,
        ALIGN_CONFIDENCE_THRESHOLD,
        probe.matched_tokens,
        probe.heard_tokens,
        verdict.as_str()
    );

    println!("\n=== where the transcript's words sit in the EPUB ===");
    for candidate in search_book(&book, &transcript, 5) {
        let words = candidate.words;
        let matched = bag_overlap(&candidate.window, &transcript);
        println!(
            "  sentence {:>6} ({:>6.2}% of the book, first words {:?}) covers {}/{} heard words",
            candidate.sentence,
            100.0 * candidate.sentence as f64 / book.len().max(1) as f64,
            book.sentences[candidate.sentence]
                .chars()
                .take(70)
                .collect::<String>(),
            matched,
            words
        );
    }
    assert!(!transcript.is_empty(), "the model must hear something");

    // Optional: run the stage after the probe, so a verdict that passes can
    // still be checked against the user-visible alignment. Slow (a ten-minute
    // window), so it is opt-in.
    if std::env::var_os("ALIGN_PROBE_ALIGN").is_some() {
        let window = window_at(
            unit.start_ms,
            unit.duration_ms,
            unit.start_ms,
            ALIGN_WINDOW_MS,
        );
        let (audio_start, audio_ms) = source(&mp3_path, total_ms).decode_span(&unit, Some(window));
        let window_audio = decode_path(std::path::Path::new(&mp3_path), audio_start, audio_ms)
            .expect("decode window");
        let (from, to) = text_window(
            unit.start_ms,
            unit.duration_ms,
            window,
            ALIGN_WINDOW_TEXT_MARGIN,
        );
        let slice = book.chapter_slice(from, to).to_vec();
        let started = std::time::Instant::now();
        let alignment = match aligner.align_with_progress(&window_audio, &slice, &mut |_| true) {
            Ok(alignment) => alignment,
            Err(error) => {
                println!(
                    "\n=== alignment of the first {} min window ===\n\
                     decoded {:.1} s, text {} chars, FAILED after {:.1} s: {error}",
                    window.duration_ms / 60_000,
                    window_audio.duration_s(),
                    slice
                        .iter()
                        .map(|sentence| sentence.chars().count())
                        .sum::<usize>(),
                    started.elapsed().as_secs_f32()
                );
                return;
            }
        };
        let kept = alignment
            .sentences
            .iter()
            .filter(|sentence| {
                sentence.confidence >= ALIGN_CONFIDENCE_THRESHOLD
                    && sentence.end_s > sentence.start_s
                    && sentence.start_s < window_audio.duration_s()
            })
            .count();
        println!(
            "\n=== alignment of the first {} min window ===\n\
             decoded {:.1} s, text {} sentences, confidence {:.3}, \
             {}/{} sentences confident, {:.1} s of model work",
            window.duration_ms / 60_000,
            window_audio.duration_s(),
            slice.len(),
            alignment.confidence,
            kept,
            alignment.sentences.len(),
            started.elapsed().as_secs_f32()
        );
    }
}

fn source(path: &str, duration_ms: i64) -> AlignmentSource {
    AlignmentSource {
        book_id: 1,
        identity: "probe".to_owned(),
        shape: "mp3-set".to_owned(),
        path: path.to_owned(),
        duration_ms: Some(duration_ms),
        chapters: vec![AlignmentChapterSource {
            index: 0,
            title: "Book".to_owned(),
            path: path.to_owned(),
            start_ms: 0,
            duration_ms,
        }],
    }
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|value| value * value).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

fn wrap(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut column = 0usize;
    for word in text.split_whitespace() {
        if column + word.len() + 1 > width {
            out.push('\n');
            column = 0;
        } else if column > 0 {
            out.push(' ');
            column += 1;
        }
        out.push_str(word);
        column += word.len();
    }
    out
}

/// One place in the book whose words overlap the transcript.
struct Candidate {
    sentence: usize,
    window: Vec<String>,
    words: usize,
}

/// Find the sentence windows in the book that best cover the transcript's
/// vocabulary. This is a diagnostic, not the verdict: it answers "if the text
/// estimate were right, would these words be here?".
fn search_book(book: &BookText, transcript: &[String], top: usize) -> Vec<Candidate> {
    if transcript.is_empty() || book.sentences.is_empty() {
        return Vec::new();
    }
    let words_per_sentence: Vec<Vec<String>> = book
        .sentences
        .iter()
        .map(|sentence| tokenise(sentence))
        .collect();
    let heard: HashMap<&str, usize> = {
        let mut counts = HashMap::new();
        for word in transcript {
            *counts.entry(word.as_str()).or_insert(0) += 1;
        }
        counts
    };
    let width = transcript.len().clamp(20, 2000);
    // Prefix counts per distinct heard word, so a sliding bag is O(names).
    let names: Vec<&str> = heard.keys().copied().collect();
    let index: HashMap<&str, usize> = names.iter().enumerate().map(|(i, w)| (*w, i)).collect();
    let mut prefix = vec![0usize; (words_per_sentence.len() + 1) * names.len()];
    for (sentence, words) in words_per_sentence.iter().enumerate() {
        let row = sentence * names.len();
        let next = (sentence + 1) * names.len();
        for slot in 0..names.len() {
            prefix[next + slot] = prefix[row + slot];
        }
        for word in words {
            if let Some(slot) = index.get(word.as_str()) {
                prefix[next + slot] += 1;
            }
        }
    }
    let word_at = |sentence: usize| -> usize {
        words_per_sentence[..sentence.min(words_per_sentence.len())]
            .iter()
            .map(Vec::len)
            .sum()
    };
    let mut candidates = Vec::new();
    let stride = 4usize;
    for sentence in (0..book.sentences.len()).step_by(stride) {
        let from = word_at(sentence);
        let mut to = sentence;
        while to < book.sentences.len() && word_at(to) < from + width {
            to += 1;
        }
        let cover = heard
            .iter()
            .filter(|(word, _)| {
                let slot = index[**word];
                prefix[to * names.len() + slot] > prefix[sentence * names.len() + slot]
            })
            .count();
        let window: Vec<String> = words_per_sentence[sentence..to]
            .iter()
            .flatten()
            .cloned()
            .collect();
        candidates.push((cover, sentence, window, to));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    candidates
        .into_iter()
        .take(top)
        .map(|(_, sentence, window, _)| Candidate {
            sentence,
            words: window.len(),
            window,
        })
        .collect()
}

fn bag_overlap(window: &[String], transcript: &[String]) -> usize {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for word in window {
        *counts.entry(word.as_str()).or_insert(0) += 1;
    }
    transcript
        .iter()
        .filter(|word| {
            counts
                .get_mut(word.as_str())
                .map(|count| {
                    if *count > 0 {
                        *count -= 1;
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false)
        })
        .count()
}

fn tokenise(text: &str) -> Vec<String> {
    text.replace('\u{2019}', "'")
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '\'')
        .map(|word| {
            word.chars()
                .filter(|character| character.is_ascii_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect()
}
