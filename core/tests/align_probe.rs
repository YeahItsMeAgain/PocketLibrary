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
//! `PAIRING_PROBE_MS`). `ALIGN_PROBE_STEP_MS` sets how far consecutive windows
//! advance (default `ALIGN_WINDOW_MS`; half of it reproduces a 50 % overlap).
//! The report is, in order: container properties, the decoded duration, the
//! greedy transcript, the proportional text estimate, the probe's own numbers
//! and verdict, and finally where the transcript's words actually sit in the
//! EPUB — so a wrong estimate can be told apart from a wrong transcript, a
//! wrong decode or a genuinely wrong pair.
//!
//! With `ALIGN_PROBE_ALIGN`, `ALIGN_PROBE_WINDOWS` runs consecutive windows and
//! refines the anchor through the same core rule the shell uses.
//! `ALIGN_PROBE_FIRST_WINDOW`, `ALIGN_PROBE_ANCHOR` and `ALIGN_PROBE_REFINE=0`
//! isolate or pin one window, so the anchor's effect can be told from the
//! matcher's; `ALIGN_PROBE_PLAYHEAD_MS` reproduces a lead-shifted window from a
//! phone log; `ALIGN_PROBE_RESIDUALS` prints the residual quartiles the rule
//! sees, `ALIGN_PROBE_RUNS` prints every contiguous confident run and the
//! longest one the artifact keeps, and `ALIGN_PROBE_SENTENCES` prints every
//! sentence's placement and confidence so a stretched or skipped span can be
//! read directly.

use std::collections::HashMap;

