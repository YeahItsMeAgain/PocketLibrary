//! Host benchmark for the CTC aligner: every stage timed on real narration.
//!
//! It is a `#[cfg(test)]` module rather than an example so it can reach the
//! private encoder and Viterbi pass directly, without widening the `Aligner`
//! seam the shell codes against. Run it on request:
//!
//! ```text
//! ALIGN_MODELS_DIR=/tmp/opencode/align-models \
//! ALIGN_BENCH_AUDIO=/path/to/narration.mp3 \
//! ALIGN_BENCH_TEXT=/path/to/sentences.txt \
//! cargo test --release -p pocketlibrary-spine --lib -- --ignored align_bench --nocapture
//! ```
//!
//! `ALIGN_BENCH_TEXT` is one sentence per line. Optional knobs:
//! `ALIGN_BENCH_START_MS` (default 0), `ALIGN_BENCH_SECONDS` (default 600),
//! `ALIGN_BENCH_PROBE_SECONDS` (default 180) and `ALIGN_BENCH_THREADS`
//! (default `1,2,4,8`).
//!
//! Decoding goes through `crate::audio`, the same code the phone runs, so a
//! stage measured here is the stage the shell pays for.

use std::path::Path;
use std::time::Instant;

use super::*;

/// One decoded PCM window plus how long decoding it took.
struct Decoded {
    clip: AudioClip,
    decode_s: f64,
}

fn env_i64(name: &str, fallback: i64) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(fallback)
}

/// Decode `duration_ms` from `start_ms` with the engine's own decoder.
fn decode(path: &Path, start_ms: i64, duration_ms: i64) -> Result<Decoded> {
    let started = Instant::now();
    let clip = crate::audio::decode_path(path, start_ms, duration_ms)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(Decoded {
        clip,
        decode_s: started.elapsed().as_secs_f64(),
    })
}

fn sentences(path: &Path) -> Result<Vec<String>> {
    let raw = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    // The bench fixtures keep a sentence list as a JSON array; a plain text
    // file with one sentence per line works too.
    if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
        return Ok(list);
    }
    Ok(raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

fn model_paths() -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = std::env::var_os("ALIGN_MODELS_DIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("set ALIGN_MODELS_DIR"))?;
    let model = ["model.onnx", "model_int8.onnx"]
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
        .ok_or_else(|| anyhow::anyhow!("no model.onnx in {}", dir.display()))?;
    Ok((model, dir.join("vocab.json")))
}

/// Seconds per audio second: below 1.0 is faster than realtime.
fn ratio(wall_s: f64, audio_s: f64) -> f64 {
    if audio_s <= 0.0 {
        return f64::NAN;
    }
    wall_s / audio_s
}

fn line(stage: &str, wall_s: f64, audio_s: f64) {
    println!(
        "{stage:<34} {:>9.2} s   {:>9.2} x realtime",
        wall_s,
        ratio(wall_s, audio_s)
    );
}

/// CPU seconds this process has used, which barely moves when the machine is
/// busy with something else. Wall time is what a phone experiences; CPU time is
/// what the work costs, and on a shared host it is the steadier of the two.
fn cpu_seconds() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let after = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // `utime` and `stime` are fields 14 and 15 of the whole line; the command
    // name in parentheses may contain spaces, so they are counted from its end.
    let utime: f64 = fields.get(11)?.parse().ok()?;
    let stime: f64 = fields.get(12)?.parse().ok()?;
    Some((utime + stime) / 100.0)
}

/// Rebuild one session on the XNNPACK execution provider.
///
/// Host measurement only, behind the `bench-xnnpack` feature, because the
/// provider has to be proven on an ARM phone before the app asks for it: a
/// wrong provider name makes session creation fail, which would break
/// alignment rather than slow it down.
#[cfg(feature = "bench-xnnpack")]
fn with_xnnpack(aligner: &mut CtcAligner, model: &Path, threads: usize) -> Result<()> {
    let pool = std::num::NonZeroUsize::new(threads.max(1)).expect("at least one thread");
    let session = Session::builder(crate::ort_env::shared())?
        .with_execution_providers([
            ort::ep::XNNPACK::default()
                .with_intra_op_num_threads(pool)
                .build(),
            // Same CPU fallback the shipped session asks for: XNNPACK takes the
            // nodes it supports, the rest stay on CPU without an arena.
            ort::ep::CPU::default().with_arena_allocator(false).build(),
        ])
        .map_err(|error| anyhow::anyhow!("xnnpack execution provider: {error}"))?
        .with_intra_threads(threads.max(1))
        .map_err(|error| anyhow::anyhow!("ort threads: {error}"))?
        .with_optimization_level(GraphOptimizationLevel::All)
        .map_err(|error| anyhow::anyhow!("ort optimisation: {error}"))?
        .commit_from_file(model)
        .with_context(|| format!("load aligner on xnnpack {}", model.display()))?;
    aligner.session = session;
    Ok(())
}

