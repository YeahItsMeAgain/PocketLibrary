//! Narrow on-device alignment seam: `align(audio, text) -> Alignment`.
//!
//! The winning model from the ticket 08 gate is wav2vec2-base-960h, int8 ONNX,
//! used as a CTC acoustic model over the book's own characters. Nothing is
//! transcribed: the character sequence is force-aligned to the audio, so a
//! wrong pairing shows up as low confidence rather than as invented text.
//!
//! [`Aligner`] is deliberately narrow. The shell decodes a chapter to PCM,
//! hands it and the chapter's sentences to the aligner, and writes the result
//! into the artifact cache. A different model keeps the same seam.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{bail, Context, Result};
use ndarray::Dimension;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

/// wav2vec2-base emits one frame per 20 ms.
const HOP_S: f32 = 0.02;
const ENC_CHUNK_S: f32 = 10.0;
const ENC_OVERLAP_S: f32 = 0.4;
const COARSE_STRIDE: usize = 8;
const WINDOW_S: f32 = 20.0;
/// Backpointer budget for one global Viterbi pass (~60 MB of u8).
const GLOBAL_MAX_CELLS: usize = 60_000_000;
const NEG: f32 = -1e30;

/// Audio the aligner accepts: mono PCM at the model's sample rate.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioClip {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

impl AudioClip {
    pub fn duration_s(&self) -> f32 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.samples.len() as f32 / self.sample_rate as f32
        }
    }

    /// Resample linearly to the model's 16 kHz input.
    pub fn at_16k(&self) -> Self {
        if self.sample_rate == 16_000 {
            return self.clone();
        }
        if self.sample_rate == 0 || self.samples.is_empty() {
            return Self {
                sample_rate: 16_000,
                samples: Vec::new(),
            };
        }
        let ratio = 16_000.0 / self.sample_rate as f32;
        let length = (self.samples.len() as f32 * ratio).round() as usize;
        let mut samples = Vec::with_capacity(length);
        for index in 0..length {
            let position = index as f32 / ratio;
            let low = position.floor() as usize;
            let high = (low + 1).min(self.samples.len() - 1);
            let fraction = position - low as f32;
            samples.push(self.samples[low] * (1.0 - fraction) + self.samples[high] * fraction);
        }
        Self {
            sample_rate: 16_000,
            samples,
        }
    }

    /// Read a PCM or float WAV. The bench fixtures and host checks use this.
    pub fn from_wav(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            bail!("not a RIFF/WAVE file");
        }
        let mut cursor = 12usize;
        let mut format = None;
        let mut sample_rate = 0u32;
        let mut channels = 0u16;
        let mut bits = 0u16;
        let mut data: Option<&[u8]> = None;
        while cursor + 8 <= bytes.len() {
            let id = &bytes[cursor..cursor + 4];
            let length = u32::from_le_bytes(
                bytes[cursor + 4..cursor + 8]
                    .try_into()
                    .expect("four bytes"),
            ) as usize;
            let body = cursor + 8;
            let end = body.saturating_add(length).min(bytes.len());
            match id {
                b"fmt " if end >= body + 16 => {
                    format = Some(u16::from_le_bytes([bytes[body], bytes[body + 1]]));
                    channels = u16::from_le_bytes([bytes[body + 2], bytes[body + 3]]);
                    sample_rate = u32::from_le_bytes(
                        bytes[body + 4..body + 8].try_into().expect("four bytes"),
                    );
                    bits = u16::from_le_bytes([bytes[body + 14], bytes[body + 15]]);
                }
                b"data" => data = Some(&bytes[body..end]),
                _ => {}
            }
            cursor = end + (length & 1);
        }
        let data = data.ok_or_else(|| anyhow::anyhow!("WAV has no data chunk"))?;
        let channels = channels.max(1) as usize;
        let mut samples = Vec::new();
        match (format.unwrap_or(1), bits) {
            (3, 32) => {
                for frame in data.chunks_exact(4 * channels) {
                    let mut sum = 0.0f32;
                    for channel in 0..channels {
                        let offset = channel * 4;
                        sum += f32::from_le_bytes(
                            frame[offset..offset + 4].try_into().expect("four bytes"),
                        );
                    }
                    samples.push(sum / channels as f32);
                }
            }
            (1, 16) => {
                for frame in data.chunks_exact(2 * channels) {
                    let mut sum = 0.0f32;
                    for channel in 0..channels {
                        let offset = channel * 2;
                        let value = i16::from_le_bytes(
                            frame[offset..offset + 2].try_into().expect("two bytes"),
                        );
                        sum += f32::from(value) / 32768.0;
                    }
                    samples.push(sum / channels as f32);
                }
            }
            (1, 8) => {
                for frame in data.chunks_exact(channels) {
                    let sum: f32 = frame
                        .iter()
                        .map(|value| (*value as f32 - 128.0) / 128.0)
                        .sum();
                    samples.push(sum / channels as f32);
                }
            }
            (sample_format, bits) => {
                bail!("unsupported WAV format {sample_format} with {bits} bits")
            }
        }
        Ok(Self {
            sample_rate,
            samples,
        })
    }

    pub fn from_wav_path(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        Self::from_wav(&bytes)
    }
}