use pocketlibrary_core::align::{
    ALIGN_CONFIDENCE_THRESHOLD, ALIGN_PROBE_TEXT_SEARCH, ALIGN_WINDOW_MS, ALIGN_WINDOW_TEXT_MARGIN,
    AlignAnchor, AlignWindow, AlignmentChapterSource, AlignmentSource, AlignmentVerdict,
    AnchorWindow, anchor_residual, probe_text_span, window_at, window_text_span,
};
use pocketlibrary_core::align_text::{BookText, extract_epub, sentence_fraction};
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
    // The same rule the shell uses, so a window here costs what a window costs
    // on the machine this runs on.
    let threads = pocketlibrary_spine::ort_env::encoder_threads();
    let mut aligner = CtcAligner::new(
        &models.join("model.onnx"),
        &models.join("vocab.json"),
        threads,
    )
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
    // still be checked against the user-visible alignment. Slow (ten minutes of
    // audio per window), so it is opt-in. `ALIGN_PROBE_WINDOWS` runs several
    // consecutive windows the way the queue does, refining the anchor after
    // each from the sentences the window placed confidently — the same code
    // path the shell takes, so the numbers are the phone's numbers.
    if std::env::var_os("ALIGN_PROBE_ALIGN").is_some() {
        let windows: usize = std::env::var("ALIGN_PROBE_WINDOWS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1);
        let first_window: usize = std::env::var("ALIGN_PROBE_FIRST_WINDOW")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        // How far each window advances. The shell advances by a whole window;
        // a smaller step runs windows that overlap, which is the only way to
        // ask whether re-covering a tail repairs Follow's boundary gap.
        let step_override: Option<i64> = std::env::var("ALIGN_PROBE_STEP_MS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .filter(|step| *step > 0);
        let refine = std::env::var("ALIGN_PROBE_REFINE").map_or(true, |value| value != "0");
        // A phone log can show a window at a lead-shifted start instead of the
        // unit's exact start. Pinning the playhead reproduces that window so
        // two overlapping entries can be compared sentence by sentence.
        let playhead_override: Option<i64> = std::env::var("ALIGN_PROBE_PLAYHEAD_MS")
            .ok()
            .and_then(|value| value.trim().parse().ok());
        let identity = AnchorWindow {
            unit_index: unit.index,
            unit_start_ms: unit.start_ms,
            unit_duration_ms: unit.duration_ms,
            total_ms,
        };
        let mut anchor = probe.text_offset.map(|offset| AlignAnchor {
            unit_index: unit.index,
            unit_start_ms: unit.start_ms,
            text_fraction: sentence_fraction(&probe_text, offset, fraction_start, fraction_end),
            support: probe.matched_tokens,
            confirmed: false,
        });
        // Measurement knob: run the windows from a given anchor (or pin it with
        // ALIGN_PROBE_REFINE=0) so the anchor's effect can be told apart from
        // the matcher's.
        if let Ok(value) = std::env::var("ALIGN_PROBE_ANCHOR")
            && let (Ok(fraction), Some(current)) = (value.trim().parse::<f64>(), anchor.as_mut())
        {
            current.text_fraction = fraction;
        }
        let mut previous: Option<Boundary> = None;
        let total = std::time::Instant::now();
        for index in first_window..first_window + windows {
            let playhead = if index == first_window {
                playhead_override.unwrap_or(unit.start_ms + index as i64 * ALIGN_WINDOW_MS)
            } else {
                unit.start_ms + index as i64 * ALIGN_WINDOW_MS
            };
            // An explicit step starts the window at that offset, without the
            // playhead's lead, so a 50 % overlap is really 50 %.
            let window = match step_override {
                Some(step) => {
                    let start = unit.start_ms + index as i64 * step;
                    let end = start
                        .saturating_add(ALIGN_WINDOW_MS)
                        .min(unit.start_ms.saturating_add(unit.duration_ms));
                    AlignWindow {
                        start_ms: start,
                        duration_ms: end.saturating_sub(start),
                    }
                }
                None => window_at(unit.start_ms, unit.duration_ms, playhead, ALIGN_WINDOW_MS),
            };
            if window.start_ms >= unit.start_ms + unit.duration_ms {
                break;
            }
            let (audio_start, audio_ms) =
                source(&mp3_path, total_ms).decode_span(&unit, Some(window));
            let window_audio = decode_path(std::path::Path::new(&mp3_path), audio_start, audio_ms)
                .expect("decode window");
            let (from, to) = window_text_span(
                unit.index,
                unit.start_ms,
                unit.duration_ms,
                total_ms,
                window,
                ALIGN_WINDOW_TEXT_MARGIN,
                anchor.as_ref(),
            );
            let slice = book.chapter_slice(from, to);
            println!(
                "\n=== window {} ({} min) ===\n\
                 audio {}..{} ms ({:.1} s), text {from:.5}..{to:.5} of the book, \
                 {} sentences, anchor {}",
                index + 1,
                window.duration_ms / 60_000,
                window.start_ms,
                window.end_ms(),
                window_audio.duration_s(),
                slice.len(),
                anchor.map_or_else(
                    || "none".to_owned(),
                    |anchor| format!("{:.5} (support {})", anchor.text_fraction, anchor.support)
                )
            );
            println!(
                "  first sentence in slice: {:?}",
                slice
                    .first()
                    .map(|sentence| sentence.chars().take(70).collect::<String>())
            );
            let started = std::time::Instant::now();
            let alignment = match aligner.align_with_progress(&window_audio, slice, &mut |_| true) {
                Ok(alignment) => alignment,
                Err(error) => {
                    println!(
                        "  FAILED after {:.1} s: {error}",
                        started.elapsed().as_secs_f32()
                    );
                    break;
                }
            };
            let kept: Vec<(usize, &pocketlibrary_spine::align::AlignedSentence)> = alignment
                .sentences
                .iter()
                .enumerate()
                .filter(|(_, sentence)| {
                    sentence.confidence >= ALIGN_CONFIDENCE_THRESHOLD
                        && sentence.end_s > 0.0
                        && sentence.end_s > sentence.start_s
                        && sentence.start_s < window_audio.duration_s()
                })
                .collect();
            let placed: Vec<f32> = alignment
                .sentences
                .iter()
                .filter(|sentence| sentence.confidence > 0.05)
                .map(|sentence| sentence.start_s)
                .collect();
            println!(
                "  confidence {:.3}, {}/{} sentences confident, {:.1} s of model work",
                alignment.confidence,
                kept.len(),
                alignment.sentences.len(),
                started.elapsed().as_secs_f32()
            );
            if let (Some(first), Some(last)) = (placed.first(), placed.last()) {
                println!(
                    "  text support {:.3}, placed {} sentences from {:.0} s to {:.0} s of the audio",
                    alignment.text_support,
                    placed.len(),
                    first,
                    last
                );
            }
            // The kept set is every confident sentence; the runs below show
            // where the irregular ones sit. The entry line is the span Follow
            // receives, measured from the first and last kept sentence.
            let slice_start = slice_offset(&book, slice);
            if let (Some((first_index, first)), Some((last_index, last))) =
                (kept.first(), kept.last())
            {
                let first_ms = window.start_ms + (first.start_s * 1000.0).round() as i64;
                let last_ms = window.start_ms + (last.end_s * 1000.0).round() as i64;
                println!(
                    "  confident (all): {} sentence(s) slice #{first_index}..#{last_index} \
                     (book #{}..#{}), first [{first_ms}..] at {:.2} s (text {:.5}), \
                     last [..{last_ms}] at {:.2}..{:.2} s (text {:.5})",
                    kept.len(),
                    slice_start + first_index,
                    slice_start + last_index,
                    first.start_s,
                    sentence_fraction(slice, *first_index, from, to),
                    last.start_s,
                    last.end_s,
                    sentence_fraction(slice, *last_index, from, to),
                );
            }
            if std::env::var_os("ALIGN_PROBE_RUNS").is_some() {
                let runs = confident_runs(&alignment.sentences, window_audio.duration_s());
                let parts: Vec<String> = runs
                    .iter()
                    .map(|(start, len)| {
                        let first = &alignment.sentences[*start];
                        let last = &alignment.sentences[start + len - 1];
                        format!(
                            "#{start}..#{}({len}) {:.0}..{:.0}s",
                            start + len - 1,
                            first.start_s,
                            last.end_s
                        )
                    })
                    .collect();
                println!("  confident runs: {}", parts.join(", "));
            }
            if std::env::var_os("ALIGN_PROBE_SENTENCES").is_some() {
                for (index, sentence) in alignment.sentences.iter().enumerate() {
                    println!(
                        "    #{index:>3} {:>7.2}..{:<7.2} conf {:.3} {}",
                        sentence.start_s,
                        sentence.end_s,
                        sentence.confidence,
                        sentence.text.chars().take(64).collect::<String>()
                    );
                }
            }
            // What the artifact will actually hold: every confident, in-window
            // sentence (`spine::align::kept_window_sentences`), not only the longest
            // contiguous run. Follow reads the kept set's first and last
            // sentence bounds, so the uncovered audio and the boundary between
            // two windows are measured from here.
            if let (Some((first_index, first)), Some((last_index, last))) =
                (kept.first(), kept.last())
            {
                let book_first = slice_start + first_index;
                let book_last = slice_start + last_index;
                let first_ms = window.start_ms + (first.start_s * 1000.0).round() as i64;
                let last_ms = window.start_ms + (last.end_s * 1000.0).round() as i64;
                let text_first = sentence_fraction(slice, *first_index, from, to);
                let text_last = sentence_fraction(slice, *last_index, from, to);
                let text_last_end = if last_index + 1 < slice.len() {
                    sentence_fraction(slice, last_index + 1, from, to)
                } else {
                    to
                };
                let entry_confidence = kept
                    .iter()
                    .map(|(_, sentence)| sentence.confidence)
                    .sum::<f32>()
                    / kept.len() as f32;
                println!(
                    "  entry: {} sentence(s) slice #{first_index}..#{last_index} (book #{book_first}..#{book_last}), \
                     first [{first_ms}..{} ms] at {:.2} s (text {text_first:.5}), \
                     last [{}..{last_ms} ms] at {:.2}..{:.2} s (text {text_last:.5}..{text_last_end:.5}), \
                     mean confidence {entry_confidence:.3}",
                    kept.len(),
                    first_ms + ((first.end_s - first.start_s) * 1000.0).round() as i64,
                    first.start_s,
                    window.start_ms + (last.start_s * 1000.0).round() as i64,
                    last.start_s,
                    last.end_s,
                );
                let lead_s = first.start_s.max(0.0);
                let tail_s = (window_audio.duration_s() - last.end_s).max(0.0);
                println!(
                    "  uncovered audio: lead {lead_s:.1} s of {} s before the first entry sentence, \
                     tail {tail_s:.1} s after the last",
                    window_audio.duration_s()
                );
                if let Some(previous) = previous {
                    let gap_ms = first_ms - previous.last_end_ms;
                    let between = book_first as i64 - previous.last_book as i64 - 1;
                    // `aligned_at` is true from `first - 1 s` to `last`; the
                    // dead zone is the stretch neither window can light.
                    let dead_ms = gap_ms - 1_000;
                    println!(
                        "  boundary: previous last ends {} ms (book #{}) -> this first starts \
                         {first_ms} ms (book #{book_first}); gap {:.1} s / {} sentence(s), \
                         Follow dead zone {:.1} s (positive means no window may follow)",
                        previous.last_end_ms,
                        previous.last_book,
                        gap_ms as f64 / 1000.0,
                        between,
                        dead_ms as f64 / 1000.0,
                    );
                }
                previous = Some(Boundary {
                    last_end_ms: last_ms,
                    last_book: book_last,
                });
            }
            let applied = anchor.map_or(0.0, |anchor| anchor.shift(identity));
            let residuals: Vec<f64> = kept
                .iter()
                .map(|(position, sentence)| {
                    let text = sentence_fraction(slice, *position, from, to);
                    let heard_ms = window.start_ms + (sentence.start_s * 1000.0).round() as i64;
                    // The same rule as `align_service::refine_anchor`: the
                    // residual against the mapping the slice was given.
                    anchor_residual(text, heard_ms, unit.start_ms, unit.duration_ms, applied)
                })
                .collect();
            if std::env::var_os("ALIGN_PROBE_RESIDUALS").is_some() && !residuals.is_empty() {
                let mut sorted = residuals.clone();
                sorted.sort_by(|left, right| {
                    left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal)
                });
                let at = |share: f64| sorted[((sorted.len() - 1) as f64 * share).round() as usize];
                println!(
                    "  residual min {:+.5} p25 {:+.5} p50 {:+.5} p75 {:+.5} max {:+.5} \
                     (applied {applied:+.5})",
                    sorted[0],
                    at(0.25),
                    at(0.5),
                    at(0.75),
                    *sorted.last().expect("non-empty"),
                );
            }
            if let Some(current) = anchor.filter(|_| refine) {
                if let Some(refined) = current.refined(identity, &residuals, slice.len(), to - from)
                {
                    println!(
                        "  anchor {:.5} -> {:.5} from {} confident sentences (support {:.0}%)",
                        current.text_fraction,
                        refined.text_fraction,
                        refined.support,
                        100.0 * refined.support as f64 / slice.len().max(1) as f64
                    );
                    anchor = Some(refined);
                } else {
                    println!(
                        "  anchor {:.5} held: {} of {} sentences is not enough support",
                        current.text_fraction,
                        kept.len(),
                        slice.len()
                    );
                }
            }
            let _ = &kept;
        }
        println!(
            "\n=== {windows} window(s) in {:.1} s ===\n",
            total.elapsed().as_secs_f32()
        );
    }
}