#[test]
#[ignore = "host benchmark; needs ALIGN_MODELS_DIR and real audio"]
fn align_bench() -> Result<()> {
    let (model, vocab) = model_paths()?;
    let ep = std::env::var("ALIGN_BENCH_EP").unwrap_or_else(|_| "cpu".to_owned());
    let audio_path = std::env::var("ALIGN_BENCH_AUDIO")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_AUDIO"))?;
    let text_path = std::env::var("ALIGN_BENCH_TEXT")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_TEXT"))?;
    let start_ms = env_i64("ALIGN_BENCH_START_MS", 0);
    let seconds = env_i64("ALIGN_BENCH_SECONDS", 600);
    let probe_seconds = env_i64("ALIGN_BENCH_PROBE_SECONDS", 180);
    let threads: Vec<usize> = std::env::var("ALIGN_BENCH_THREADS")
        .unwrap_or_else(|_| "1,2,4,8".to_owned())
        .split(',')
        .filter_map(|value| value.trim().parse().ok())
        .collect();

    println!("\n== aligner benchmark ==");
    println!("model: {}", model.display());
    println!("provider: {ep}");
    println!("audio: {} ms.., {} s", start_ms, seconds);

    let decoded = decode(&audio_path, start_ms, seconds * 1000)?;
    let clip_s = decoded.clip.duration_s() as f64;
    println!(
        "decoded {:.1} s of audio at {} Hz in {:.2} s",
        clip_s, decoded.clip.sample_rate, decoded.decode_s
    );

    let resample_started = Instant::now();
    let audio = decoded.clip.at_16k();
    let resample_s = resample_started.elapsed().as_secs_f64();
    let text = sentences(&text_path)?;
    println!(
        "text: {} sentences, {} characters",
        text.len(),
        text.iter().map(String::len).sum::<usize>()
    );

    println!("\n-- load --");
    let mut loads = Vec::new();
    for &count in &threads {
        let started = Instant::now();
        #[cfg_attr(not(feature = "bench-xnnpack"), allow(unused_mut))]
        let mut aligner = CtcAligner::new(&model, &vocab, count)?;
        if ep == "xnnpack" {
            #[cfg(feature = "bench-xnnpack")]
            with_xnnpack(&mut aligner, &model, count)?;
            #[cfg(not(feature = "bench-xnnpack"))]
            bail!("rebuild with --features bench-xnnpack to measure XNNPACK");
        }
        let elapsed = started.elapsed().as_secs_f64();
        println!("session {count} thread(s) [{ep}] {elapsed:>8.2} s");
        drop(aligner);
        loads.push((count, elapsed));
    }

    println!("\n-- encoder forward, whole window --");
    // One session at a time: five live sessions would be half a gigabyte of
    // weights for no measurement benefit. Rounds interleave the thread counts
    // so a machine that gets busy halfway through does not flatter one setting;
    // the minimum is the least contended run, which is the one closest to the
    // cost of the work itself.
    let rounds = std::env::var("ALIGN_BENCH_ROUNDS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    let mut best_round: Vec<(usize, f64)> =
        threads.iter().map(|count| (*count, f64::MAX)).collect();
    let mut best: Option<(usize, f64, Vec<f32>, usize, usize)> = None;
    for round in 1..=rounds {
        for (index, &count) in threads.iter().enumerate() {
            #[cfg_attr(not(feature = "bench-xnnpack"), allow(unused_mut))]
            let mut aligner = CtcAligner::new(&model, &vocab, count)?;
            if ep == "xnnpack" {
                #[cfg(feature = "bench-xnnpack")]
                with_xnnpack(&mut aligner, &model, count)?;
            }
            let started = Instant::now();
            let cpu_before = cpu_seconds();
            let (log_probs, frames, classes) = aligner.encode(&audio.samples, &mut || false)?;
            let elapsed = started.elapsed().as_secs_f64();
            let cpu = cpu_before
                .zip(cpu_seconds())
                .map(|(before, after)| after - before);
            println!(
                "round {round} encode {count:>2} thread(s) {elapsed:>9.2} s ({} cpu) {:.2} x realtime   {:.1} frames/s",
                match cpu {
                    Some(cpu) => format!("{cpu:.2} s"),
                    None => "cpu ?".to_owned(),
                },
                ratio(elapsed, clip_s),
                frames as f64 / elapsed
            );
            if elapsed < best_round[index].1 {
                best_round[index] = (count, elapsed);
                if best.as_ref().is_none_or(|(_, wall, ..)| elapsed < *wall) {
                    best = Some((count, elapsed, log_probs, frames, classes));
                }
            }
        }
    }
    println!();
    for (count, elapsed) in &best_round {
        println!(
            "best encode {count:>2} thread(s) {elapsed:>9.2} s   {:.2} x realtime",
            ratio(*elapsed, clip_s)
        );
    }

    // The matching pass runs on the frames the encoder just produced, so the
    // two stages are separable. It is single-threaded and does not care which
    // session produced its input.
    let (count, encode_s, log_probs, frames, classes) = best.expect("at least one encoder");
    let load_s = loads
        .iter()
        .find(|(measured, _)| *measured == count)
        .map(|(_, elapsed)| *elapsed)
        .expect("measured session");
    let mut aligner = CtcAligner::new(&model, &vocab, count)?;
    if ep == "xnnpack" {
        #[cfg(feature = "bench-xnnpack")]
        with_xnnpack(&mut aligner, &model, count)?;
    }
    println!("\n-- matching --");
    let frame_seconds = audio.duration_s() / frames.max(1) as f32;

    let token_started = Instant::now();
    let text_ids = aligner.text_ids(&text);
    let token_s = token_started.elapsed().as_secs_f64();
    println!(
        "text ids                     {:>9.4} s   {} ids from {} sentences",
        token_s,
        text_ids.ids.len(),
        text.len()
    );

    let locate_started = Instant::now();
    let probe_sentence = text
        .iter()
        .skip(1)
        .find(|sentence| sentence.split_whitespace().count() > 5)
        .or_else(|| text.first());
    let offset_frames = match probe_sentence {
        Some(sentence) => {
            let probe = aligner.text_ids(std::slice::from_ref(sentence));
            if probe.ids.is_empty() {
                0
            } else {
                let (frame, _) = super::locate::locate_start(
                    &log_probs,
                    frames,
                    classes,
                    &probe.ids,
                    sentence.split_whitespace().count(),
                    aligner.blank as usize,
                    frame_seconds,
                    &mut || false,
                )?;
                frame
            }
        }
        None => 0,
    };
    let locate_s = locate_started.elapsed().as_secs_f64();
    println!("locate_start                 {locate_s:>9.2} s   offset {offset_frames} frames");

    let offset_frames = offset_frames.min(frames.saturating_sub(1));
    let sub_frames = frames - offset_frames;
    let sub = &log_probs[offset_frames * classes..];
    let dp_started = Instant::now();
    let (times, _) = forced_alignment(
        sub,
        sub_frames,
        classes,
        &text_ids.ids,
        aligner.blank as usize,
        frame_seconds,
        &mut || false,
    )?;
    let dp_s = dp_started.elapsed().as_secs_f64();
    let cells = sub_frames as f64 * (2 * text_ids.ids.len() + 1) as f64;
    println!(
        "forced alignment (Viterbi)   {dp_s:>9.2} s   {:.0} M cells at {:.0} M cells/s   first start {:.2} s",
        cells / 1e6,
        cells / dp_s.max(1e-9) / 1e6,
        times.first().copied().unwrap_or(-1.0)
    );

    // The probe is a second encode of the opening, so it is measured on its own
    // three minutes rather than inferred from the window.
    println!("\n-- pairing probe --");
    let probe_clip = decode(
        &audio_path,
        start_ms,
        (probe_seconds * 1000).min(seconds * 1000),
    )?;
    let probe_clip = probe_clip.clip.at_16k();
    let probe_text: Vec<String> = text
        .iter()
        .take(
            ((text.len() as f64 * probe_clip.duration_s() as f64 / clip_s).ceil() as usize)
                .max(1)
                .min(text.len()),
        )
        .cloned()
        .collect();
    let probe_started = Instant::now();
    let pairing = aligner.probe_pairing(&probe_clip, &probe_text, &mut |_| true)?;
    let probe_s = probe_started.elapsed().as_secs_f64();
    println!(
        "probe_pairing {:.0} s audio   {probe_s:>9.2} s   {:.2} x realtime   confidence {:.3}",
        probe_clip.duration_s(),
        ratio(probe_s, probe_clip.duration_s() as f64),
        pairing.confidence
    );

    // The whole seam as the shell calls it, end to end.
    println!("\n-- whole seam --");
    let total_started = Instant::now();
    let alignment = aligner.align_with_progress(&audio, &text, &mut |_| true)?;
    let total_s = total_started.elapsed().as_secs_f64();
    println!(
        "align_with_progress          {total_s:>9.2} s   {:.2} x realtime",
        ratio(total_s, clip_s)
    );
    println!(
        "confidence {:.3} text_support {:.3} sentences {}",
        alignment.confidence,
        alignment.text_support,
        alignment.sentences.len()
    );

    println!("\n-- summary for this window --");
    line("decode", decoded.decode_s, clip_s);
    line("resample to 16 kHz", resample_s, clip_s);
    line("model load (cold)", load_s, clip_s);
    line(&format!("encoder ({count} thread)"), encode_s, clip_s);
    line("matching (locate + Viterbi)", locate_s + dp_s, clip_s);
    line("probe (paid once per Book)", probe_s, clip_s);
    line("total as the shell runs it", total_s, clip_s);
    Ok(())
}

/// How the encoder's chunking knob trades wall time for context.
///
/// The transformer attends over a whole chunk, so attention grows with the
/// square of the chunk length while the conv stack grows linearly; the overlap
/// is the context each side of a boundary that is thrown away. This sweeps both
/// on one decoded window so the shipped choice has a number behind it.
#[test]
#[ignore = "host sweep; needs ALIGN_MODELS_DIR and real audio"]
fn align_encode_sweep() -> Result<()> {
    let (model, vocab) = model_paths()?;
    let audio_path = std::env::var("ALIGN_BENCH_AUDIO")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_AUDIO"))?;
    let seconds = env_i64("ALIGN_BENCH_SECONDS", 328);
    let threads = env_i64("ALIGN_BENCH_THREADS_DEFAULT", 3) as usize;
    let decoded = decode(
        &audio_path,
        env_i64("ALIGN_BENCH_START_MS", 0),
        seconds * 1000,
    )?;
    let clip_s = decoded.clip.duration_s() as f64;
    let audio = decoded.clip.at_16k();
    let mut aligner = CtcAligner::new(&model, &vocab, threads)?;
    let sweep = std::env::var("ALIGN_SWEEP")
        .unwrap_or_else(|_| "10:0.4,10:0.2,20:0.4,20:1.0,5:0.2,30:1.0".to_owned());
    println!("\n== encoder chunk sweep ==\naudio {clip_s:.1} s, {threads} threads");
    let mut reference: Option<Vec<f32>> = None;
    for option in sweep.split(',') {
        let (chunk, overlap) = option
            .split_once(':')
            .ok_or_else(|| anyhow::anyhow!("chunk:overlap, got {option:?}"))?;
        let chunk_s: f32 = chunk.trim().parse()?;
        let overlap_s: f32 = overlap.trim().parse()?;
        let started = Instant::now();
        let cpu_before = cpu_seconds();
        let (log_probs, frames, classes) =
            aligner.encode_chunked(&audio.samples, chunk_s, overlap_s, &mut || false)?;
        let elapsed = started.elapsed().as_secs_f64();
        let cpu = cpu_before
            .zip(cpu_seconds())
            .map(|(before, after)| after - before);
        println!(
            "chunk {chunk_s:>4.0} s overlap {overlap_s:>3.1} s   {elapsed:>8.2} s ({} cpu)  {:.3} x realtime  {frames} frames",
            match cpu {
                Some(cpu) => format!("{cpu:.2} s"),
                None => "cpu ?".to_owned(),
            },
            ratio(elapsed, clip_s)
        );
        // Same frame grid means the matcher downstream sees the same timeline;
        // print the largest difference so a boundary artefact is visible.
        match &reference {
            None => reference = Some(log_probs),
            Some(reference) => {
                let worst = reference
                    .iter()
                    .zip(log_probs.iter())
                    .map(|(left, right)| (left - right).abs())
                    .fold(0.0f32, f32::max);
                println!(
                    "  frames {} vs {}, worst log-prob difference {worst:.3}",
                    reference.len() / classes,
                    frames
                );
            }
        }
    }
    Ok(())
}

/// What the matcher costs when the text slice is as wide as the shell makes it.
///
/// `text_window` hands the aligner twice the window's own text, because the
/// audio-to-text rate is an estimate. This prints the full grid that implies,
/// which path the matcher takes for it (`global`, `coarse` or `windowed`) and
/// the largest backpointer table that path actually allocates — the number that
/// decides whether a phone can finish the window at all.
#[test]
#[ignore = "host check; needs ALIGN_MODELS_DIR and real audio"]
fn align_dp_budget() -> Result<()> {
    let (model, vocab) = model_paths()?;
    let audio_path = std::env::var("ALIGN_BENCH_AUDIO")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_AUDIO"))?;
    let text_path = std::env::var("ALIGN_BENCH_TEXT")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_TEXT"))?;
    let seconds = env_i64("ALIGN_BENCH_SECONDS", 600);
    let threads = env_i64("ALIGN_BENCH_THREADS_DEFAULT", 3) as usize;

    let decoded = decode(&audio_path, 0, seconds * 1000)?;
    let audio = decoded.clip.at_16k();
    let text = sentences(&text_path)?;
    let mut aligner = CtcAligner::new(&model, &vocab, threads)?;
    let (log_probs, frames, classes) = aligner.encode(&audio.samples, &mut || false)?;
    let frame_seconds = audio.duration_s() / frames.max(1) as f32;
    println!(
        "\n== matching budget ==\naudio {:.0} s, {frames} frames",
        audio.duration_s()
    );

    let step_frames = (WINDOW_S / HOP_S) as usize;
    for factor in [1usize, 2] {
        let mut widened = Vec::new();
        for _ in 0..factor {
            widened.extend(text.iter().cloned());
        }
        let ids = aligner.text_ids(&widened);
        let states = 2 * ids.ids.len() + 1;
        let grid = frames.saturating_mul(states);
        let stride = COARSE_STRIDE
            .min(((frames as f32) / (1.3 * ids.ids.len().max(1) as f32)).max(1.0) as usize);
        let coarse = frames.div_ceil(stride).saturating_mul(states);
        let (path, table) = if grid <= GLOBAL_MAX_CELLS {
            ("global", grid)
        } else if coarse <= GLOBAL_MAX_CELLS {
            ("coarse", coarse)
        } else {
            // One 20 s window, with the 1.6 labels-per-frame ceiling.
            (
                "windowed",
                step_frames * (2 * (1.6 * step_frames as f32) as usize + 1),
            )
        };
        let started = Instant::now();
        let result = forced_alignment(
            &log_probs,
            frames,
            classes,
            &ids.ids,
            aligner.blank as usize,
            frame_seconds,
            &mut || false,
        );
        let elapsed = started.elapsed().as_secs_f64();
        match result {
            Ok((times, _)) => println!(
                "text x{factor}: {:>6} ids, full grid {:>5.0} M cells -> {path:<9} table {:>4.0} M cells, {elapsed:>6.2} s, ok (last start {:>5.1} s)",
                ids.ids.len(),
                grid as f64 / 1e6,
                table as f64 / 1e6,
                times.last().copied().unwrap_or(-1.0)
            ),
            Err(error) => println!(
                "text x{factor}: {:>6} ids, full grid {:>5.0} M cells -> {path:<9} table {:>4.0} M cells, {elapsed:>6.2} s, FAILED: {error}",
                ids.ids.len(),
                grid as f64 / 1e6,
                table as f64 / 1e6
            ),
        }
    }
    Ok(())
}

/// Sentence-start error against the bench's hand-marked reference.
///
/// Speed is only half the question: a change that trades accuracy for wall
/// clock is not a fix. `ALIGN_BENCH_GT` is the fixture's `results/gt/*.json`,
/// whose `sentences[i].start` is the reference for the same sentence list.
#[test]
#[ignore = "host quality check; needs ALIGN_MODELS_DIR, real audio and a reference"]
fn align_quality() -> Result<()> {
    let (model, vocab) = model_paths()?;
    let audio_path = std::env::var("ALIGN_BENCH_AUDIO")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_AUDIO"))?;
    let text_path = std::env::var("ALIGN_BENCH_TEXT")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_TEXT"))?;
    let reference_path = std::env::var("ALIGN_BENCH_GT")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_GT"))?;
    let threads = env_i64("ALIGN_BENCH_THREADS_DEFAULT", 3) as usize;

    let reference: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&reference_path)?)?;
    let reference: Vec<(usize, f64)> = reference["sentences"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("no sentences in {}", reference_path.display()))?
        .iter()
        .filter_map(|sentence| {
            Some((
                sentence["i"].as_u64()? as usize,
                sentence["start"].as_f64()?,
            ))
        })
        .collect();

    let decoded = decode(&audio_path, 0, 20 * 60 * 1000)?;
    let audio = decoded.clip.at_16k();
    let text = sentences(&text_path)?;
    let mut aligner = CtcAligner::new(&model, &vocab, threads)?;

    let started = Instant::now();
    let alignment = aligner.align_with_progress(&audio, &text, &mut |_| true)?;
    let wall_s = started.elapsed().as_secs_f64();

    let mut errors: Vec<f64> = Vec::new();
    for (index, start) in &reference {
        match alignment.sentences.get(*index) {
            Some(sentence) if sentence.confidence > 0.0 => {
                errors.push((sentence.start_s as f64 - start).abs())
            }
            _ => {}
        }
    }
    errors.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
    let mut worst: Vec<(usize, f64)> = Vec::new();
    for (index, start) in &reference {
        if let Some(sentence) = alignment.sentences.get(*index) {
            if sentence.confidence > 0.0 {
                worst.push((*index, (sentence.start_s as f64 - start).abs()));
            }
        }
    }
    worst.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (index, error) in worst.iter().take(6) {
        println!(
            "  worst: sentence {index} error {error:.2} s (at {:.1} s, confidence {:.2})",
            alignment.sentences[*index].start_s, alignment.sentences[*index].confidence
        );
    }
    // What the artifact keeps: `matched_run` drops anything under the floor,
    // so the sentences a reader actually gets timings for are the confident
    // ones. Report those separately from the raw list.
    let mut kept: Vec<f64> = Vec::new();
    for (index, start) in &reference {
        if let Some(sentence) = alignment.sentences.get(*index) {
            if sentence.confidence >= 0.45 {
                kept.push((sentence.start_s as f64 - start).abs());
            }
        }
    }
    kept.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
    println!(
        "kept (confidence >= 0.45): {} sentences, median {:.2} s, p95 {:.2} s",
        kept.len(),
        kept.get(kept.len() / 2).copied().unwrap_or(f64::NAN),
        kept.get((kept.len() as f64 * 0.95) as usize)
            .copied()
            .unwrap_or(f64::NAN)
    );
    let median = errors.get(errors.len() / 2).copied().unwrap_or(f64::NAN);
    let p95 = errors
        .get((errors.len() as f64 * 0.95) as usize)
        .copied()
        .unwrap_or(f64::NAN);
    println!(
        "\n== alignment quality ==\nthreads {threads}\naudio {:.1} s in {wall_s:.2} s ({:.2} x realtime)",
        audio.duration_s(),
        ratio(wall_s, audio.duration_s() as f64)
    );
    println!(
        "coverage {}/{}, median error {median:.2} s, p95 {p95:.2} s, confidence {:.3}, text_support {:.3}",
        errors.len(),
        reference.len(),
        alignment.confidence,
        alignment.text_support
    );
    Ok(())
}