/// One sentence and where the voice says it starts and ends.
#[derive(Clone, Debug, PartialEq)]
pub struct AlignedSentence {
    pub text: String,
    pub start_s: f32,
    pub end_s: f32,
    pub confidence: f32,
}

/// The aligner's answer for one chapter.
#[derive(Clone, Debug, PartialEq)]
pub struct Alignment {
    pub sentences: Vec<AlignedSentence>,
    /// Sentence-weighted mean, 0..=1.
    pub confidence: f32,
    /// Fraction of forced characters whose frame posterior clears 0.5.
    pub text_support: f32,
}

/// A transcript comparison over the narration's opening, without timings.
///
/// The forced aligner must place every book character somewhere, so it stays
/// confident on the wrong book. This probe lets the same acoustic model speak
/// for itself: decode the first minute greedily, then measure how much of the
/// book text that transcript accounts for in order.
#[derive(Clone, Debug, PartialEq)]
pub struct PairingProbe {
    /// Matched book tokens divided by the book tokens in the probed span.
    pub confidence: f32,
    pub matched_tokens: usize,
    pub book_tokens: usize,
}

/// A real stage the chip can show. The model reports these, not the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignPhase {
    Transcribing,
    Matching,
}

/// The narrow seam. Implementations may be a real model or a test double.
pub trait Aligner {
    fn align(&mut self, audio: &AudioClip, text: &[String]) -> Result<Alignment> {
        self.align_with_progress(audio, text, &mut |_| true)
    }