/// The tail of a completed window's entry, for the next window's boundary.
struct Boundary {
    last_end_ms: i64,
    last_book: usize,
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

/// Where the slice starts in the book's sentence list.
///
/// `chapter_slice` returns a subslice of `book.sentences`, so the first
/// element's address identifies its global index without re-deriving the
/// character arithmetic.
fn slice_offset(book: &BookText, slice: &[String]) -> usize {
    let Some(first) = slice.first() else {
        return 0;
    };
    book.sentences
        .iter()
        .position(|sentence| std::ptr::eq(sentence, first))
        .unwrap_or(0)
}

/// Every contiguous run of confident, in-window sentences, in order.
fn confident_runs(
    sentences: &[pocketlibrary_spine::align::AlignedSentence],
    window_seconds: f32,
) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut run_start = 0usize;
    let mut run_len = 0usize;
    for (index, sentence) in sentences.iter().enumerate() {
        let matched = sentence.confidence >= ALIGN_CONFIDENCE_THRESHOLD
            && sentence.end_s > sentence.start_s
            && sentence.start_s < window_seconds;
        if matched {
            if run_len == 0 {
                run_start = index;
            }
            run_len += 1;
        } else if run_len > 0 {
            runs.push((run_start, run_len));
            run_len = 0;
        }
    }
    if run_len > 0 {
        runs.push((run_start, run_len));
    }
    runs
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