/// What the voice actually says, word by word, with times: the greedy path.
///
/// The forced alignment is the map under test. This prints the model's own
/// best path over the same audio, so a sentence the map places at 34 s can be
/// checked against the frame where those words are actually emitted. Greedy
/// CTC timing is coarse, but a disagreement of a whole sentence is far larger
/// than its error.
///
/// `ALIGN_BENCH_START_MS` and `ALIGN_BENCH_SECONDS` bound the span.
#[test]
#[ignore = "host measure; needs ALIGN_MODELS_DIR and real audio"]
fn align_voice_times() -> Result<()> {
    let (model, vocab) = model_paths()?;
    let audio_path = std::env::var("ALIGN_BENCH_AUDIO")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_AUDIO"))?;
    let start_ms = env_i64("ALIGN_BENCH_START_MS", 0);
    let seconds = env_i64("ALIGN_BENCH_SECONDS", 60);
    let threads = env_i64("ALIGN_BENCH_THREADS_DEFAULT", 3) as usize;

    let decoded = decode(&audio_path, start_ms, seconds * 1000)?;
    let audio = decoded.clip.at_16k();
    let mut aligner = CtcAligner::new(&model, &vocab, threads)?;
    let (log_probs, frames, classes) = aligner.encode(&audio.samples, &mut || false)?;
    let frame_seconds = audio.duration_s() / frames.max(1) as f32;
    let blank = aligner.blank as usize;
    let labels = aligner.labels();

    println!(
        "\n== greedy words from audio {start_ms} ms, {:.1} s ==",
        audio.duration_s()
    );
    let mut word = String::new();
    let mut word_at = 0.0f32;
    let mut previous = usize::MAX;
    let flush = |word: &mut String, at: f32, absolute: f32| {
        if !word.is_empty() {
            println!("{:>8.2}  {}", absolute + at, word);
            word.clear();
        }
    };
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
        let time = frame as f32 * frame_seconds;
        match labels.get(best) {
            Some(character) if character.is_whitespace() || *character == '|' => {
                flush(&mut word, word_at, start_ms as f32 / 1000.0);
            }
            Some(character) if character.is_ascii_alphanumeric() || *character == '\'' => {
                if word.is_empty() {
                    word_at = time;
                }
                word.push(*character);
            }
            _ => {}
        }
    }
    flush(&mut word, word_at, start_ms as f32 / 1000.0);
    Ok(())
}