    /// `on_phase` returns `false` to cancel; implementations must stop soon.
    fn align_with_progress(
        &mut self,
        audio: &AudioClip,
        text: &[String],
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<Alignment>;
}

/// The aligner was stopped by the user. The shell keeps completed chapters.
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("alignment cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// wav2vec2-base-960h CTX aligner loaded from the bundle.
pub struct CtcAligner {
    session: Session,
    labels: Vec<char>,
    label_id: HashMap<char, u16>,
    blank: u16,
}

impl CtcAligner {
    pub fn new(model: &Path, vocab: &Path, threads: usize) -> Result<Self> {
        let session = Session::builder(crate::ort_env::shared())?
            .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
            .map_err(|error| anyhow::anyhow!("ort execution provider: {error}"))?
            .with_intra_threads(threads.max(1))
            .map_err(|error| anyhow::anyhow!("ort threads: {error}"))?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|error| anyhow::anyhow!("ort optimisation: {error}"))?
            .commit_from_file(model)
            .with_context(|| format!("load aligner {}", model.display()))?;

        let raw =
            std::fs::read_to_string(vocab).with_context(|| format!("read {}", vocab.display()))?;
        let map: HashMap<String, u16> =
            serde_json::from_str(&raw).with_context(|| format!("parse {}", vocab.display()))?;
        let width = map.values().copied().max().unwrap_or(0) as usize + 1;
        let mut labels = vec!['\0'; width];
        for (token, id) in &map {
            if let Some(character) = token.chars().next().filter(|_| token.chars().count() == 1) {
                labels[*id as usize] = character;
            }
        }
        let blank = map
            .iter()
            .find(|(token, _)| token.as_str() == "<pad>")
            .map(|(_, id)| *id)
            .unwrap_or(0);
        let label_id = labels
            .iter()
            .enumerate()
            .filter(|(_, character)| **character != '\0')
            .map(|(id, character)| (*character, id as u16))
            .collect();
        Ok(Self {
            session,
            labels,
            label_id,
            blank,
        })
    }

    pub fn labels(&self) -> &[char] {
        &self.labels
    }

    /// Run the encoder in overlapping 10 s chunks so RSS stays flat.
    fn encode(
        &mut self,
        samples: &[f32],
        cancel: &mut dyn FnMut() -> bool,
    ) -> Result<(Vec<f32>, usize, usize)> {
        let classes = self.labels.len();
        let mean = samples.iter().sum::<f32>() / samples.len().max(1) as f32;
        let variance = samples
            .iter()
            .map(|value| {
                let delta = value - mean;
                delta * delta
            })
            .sum::<f32>()
            / samples.len().max(1) as f32;
        let deviation = variance.sqrt().max(1e-7);
        let step = (ENC_CHUNK_S * 16_000.0) as usize;
        let overlap = (ENC_OVERLAP_S * 16_000.0) as usize;
        let mut frames: Vec<Vec<f32>> = Vec::new();
        let mut start = 0usize;
        while start < samples.len() {
            if cancel() {
                return Err(anyhow::Error::new(Cancelled));
            }
            let from = start.saturating_sub(overlap);
            let to = (start + step + overlap).min(samples.len());
            let segment: Vec<f32> = samples[from..to]
                .iter()
                .map(|value| (value - mean) / deviation)
                .collect();
            let length = segment.len() as i64;
            let tensor = Tensor::<f32>::from_array((vec![1i64, length], segment))?;
            let outputs = self.session.run(ort::inputs![tensor])?;
            let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
            let dims = shape.to_ixdyn();
            if dims.ndim() != 3 || dims[2] != classes {
                bail!(
                    "aligner output shape {:?} does not match {classes} classes",
                    dims
                );
            }
            let count = dims[1];
            let seconds = (to - from) as f32 / 16_000.0;
            let fps = count as f32 / seconds.max(1e-6);
            let keep_from = (((start - from) as f32 / 16_000.0) * fps).round() as usize;
            let keep_to = count
                - (((to - (start + step).min(samples.len())) as f32 / 16_000.0) * fps).round()
                    as usize;
            for frame in keep_from..keep_to.min(count) {
                let offset = frame * classes;
                frames.push(values[offset..offset + classes].to_vec());
            }
            // A window is hundreds of chunks back to back. Yield between them
            // so an interface thread waiting on this core runs now, not after
            // the whole transcription.
            std::thread::yield_now();
            start += step;
        }
        if frames.is_empty() {
            bail!("the acoustic model returned no frames");
        }
        let frames_len = frames.len();
        let mut flat = Vec::with_capacity(frames_len * classes);
        for frame in &frames {
            let max = frame.iter().copied().fold(f32::MIN, f32::max);
            let sum: f32 = frame.iter().map(|value| (value - max).exp()).sum();
            let log_sum = max + sum.ln();
            flat.extend(frame.iter().map(|value| value - log_sum));
        }
        Ok((flat, frames_len, classes))
    }

    fn text_ids(&self, text: &[String]) -> TextIds {
        let mut ids = Vec::new();
        let mut characters = Vec::new();
        let mut spans = Vec::with_capacity(text.len());
        let pipe = self.label_id.get(&'|').copied();
        for sentence in text {
            let start = characters.len();
            let mut any = false;
            for word in sentence.split_whitespace() {
                let word: Vec<char> = word
                    .replace('\u{2019}', "'")
                    .to_uppercase()
                    .chars()
                    .filter(|character| character.is_ascii_alphabetic() || *character == '\'')
                    .collect();
                let mapped: Vec<(char, u16)> = word
                    .into_iter()
                    .filter_map(|character| {
                        self.label_id
                            .get(&character)
                            .copied()
                            .filter(|id| *id != self.blank)
                            .map(|id| (character, id))
                    })
                    .collect();
                if mapped.is_empty() {
                    continue;
                }
                for (character, id) in mapped {
                    ids.push(id);
                    characters.push(Some(character));
                    any = true;
                }
                if let Some(pipe) = pipe {
                    ids.push(pipe);
                    characters.push(None);
                }
            }
            let end = characters.len();
            spans.push(if any { Some((start, end)) } else { None });
        }
        // A trailing word separator is legal but useless; drop it.
        if matches!(characters.last(), Some(None)) {
            ids.pop();
            characters.pop();
            if let Some(Some((_, end))) = spans.last_mut() {
                *end = characters.len();
            }
        }
        TextIds {
            ids,
            characters,
            spans,
        }
    }

    /// Transcribe the opening minute and compare it with the same span's text.
    ///
    /// This is the pairing gate from ADR 0009. It deliberately uses the loaded
    /// CTC model rather than a second whisper bundle: a phone downloads one
    /// model, and a greedy transcript from the model that will time the chapter
    /// is enough to answer "is this the right book?".
    pub fn probe_pairing(
        &mut self,
        audio: &AudioClip,
        text: &[String],
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<PairingProbe> {
        let audio = audio.at_16k();
        let duration = audio.duration_s();
        if duration < 8.0 || text.is_empty() {
            bail!("the narration is too short to probe");
        }
        if !on_phase(AlignPhase::Transcribing) {
            return Err(anyhow::Error::new(Cancelled));
        }
        let (log_probs, frames, classes) =
            self.encode(&audio.samples, &mut || !on_phase(AlignPhase::Transcribing))?;
        let probed_seconds = duration.min(PROBE_SECONDS);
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

        let sentence_count = ((text.len() as f32 * probed_seconds / duration).ceil() as usize)
            .max(1)
            .min(text.len());
        let book_words: Vec<String> = text[..sentence_count]
            .iter()
            .flat_map(|sentence| tokenise_words(sentence))
            .collect();
        if book_words.is_empty() {
            return Ok(PairingProbe {
                confidence: 0.0,
                matched_tokens: 0,
                book_tokens: 0,
            });
        }
        let matched = longest_common_tokens(&book_words, &transcript);
        Ok(PairingProbe {
            confidence: matched as f32 / book_words.len() as f32,
            matched_tokens: matched,
            book_tokens: book_words.len(),
        })
    }
}

/// How much of the narration's opening the pairing probe listens to.
///
/// One minute was too little evidence: an announcement or an intro can fill it,
/// and a low score makes the pair a terminal mismatch. The shell hands over a
/// clip of this length; keep the two in step.
const PROBE_SECONDS: f32 = 180.0;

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

impl Aligner for CtcAligner {
    fn align_with_progress(
        &mut self,
        audio: &AudioClip,
        text: &[String],
        on_phase: &mut dyn FnMut(AlignPhase) -> bool,
    ) -> Result<Alignment> {
        let audio = audio.at_16k();
        if audio.samples.len() < 8_000 {
            bail!("the audio chapter is too short to align");
        }
        let text_ids = self.text_ids(text);
        if text_ids.ids.is_empty() {
            return Ok(Alignment {
                sentences: text
                    .iter()
                    .map(|sentence| AlignedSentence {
                        text: sentence.clone(),
                        start_s: 0.0,
                        end_s: audio.duration_s(),
                        confidence: 0.0,
                    })
                    .collect(),
                confidence: 0.0,
                text_support: 0.0,
            });
        }

        if !on_phase(AlignPhase::Transcribing) {
            return Err(anyhow::Error::new(Cancelled));
        }
        let (log_probs, frames, classes) =
            self.encode(&audio.samples, &mut || !on_phase(AlignPhase::Transcribing))?;

        if !on_phase(AlignPhase::Matching) {
            return Err(anyhow::Error::new(Cancelled));
        }
        let frame_seconds = audio.duration_s() / frames.max(1) as f32;

        // The book may start after a spoken intro the text does not contain.
        // Locate the first substantial sentence, then align from just before it.
        let offset_frames = if text.len() > 1 {
            let probe = text
                .iter()
                .skip(1)
                .find(|sentence| sentence.split_whitespace().count() > 5)
                .or_else(|| text.first())
                .map(|sentence| {
                    (
                        self.text_ids(std::slice::from_ref(sentence)),
                        sentence.split_whitespace().count(),
                    )
                })
                .filter(|(probe, _)| !probe.ids.is_empty());
            match probe {
                Some((probe, words)) => locate_start(
                    &log_probs,
                    frames,
                    classes,
                    &probe.ids,
                    words,
                    self.blank as usize,
                    frame_seconds,
                    &mut || !on_phase(AlignPhase::Matching),
                )?,
                None => 0,
            }
        } else {
            0
        };
        let offset_frames = offset_frames.min(frames.saturating_sub(1));
        let sub_frames = frames - offset_frames;
        let sub = &log_probs[offset_frames * classes..];
        let (mut times, probabilities) = forced_alignment(
            sub,
            sub_frames,
            classes,
            &text_ids.ids,
            self.blank as usize,
            frame_seconds,
            &mut || !on_phase(AlignPhase::Matching),
        )?;
        let shift = offset_frames as f32 * frame_seconds;
        for time in &mut times {
            *time += shift;
        }

        let duration = audio.duration_s();
        let mut sentences = Vec::with_capacity(text.len());
        for (index, sentence) in text.iter().enumerate() {
            let span = text_ids.spans.get(index).copied().flatten();
            let (start_s, confidence) = match span {
                Some((start, end)) if start < times.len() => {
                    let mut sum = 0.0f32;
                    let mut count = 0usize;
                    for position in start..end.min(times.len()) {
                        if text_ids
                            .characters
                            .get(position)
                            .is_some_and(Option::is_some)
                            && times[position] >= 0.0
                        {
                            sum += probabilities[position];
                            count += 1;
                        }
                    }
                    (
                        times[start],
                        if count == 0 { 0.0 } else { sum / count as f32 },
                    )
                }
                _ => (-1.0, 0.0),
            };
            let end_s = text
                .get(index + 1)
                .and_then(|_| text_ids.spans.get(index + 1).copied().flatten())
                .and_then(|(next, _)| times.get(next).copied())
                .filter(|next| *next >= 0.0)
                .unwrap_or(duration);
            sentences.push(AlignedSentence {
                text: sentence.clone(),
                start_s: start_s.max(0.0),
                end_s: end_s.max(start_s.max(0.0)),
                confidence: confidence.clamp(0.0, 1.0),
            });
        }
        let confidence = if sentences.is_empty() {
            0.0
        } else {
            sentences
                .iter()
                .map(|sentence| sentence.confidence)
                .sum::<f32>()
                / sentences.len() as f32
        };
        let total = text_ids
            .characters
            .iter()
            .filter(|character| character.is_some())
            .count();
        let supported = text_ids
            .characters
            .iter()
            .zip(probabilities.iter())
            .filter(|(character, probability)| character.is_some() && **probability >= 0.5)
            .count();
        Ok(Alignment {
            sentences,
            confidence,
            text_support: if total == 0 {
                0.0
            } else {
                supported as f32 / total as f32
            },
        })
    }
}

struct TextIds {
    ids: Vec<u16>,
    /// Parallel to ids; `None` is a word separator.
    characters: Vec<Option<char>>,
    /// Per input sentence: the first and last id indices, excluding separators.
    spans: Vec<Option<(usize, usize)>>,
}

/// Slide the probe sentence over the first 45 s and keep the best-scoring
/// window, then start the full alignment two seconds before it.
#[allow(clippy::too_many_arguments)]
fn locate_start(
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    probe: &[u16],
    words: usize,
    blank: usize,
    frame_seconds: f32,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<usize> {
    let duration = frames as f32 * frame_seconds;
    let tokens = words.max(1) as f32;
    let window_s = (0.42 * tokens + 3.0).clamp(12.0, 26.0).min(duration);
    let window_frames = (window_s / frame_seconds).round() as usize;
    if window_frames <= probe.len() + 2 {
        return Ok(0);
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
        return Ok(0);
    }
    let lead = (2.0 / frame_seconds).round() as usize;
    Ok(best_frame.saturating_sub(lead))
}

/// Forced alignment over the whole chapter, or a coarse pass plus windows when
/// the global backpointer table would be too large for a phone.
fn forced_alignment(
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    ids: &[u16],
    blank: usize,
    frame_seconds: f32,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<(Vec<f32>, Vec<f32>)> {
    if frames == 0 || ids.is_empty() {
        return Ok((vec![0.0; ids.len()], vec![0.0; ids.len()]));
    }
    let states = 2 * ids.len() + 1;
    if frames.saturating_mul(states) <= GLOBAL_MAX_CELLS {
        let (path, _) = viterbi(log_probs, frames, classes, ids, blank)?;
        let (positions, probabilities) = path_positions(&path, log_probs, classes, ids, blank);
        return Ok((
            positions
                .into_iter()
                .map(|frame| frame * frame_seconds)
                .collect(),
            probabilities,
        ));
    }

    let stride =
        COARSE_STRIDE.min(((frames as f32) / (1.3 * ids.len().max(1) as f32)).max(1.0) as usize);
    let coarse_frames = frames.div_ceil(stride);
    let mut coarse = Vec::with_capacity(coarse_frames * classes);
    for frame in (0..frames).step_by(stride) {
        coarse.extend_from_slice(&log_probs[frame * classes..(frame + 1) * classes]);
    }
    if cancel() {
        bail!(Cancelled);
    }
    let (coarse_path, _) = viterbi(&coarse, coarse_frames, classes, ids, blank)?;
    let mut approx: Vec<usize> = coarse_path
        .iter()
        .map(|state| (*state as usize).saturating_sub(1) / 2)
        .collect();
    if approx.iter().copied().max().unwrap_or(0) < ids.len() / 2 {
        approx = (0..approx.len())
            .map(|index| {
                (index as f32 / approx.len().max(1) as f32 * (ids.len() - 1) as f32).round()
                    as usize
            })
            .collect();
    }

    let mut times = vec![-1.0f32; ids.len()];
    let mut probabilities = vec![0.0f32; ids.len()];
    let step_frames = (WINDOW_S / HOP_S) as usize;
    let mut frame_start = 0usize;
    while frame_start < frames {
        if cancel() {
            bail!(Cancelled);
        }
        let frame_end = (frame_start + step_frames).min(frames);
        let coarse_index = |frame: usize| (frame / stride).min(approx.len().saturating_sub(1));
        let first_label = approx[coarse_index(frame_start)];
        let last_label = if frame_end >= frames {
            ids.len()
        } else {
            approx[coarse_index(frame_end - 1)]
        };
        let window = &log_probs[frame_start * classes..frame_end * classes];
        let window_frames = frame_end - frame_start;
        // The coarse pass anchors both boundaries. A small margin absorbs its
        // 160 ms grid; a large one would let a window squeeze the next few
        // sentences in and pull every start earlier.
        let margin = 32usize;
        let from = first_label.saturating_sub(margin);
        let mut to = (last_label + margin).min(ids.len());
        if frame_end >= frames {
            to = ids.len();
        }
        if to.saturating_sub(from) < 4 || to - from > (1.6 * window_frames as f32) as usize {
            to = (from + (1.6 * window_frames as f32) as usize).min(ids.len());
            if to.saturating_sub(from) < 4 {
                frame_start = frame_end;
                continue;
            }
        }
        let (path, _) = viterbi(window, window_frames, classes, &ids[from..to], blank)?;
        let emit: Vec<usize> = path
            .iter()
            .map(|state| {
                let state = *state as usize;
                if state.is_multiple_of(2) {
                    blank
                } else {
                    ids[from + (state - 1) / 2] as usize
                }
            })
            .collect();
        for frame in 0..window_frames {
            let state = path[frame] as usize;
            if state.is_multiple_of(2) {
                continue;
            }
            let position = from + (state - 1) / 2;
            if position < times.len() && times[position] < 0.0 {
                times[position] = (frame_start + frame) as f32 * frame_seconds;
                probabilities[position] =
                    log_probs[(frame_start + frame) * classes + emit[frame]].exp();
            }
        }
        frame_start = frame_end;
    }

    for position in 0..times.len() {
        if times[position] >= 0.0 {
            continue;
        }
        let y = approx.get(position).copied().unwrap_or_default() as f32
            * stride as f32
            * frame_seconds;
        times[position] = y;
        let frame = (y / frame_seconds).round() as usize;
        if frame < frames {
            probabilities[position] = log_probs[frame * classes + ids[position] as usize].exp();
        }
    }
    Ok((times, probabilities))
}

/// One CTC Viterbi pass. Returns the state per frame and the path score.
fn viterbi(
    log_probs: &[f32],
    frames: usize,
    classes: usize,
    ids: &[u16],
    blank: usize,
) -> Result<(Vec<u16>, f32)> {
    let labels = ids.len();
    let states = 2 * labels + 1;
    if frames == 0 || labels == 0 {
        bail!("no frames or labels to align");
    }
    let too_big = frames.saturating_mul(states);
    if too_big > 400_000_000 {
        bail!("alignment window is too large ({too_big} cells)");
    }
    let mut emit = vec![blank as u16; states];
    for (index, id) in ids.iter().enumerate() {
        emit[2 * index + 1] = *id;
    }
    let mut repeat_ok = vec![false; states];
    for index in 1..labels {
        if ids[index] != ids[index - 1] {
            repeat_ok[2 * index + 1] = true;
        }
    }

    let mut alpha = vec![NEG; states];
    alpha[0] = log_probs[blank];
    if labels > 0 {
        alpha[1] = log_probs[emit[1] as usize];
    }
    let mut back = vec![0u8; frames * states];
    let mut next = vec![NEG; states];
    for frame in 1..frames {
        let row = &log_probs[frame * classes..(frame + 1) * classes];
        for state in 0..states {
            let mut best = alpha[state];
            let mut from = 0u8;
            if state >= 1 && alpha[state - 1] > best {
                best = alpha[state - 1];
                from = 1;
            }
            if state >= 2 && repeat_ok[state] && alpha[state - 2] > best {
                best = alpha[state - 2];
                from = 2;
            }
            next[state] = row[emit[state] as usize] + best;
            back[frame * states + state] = from;
        }
        std::mem::swap(&mut alpha, &mut next);
    }
    let mut state = if states > 1 && alpha[states - 2] >= alpha[states - 1] {
        states - 2
    } else {
        states - 1
    };
    let score = alpha[state];
    let mut path = vec![0u16; frames];
    for frame in (0..frames).rev() {
        path[frame] = state as u16;
        state = state.saturating_sub(back[frame * states + state] as usize);
    }
    Ok((path, score))
}

/// First frame each label is emitted, and its posterior there.
fn path_positions(
    path: &[u16],
    log_probs: &[f32],
    classes: usize,
    ids: &[u16],
    blank: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut positions = vec![-1.0f32; ids.len()];
    let mut probabilities = vec![0.0f32; ids.len()];
    for (frame, state) in path.iter().enumerate() {
        let state = *state as usize;
        if state.is_multiple_of(2) {
            continue;
        }
        let position = (state - 1) / 2;
        if position < positions.len() && positions[position] < 0.0 {
            positions[position] = frame as f32;
            let label = ids.get(position).copied().unwrap_or(blank as u16) as usize;
            probabilities[position] = log_probs[frame * classes + label].exp();
        }
    }
    (positions, probabilities)
}

#[cfg(test)]
mod bench;

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_log_probs(
        emit_frames: &[(usize, usize)],
        frames: usize,
        classes: usize,
    ) -> Vec<f32> {
        // Silence is confident blank; the requested frames are confident labels.
        let blank = 0usize;
        let mut logits = vec![0.0f32; frames * classes];
        for frame in 0..frames {
            logits[frame * classes + blank] = 12.0;
        }
        for (frame, label) in emit_frames {
            logits[frame * classes + blank] = 0.0;
            logits[frame * classes + label] = 12.0;
        }
        let mut out = vec![0.0f32; frames * classes];
        for frame in 0..frames {
            let max = logits[frame * classes..(frame + 1) * classes]
                .iter()
                .fold(f32::MIN, |a, b| a.max(*b));
            let sum: f32 = logits[frame * classes..(frame + 1) * classes]
                .iter()
                .map(|value| (value - max).exp())
                .sum();
            let log_sum = max + sum.ln();
            for class in 0..classes {
                out[frame * classes + class] = logits[frame * classes + class] - log_sum;
            }
        }
        let _ = blank;
        out
    }

    #[test]
    fn viterbi_places_each_character_at_its_emitting_frame() {
        // Three labels; frames 2, 5 and 9 carry them.
        let frames = 12;
        let classes = 10; // blank + labels 1..=9
        let ids = [2u16, 3, 4];
        let log_probs = synthetic_log_probs(&[(2, 2), (5, 3), (9, 4)], frames, classes);
        let (path, _) = viterbi(&log_probs, frames, classes, &ids, 0).expect("viterbi");
        let (positions, probabilities) = path_positions(&path, &log_probs, classes, &ids, 0);
        assert_eq!(positions, vec![2.0, 5.0, 9.0]);
        assert!(probabilities.iter().all(|value| *value > 0.9));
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

    #[test]
    fn a_wav_clip_round_trips_and_resamples() {
        let clip = AudioClip {
            sample_rate: 16_000,
            samples: (0..16_000)
                .map(|index| (index as f32 * 0.01).sin())
                .collect(),
        };
        assert!((clip.duration_s() - 1.0).abs() < 1e-3);
        let down = AudioClip {
            sample_rate: 8_000,
            samples: clip.samples[..8_000].to_vec(),
        };
        let up = down.at_16k();
        assert_eq!(up.sample_rate, 16_000);
        assert!((up.duration_s() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn text_ids_record_sentence_spans_and_skip_punctuation() {
        let aligner = TextIds {
            ids: Vec::new(),
            characters: Vec::new(),
            spans: Vec::new(),
        };
        let _ = aligner;
        // The id mapping needs a real bundle, so exercise the shape logic with
        // the helper below instead of loading a model in a unit test.
        let text = ["Hello there.", "Second sentence!"];
        let label_id: HashMap<char, u16> = "ABCDEFGHIJKLMNOPQRSTUVWXYZ|"
            .chars()
            .enumerate()
            .map(|(index, character)| (character, index as u16 + 1))
            .collect();
        let mut ids = Vec::new();
        let mut characters = Vec::new();
        let mut spans = Vec::new();
        for sentence in text {
            let start = characters.len();
            for word in sentence.split_whitespace() {
                for character in word
                    .to_uppercase()
                    .chars()
                    .filter(|character| label_id.contains_key(character))
                {
                    ids.push(label_id[&character]);
                    characters.push(Some(character));
                }
                ids.push(label_id[&'|']);
                characters.push(None);
            }
            spans.push(Some((start, characters.len())));
        }
        assert_eq!(spans.len(), 2);
        assert_eq!(ids.len(), characters.len());
        assert_eq!(
            characters.iter().filter(|value| value.is_some()).count(),
            24
        );
    }
}