/// Does starting the text at the probe's located sentence rescue the window?
///
/// The proportional estimate starts a window at the fraction where the audio
/// is, but a book whose EPUB opens with unread front matter starts its words
/// later. The probe already finds that offset; this measures what the matcher
/// would do with it, without a second encode: one encode, two matchers, one on
/// each slice.
#[test]
#[ignore = "host check; needs ALIGN_MODELS_DIR and real audio"]
fn align_slice_anchor() -> Result<()> {
    let (model, vocab) = model_paths()?;
    let audio_path = std::env::var("ALIGN_BENCH_AUDIO")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_AUDIO"))?;
    let text_path = std::env::var("ALIGN_BENCH_TEXT")
        .map(std::path::PathBuf::from)
        .map_err(|_| anyhow::anyhow!("set ALIGN_BENCH_TEXT"))?;
    let seconds = env_i64("ALIGN_BENCH_SECONDS", 600);
    let skip = env_i64("ALIGN_BENCH_SKIP_SENTENCES", 0).max(0) as usize;
    let threads = env_i64("ALIGN_BENCH_THREADS_DEFAULT", 3) as usize;

    let decoded = decode(&audio_path, 0, seconds * 1000)?;
    let audio = decoded.clip.at_16k();
    let text = sentences(&text_path)?;
    let mut aligner = CtcAligner::new(&model, &vocab, threads)?;
    let (log_probs, frames, classes) = aligner.encode(&audio.samples, &mut || false)?;
    let frame_seconds = audio.duration_s() / frames.max(1) as f32;

    for (label, sentences) in [
        ("proportional slice", &text[..]),
        ("probe-anchored slice", &text[skip.min(text.len())..]),
    ] {
        let ids = aligner.text_ids(sentences);
        let started = Instant::now();
        let (times, probabilities) = forced_alignment(
            &log_probs,
            frames,
            classes,
            &ids.ids,
            aligner.blank as usize,
            frame_seconds,
            &mut || false,
        )?;
        let elapsed = started.elapsed().as_secs_f64();
        let confident = probabilities.iter().filter(|value| **value >= 0.5).count();
        let placed = times.iter().filter(|time| **time >= 0.0).count();
        println!(
            "{label:<22} {} sentences, {} ids, {confident}/{placed} confident characters, {elapsed:.2} s",
            sentences.len(),
            ids.ids.len()
        );
    }
    Ok(())
}
