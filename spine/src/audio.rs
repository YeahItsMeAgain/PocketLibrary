//! Decode a bounded span of an audio file into the aligner's PCM.
//!
//! The shell opens the file (SAF on Android, a path on a host) and hands the
//! bytes here. Keeping the decode in the engine means the pairing probe in the
//! host harness hears exactly what the phone hears: the header handling, the
//! track choice, the channel downmix and the sample rate are the same code.

use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use crate::align::AudioClip;

/// The most audio one decode may hold in memory.
///
/// Decoding is the only place the aligner accumulates samples: a stereo 22-hour
/// container would be gigabytes, which is how a phone runs out of memory and
/// dies mid-transcription. Every caller passes a bounded window; this is the
/// backstop that turns a mistaken whole-book request into an error instead of
/// an allocation.
pub const MAX_DECODE_MS: i64 = 20 * 60 * 1000;

/// Decode `duration_ms` from `start_ms` in `source`.
///
/// `extension` is a hint only (`mp3`, `m4b`, `wav`); the container is probed
/// when the hint does not identify it.
pub fn decode_source(
    source: Box<dyn MediaSource>,
    extension: &str,
    start_ms: i64,
    duration_ms: i64,
) -> Result<AudioClip, String> {
    if duration_ms <= 0 {
        return Err("the requested span has no length".to_owned());
    }
    if duration_ms > MAX_DECODE_MS {
        return Err(format!(
            "cannot decode {} minutes at once; alignment takes one bounded window at a time",
            duration_ms / 60_000
        ));
    }
    let mut hint = Hint::new();
    if !extension.is_empty() {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(
        source,
        MediaSourceStreamOptions {
            buffer_len: 64 * 1024,
        },
    );
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions {
                enable_gapless: true,
                ..FormatOptions::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|error| format!("probe audio: {error}"))?;
    let mut format = probed.format;
    let (track_id, codec_params) = {
        let track = format
            .tracks()
            .iter()
            .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| "the file has no decodable track".to_owned())?;
        (track.id, track.codec_params.clone())
    };
    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|error| format!("decoder: {error}"))?;

    if start_ms > 0 {
        format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::new(
                        start_ms as u64 / 1000,
                        (start_ms.rem_euclid(1000) as f64) / 1000.0,
                    ),
                    track_id: Some(track_id),
                },
            )
            .map_err(|error| format!("seek {start_ms} ms: {error}"))?;
    }

    let mut samples: Vec<f32> = Vec::new();
    let mut sample_buffer: Option<SampleBuffer<f32>> = None;
    let mut rate = codec_params.sample_rate.unwrap_or(44_100);
    let stop_after = (duration_ms as u64).saturating_mul(rate as u64) / 1000;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *decoded.spec();
        rate = spec.rate;
        let channels = spec.channels.count();
        if channels == 0 {
            continue;
        }
        if sample_buffer.is_none() {
            sample_buffer = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }
        let buffer = sample_buffer.as_mut().expect("buffer");
        buffer.copy_interleaved_ref(decoded);
        let interleaved = buffer.samples();
        for frame in interleaved.chunks(channels) {
            samples.push(frame.iter().sum::<f32>() / channels as f32);
        }
        if samples.len() as u64 >= stop_after {
            break;
        }
    }
    if samples.is_empty() {
        return Err("the file produced no audio".to_owned());
    }
    Ok(AudioClip {
        sample_rate: rate,
        samples,
    })
}

/// What the container reports about itself, before any decoding.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioFileInfo {
    pub codec: String,
    pub sample_rate: Option<u32>,
    pub channels: Option<usize>,
    pub duration_ms: Option<i64>,
}

/// Read a file's stream properties without decoding it.
pub fn describe_path(path: &Path) -> Result<AudioFileInfo, String> {
    let file =
        std::fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    describe_source(Box::new(file), extension)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Read stream properties from an opened source.
pub fn describe_source(
    source: Box<dyn MediaSource>,
    extension: &str,
) -> Result<AudioFileInfo, String> {
    let mut hint = Hint::new();
    if !extension.is_empty() {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(
        source,
        MediaSourceStreamOptions {
            buffer_len: 64 * 1024,
        },
    );
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions {
                enable_gapless: true,
                ..FormatOptions::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|error| format!("probe audio: {error}"))?;
    let format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "the file has no decodable track".to_owned())?;
    let params = &track.codec_params;
    Ok(AudioFileInfo {
        codec: format!("{:?}", params.codec),
        sample_rate: params.sample_rate,
        channels: params.channels.map(|channels| channels.count()),
        duration_ms: params.time_base.zip(params.n_frames).map(|(base, frames)| {
            (base.calc_time(frames).seconds as i64) * 1000
                + (base.calc_time(frames).frac * 1000.0) as i64
        }),
    })
}

/// Decode a file on disk. Host checks and the harness use this; Android opens
/// the SAF descriptor itself and calls [`decode_source`].
pub fn decode_path(path: &Path, start_ms: i64, duration_ms: i64) -> Result<AudioClip, String> {
    let file =
        std::fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    decode_source(Box::new(file), extension, start_ms, duration_ms)
        .map_err(|error| format!("{}: {error}", path.display()))
}

use std::io::{Read, Seek, SeekFrom};

/// What a corrected Xing TOC needs: where the TOC lives and what it should say.
#[derive(Clone, Debug, PartialEq)]
pub struct XingToc {
    /// Absolute offset of the Xing frame (the player's data start).
    pub xing_offset: u64,
    /// Absolute offset of the first TOC byte inside that frame.
    pub toc_offset: u64,
    /// Absolute offset of the "Xing" magic itself.
    pub magic_offset: u64,
    /// The corrected 100 entries, in Media3's arithmetic (byte ÷ 256 × dataSize).
    pub toc: [u8; 100],
    /// The TOC as stored in the file, when the header carries one.
    pub original_toc: Option<[u8; 100]>,
    /// The stream size Media3 will use (the header's declared size, clamped
    /// to the actual file).
    pub data_size: u64,
    /// The walk's measured duration.
    pub duration_ms: i64,
    /// Frames walked, Xing frame included.
    pub frame_count: u64,
    /// The largest seek error the stored TOC caused, in content milliseconds.
    pub max_shift_ms: i64,
}

/// Reading and seeking: what the frame walk needs from a narration file.
pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek + ?Sized> ReadSeek for T {}

/// MPEG Layer III tables: rates [version][index], bitrates [version][index]
/// with version 0 = MPEG1, 1 = MPEG2, 2 = MPEG2.5.
const L3_RATES: [[u32; 3]; 3] = [
    [44_100, 48_000, 32_000],
    [22_050, 24_000, 16_000],
    [11_025, 12_000, 8_000],
];
const L3_BITRATES: [[u16; 15]; 3] = [
    [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ],
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];

/// A parsed Layer III header: frame length in bytes, duration in ms.
fn l3_frame(header: [u8; 4]) -> Option<(u64, f64)> {
    if header[0] != 0xFF || (header[1] & 0xE0) != 0xE0 {
        return None;
    }
    let version = match (header[1] >> 3) & 0x03 {
        0b11 => 0,
        0b10 => 1,
        0b00 => 2,
        _ => return None,
    };
    if (header[1] >> 1) & 0x03 != 0b01 {
        return None; // not Layer III
    }
    let bitrate_index = usize::from(header[2] >> 4);
    let rate_index = usize::from((header[2] >> 2) & 0x03);
    let padding = u64::from((header[2] >> 1) & 0x01);
    if bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
        return None;
    }
    let bitrate = u64::from(L3_BITRATES[version][bitrate_index]);
    let rate = u64::from(L3_RATES[version][rate_index]);
    let samples: u64 = if version == 0 { 1152 } else { 576 };
    let length = samples / 8 * bitrate * 1_000 / rate + padding;
    if length < 24 {
        return None;
    }
    Some((length, samples as f64 * 1_000.0 / rate as f64))
}

/// Bytes of side information before a Xing header in the first frame.
///
/// The same rule as Media3's `getXingOffset`: MPEG1 stereo 36 / mono 21,
/// MPEG2 and 2.5 (LSF) stereo 21 / mono 13. Reading the header's channel
/// bits from the wrong byte makes this 15 bytes off and the walk refuses
/// files it should correct.
fn xing_side_offset(version_bits: u8, mono: bool) -> usize {
    match (version_bits, mono) {
        (0b11, false) => 36,
        (0b11, true) => 21,
        (_, false) => 21,
        (_, true) => 13,
    }
}

/// A sliding-window frame cursor: frames parse out of memory, reads are
/// buffered, and `pos` always names the absolute offset of `window[offset]`.
struct FrameWalker<'a> {
    src: &'a mut dyn ReadSeek,
    window: Vec<u8>,
    filled: usize,
    offset: usize,
    pos: u64,
    eof: bool,
    /// A read failed (as opposed to a clean EOF): the walk's totals are
    /// truncated evidence and must never be reported as a measurement.
    failed: bool,
}

impl<'a> FrameWalker<'a> {
    fn new(src: &'a mut dyn ReadSeek, start: u64) -> Result<Self, String> {
        src.seek(SeekFrom::Start(start))
            .map_err(|error| format!("seek to {start}: {error}"))?;
        Ok(Self {
            src,
            window: vec![0u8; 1 << 20],
            filled: 0,
            offset: 0,
            pos: start,
            eof: false,
            failed: false,
        })
    }

    /// Make at least `need` bytes available at the parse point; returns how
    /// many there are (fewer only at EOF or after a failed read, which sets
    /// `failed` so callers can tell the two apart).
    fn ensure(&mut self, need: usize) -> usize {
        loop {
            let available = self.filled.saturating_sub(self.offset);
            if available >= need || self.eof {
                return available;
            }
            if self.offset > 0 {
                self.window.copy_within(self.offset..self.filled, 0);
                self.pos += self.offset as u64;
                self.filled = available;
                self.offset = 0;
            }
            if self.filled == self.window.len() {
                return available;
            }
            match self.src.read(&mut self.window[self.filled..]) {
                Ok(0) => self.eof = true,
                Ok(n) => self.filled += n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => {
                    self.failed = true;
                    self.eof = true;
                }
            }
        }
    }

    fn advance(&mut self, n: usize) {
        self.offset += n;
        self.pos += n as u64;
    }

    fn header(&mut self) -> Option<[u8; 4]> {
        if self.ensure(4) < 4 {
            return None;
        }
        let mut header = [0u8; 4];
        header.copy_from_slice(&self.window[self.offset..self.offset + 4]);
        Some(header)
    }
}

/// Walk every Layer III frame from the walker's current position, calling
/// `on_frame(bytes_before, cumulative_after_ms)` per frame. Returns
/// `(frame_count, total_duration_ms)`; `bytes_before` is relative to the
/// walk's start.
fn scan_frames(walker: &mut FrameWalker<'_>, mut on_frame: impl FnMut(u64, f64)) -> (u64, f64) {
    let mut bytes: u64 = 0;
    let mut total_ms = 0.0f64;
    let mut frames = 0u64;
    while let Some(header) = walker.header() {
        let Some((length, duration)) = l3_frame(header) else {
            walker.advance(1);
            continue;
        };
        if walker.ensure(length as usize) < length as usize {
            break; // truncated final frame
        }
        total_ms += duration;
        frames += 1;
        on_frame(bytes, total_ms);
        bytes += length;
        walker.advance(length as usize);
    }
    (frames, total_ms)
}

/// The TOC this MP3 should have carried, measured from its own frames.
///
/// Media3 seeks a Xing file by interpolating the header's 100-entry TOC;
/// when that table does not describe the file (a concatenated encode),
/// every seek lands where the table says, not where the voice is. This
/// walk measures the byte offset at each percent of the true duration
/// and re-expresses it in the seeker's arithmetic, so patching those
/// 100 bytes on read makes the seeker land on the voice.
///
/// Errors are the point: a file that is not a Xing-headed Layer III MP3
/// gets no patch, never a guess.
pub fn corrected_xing_toc(source: &mut dyn ReadSeek) -> Result<XingToc, String> {
    let file_size = source
        .seek(SeekFrom::End(0))
        .map_err(|error| format!("measure file: {error}"))?;

    // Skip a leading ID3v2 tag; its size is a syncsafe integer.
    let mut head = [0u8; 10];
    source
        .seek(SeekFrom::Start(0))
        .and_then(|_| source.read_exact(&mut head))
        .map_err(|error| format!("read head: {error}"))?;
    let data_start: u64 = if &head[0..3] == b"ID3" {
        10 + ((u64::from(head[6] & 0x7F) << 21)
            | (u64::from(head[7] & 0x7F) << 14)
            | (u64::from(head[8] & 0x7F) << 7)
            | u64::from(head[9] & 0x7F))
    } else {
        0
    };

    // An ID3 MLLT frame would give Media3 a metadata seeker it prefers over
    // both the Xing seeker and the index seeker, so patching a file that
    // carries one would change nothing. Refuse (the scan is capped; a hit
    // anywhere in the tag is enough). Unpatched playback is unchanged.
    if data_start > 0 {
        let tag_len = data_start.min(2 * 1024 * 1024) as usize;
        let mut tag = vec![0u8; tag_len];
        source
            .seek(SeekFrom::Start(0))
            .and_then(|_| source.read_exact(&mut tag))
            .map_err(|error| format!("read ID3 tag: {error}"))?;
        if tag.windows(4).any(|window| window == b"MLLT") {
            return Err("the ID3 tag carries an MLLT seek table".to_owned());
        }
    }

    // Find the first Layer III frame and read its Xing header.
    let mut walker = FrameWalker::new(source, data_start)?;
    let (xing_offset, xing_len, version_bits, mono) = loop {
        let Some(header) = walker.header() else {
            return Err("no MPEG audio frame found".to_owned());
        };
        match l3_frame(header) {
            Some((length, _)) => {
                break (
                    walker.pos,
                    length,
                    (header[1] >> 3) & 0x03,
                    // Channel mode is the top two bits of the FOURTH header
                    // byte (MpegAudioUtil's `headerData >> 6`); the third
                    // byte's top bits are the bitrate index.
                    ((header[3] >> 6) & 0x03) == 0b11,
                );
            }
            None => walker.advance(1),
        }
    };
    if walker.ensure(xing_len as usize) < xing_len as usize {
        return Err("the Xing frame is truncated".to_owned());
    }
    let frame_start = walker.offset;
    let frame = &walker.window[frame_start..frame_start + xing_len as usize];
    let side = xing_side_offset(version_bits, mono);
    if frame.len() < side + 8 {
        return Err("the first frame is too short for a Xing header".to_owned());
    }
    let magic = &frame[side..side + 4];
    if magic == b"Info" {
        return Err("an Info (CBR) header carries no TOC to correct".to_owned());
    }
    if magic != b"Xing" {
        return Err("the first frame carries no Xing header".to_owned());
    }
    let u32_at = |at: usize| -> Option<u32> {
        frame
            .get(at..at + 4)
            .map(|bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let truncated = || "the Xing header is truncated".to_owned();
    let flags = u32_at(side + 4).ok_or_else(truncated)?;
    let mut cursor = side + 8;
    let has_frames = flags & 0x1 != 0;
    let has_bytes = flags & 0x2 != 0;
    let has_toc = flags & 0x4 != 0;
    if has_frames {
        cursor += 4;
    }
    let declared_bytes: Option<u64> = if has_bytes {
        let bytes = u64::from(u32_at(cursor).ok_or_else(truncated)?);
        cursor += 4;
        Some(bytes)
    } else {
        None
    };
    let toc_rel = cursor;
    // The splice writes 100 bytes at toc_offset on read. A header with no
    // TOC field (or too short to hold one) would have those bytes land in
    // whatever audio follows it — pure corruption risk for evidence the
    // index-seeking mechanism does not even read. Refuse instead.
    if !has_toc || frame.len() < toc_rel + 100 {
        return Err("the Xing header carries no TOC to correct".to_owned());
    }
    let mut original = [0u8; 100];
    original.copy_from_slice(&frame[toc_rel..toc_rel + 100]);
    let original_toc: Option<[u8; 100]> = Some(original);
    let toc_offset = xing_offset + toc_rel as u64;
    let magic_offset = xing_offset + side as u64;

    // The stream size Media3 will use: the declared size, clamped to the file.
    let remaining = file_size.saturating_sub(xing_offset);
    let data_size = match declared_bytes {
        Some(declared) if declared > 0 => declared.min(remaining),
        _ => remaining,
    };
    if data_size <= xing_len {
        return Err("the declared stream size is too small to seek".to_owned());
    }

    // Pass 1: the true duration and frame count.
    let mut walker = FrameWalker::new(source, xing_offset)?;
    let (frame_count, total_ms) = scan_frames(&mut walker, |_, _| {});
    if walker.failed {
        return Err("the file could not be read to its end".to_owned());
    }
    if frame_count < 2 || total_ms <= 0.0 {
        return Err("too few audio frames to measure".to_owned());
    }

    // Pass 2: the byte offset at each percent of that duration.
    let mut offsets = [0u64; 100];
    let mut next_percent = 1usize;
    let mut walker = FrameWalker::new(source, xing_offset)?;
    scan_frames(&mut walker, |bytes_before, cumulative_after| {
        while next_percent < 100 && cumulative_after >= total_ms * (next_percent as f64) / 100.0 {
            offsets[next_percent] = bytes_before;
            next_percent += 1;
        }
    });
    if walker.failed {
        return Err("the file could not be read to its end".to_owned());
    }
    while next_percent < 100 {
        offsets[next_percent] = data_size - 1;
        next_percent += 1;
    }

    let mut toc = [0u8; 100];
    for (entry, offset) in toc.iter_mut().zip(offsets.iter()) {
        let scaled = (offset * 256 + data_size / 2) / data_size;
        *entry = scaled.min(255) as u8;
    }
    toc[0] = 0;

    // How wrong the stored table's seek landings were, in content seconds:
    // the byte gap between stored and corrected at each node, over the
    // file's average byte rate.
    let max_shift_ms = match &original_toc {
        Some(original) => (1..100)
            .map(|i| {
                let stored = u64::from(original[i]) * data_size / 256;
                let gap = stored.abs_diff(offsets[i]);
                (gap as f64 * total_ms / data_size as f64) as i64
            })
            .max()
            .unwrap_or(0),
        None => 0,
    };

    Ok(XingToc {
        xing_offset,
        toc_offset,
        magic_offset,
        toc,
        original_toc,
        data_size,
        duration_ms: total_ms as i64,
        frame_count,
        max_shift_ms,
    })
}

#[cfg(test)]
mod xing_toc_tests {
    use std::io::Cursor;

    use super::*;

    /// MPEG1 Layer III bitrate index for a kbit/s value.
    fn bitrate_index(kbps: u16) -> u8 {
        [
            0u16, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ]
        .iter()
        .position(|candidate| *candidate == kbps)
        .unwrap() as u8
    }

    /// Build a synthetic MP3: an optional ID3 prefix, a Xing first frame at
    /// `xing_kbps`, then plain Layer III frames at `bitrates`. `channels` is
    /// the header's channel-mode field (0b00 stereo, 0b11 mono), which moves
    /// the side information the Xing header follows. Body bytes are zeros —
    /// the walk reads headers only.
    fn make_mp3_with(id3_size: usize, bitrates: &[u16], xing_kbps: u16, channels: u8) -> Vec<u8> {
        let frame_len =
            |kbps: u16| -> usize { (1152 / 8 * u64::from(kbps) * 1_000 / 44_100) as usize };
        let total_frames: u32 = bitrates.iter().map(|_| 1u32).sum();
        let mut body: Vec<u8> = Vec::new();
        let xing_len = frame_len(xing_kbps);
        let mut xing = vec![0u8; xing_len];
        xing[0] = 0xFF;
        xing[1] = 0xFB;
        xing[2] = bitrate_index(xing_kbps) << 4; // 44.1 kHz
        xing[3] = channels << 6;
        let side = xing_side_offset(0b11, channels == 0b11);
        xing[side..side + 4].copy_from_slice(b"Xing");
        xing[side + 4..side + 8].copy_from_slice(&0x7u32.to_be_bytes()); // frames+bytes+toc
        xing[side + 8..side + 12].copy_from_slice(&total_frames.to_be_bytes());
        let rest: usize = bitrates.iter().map(|kbps| frame_len(*kbps)).sum();
        let declared = (xing_len + rest) as u32;
        xing[side + 12..side + 16].copy_from_slice(&declared.to_be_bytes());
        // TOC deliberately all zero: the stored table is as wrong as can be.
        body.extend_from_slice(&xing);
        for kbps in bitrates {
            let len = frame_len(*kbps);
            let mut frame = vec![0u8; len];
            frame[0] = 0xFF;
            frame[1] = 0xFB;
            frame[2] = bitrate_index(*kbps) << 4;
            frame[3] = channels << 6;
            body.extend_from_slice(&frame);
        }
        if id3_size == 0 {
            return body;
        }
        let mut out = vec![0u8; 10 + id3_size];
        out[0..3].copy_from_slice(b"ID3");
        out[3] = 3;
        out[6] = ((id3_size >> 21) as u8) & 0x7F;
        out[7] = ((id3_size >> 14) as u8) & 0x7F;
        out[8] = ((id3_size >> 7) as u8) & 0x7F;
        out[9] = (id3_size as u8) & 0x7F;
        out.extend_from_slice(&body);
        out
    }

    /// The common shape: a 128 kbit/s stereo Xing frame.
    fn make_mp3(id3_size: usize, bitrates: &[u16]) -> Vec<u8> {
        make_mp3_with(id3_size, bitrates, 128, 0b00)
    }

    #[test]
    fn the_corrected_toc_places_each_percent_at_its_byte() {
        // 2,000 frames after the Xing frame, alternating 128/256 kbit/s:
        // percent by time is percent by frame count (every frame is
        // 1152 samples), half the file at each bitrate.
        let mut bitrates = vec![256u16; 1000];
        bitrates.extend(vec![128u16; 1000]);
        let bytes = make_mp3(0, &bitrates);
        let mut source = Cursor::new(bytes);
        let toc = corrected_xing_toc(&mut source).expect("walk");
        assert_eq!(toc.xing_offset, 0);
        // TOC starts after header(4) + side info(32) + magic(4) + flags(4)
        // + frames(4) + bytes(4) = 52.
        assert_eq!(toc.toc_offset, 52);
        assert_eq!(toc.magic_offset, 36);
        assert_eq!(toc.frame_count, 2001);
        assert_eq!(toc.toc[0], 0);
        // The middle percent must sit near the bitrate change: frame 1001
        // (the Xing frame plus 1000) begins at 417 + 1000*835 bytes.
        let middle_byte = 417u64 + 1000 * 835;
        let expected = (middle_byte * 256 / toc.data_size).min(255) as u8;
        let stored = toc.toc[50];
        assert!(
            (stored as i64 - expected as i64).abs() <= 1,
            "entry 50: stored {stored}, expected {expected}"
        );
        // The stored all-zero TOC is maximally wrong.
        assert!(toc.max_shift_ms > 20_000);
    }

    #[test]
    fn a_mono_xing_header_is_found_after_the_mono_side_info() {
        // Mono MPEG1 carries 21 bytes of side information, not 36. Reading
        // the channel bits from the bitrate byte refuses this common case.
        let bytes = make_mp3_with(0, &[128u16; 20], 128, 0b11);
        let mut source = Cursor::new(bytes);
        let toc = corrected_xing_toc(&mut source).expect("walk a mono file");
        assert_eq!(toc.magic_offset, 21);
        assert_eq!(toc.toc_offset, 21 + 16);
    }

    #[test]
    fn a_320k_stereo_xing_header_is_found_after_the_stereo_side_info() {
        // A 320 kbit/s first frame sets the bitrate byte's top bits to 0b11.
        // If the walk read channel mode from that byte it would call this
        // mono and look for the Xing magic 15 bytes early.
        let bytes = make_mp3_with(0, &[320u16; 20], 320, 0b00);
        let mut source = Cursor::new(bytes);
        let toc = corrected_xing_toc(&mut source).expect("walk a 320k stereo file");
        assert_eq!(toc.magic_offset, 36);
        assert_eq!(toc.toc_offset, 36 + 16);
    }

    #[test]
    fn the_side_info_offset_follows_media3s_rule() {
        // MpegAudioUtil.getXingOffset: MPEG1 36/21, MPEG2 and 2.5 21/13.
        assert_eq!(xing_side_offset(0b11, false), 36);
        assert_eq!(xing_side_offset(0b11, true), 21);
        assert_eq!(xing_side_offset(0b10, false), 21);
        assert_eq!(xing_side_offset(0b10, true), 13);
        assert_eq!(xing_side_offset(0b00, false), 21);
        assert_eq!(xing_side_offset(0b00, true), 13);
    }

    #[test]
    fn a_syncsafe_id3_prefix_shifts_the_offsets() {
        let bytes = make_mp3(1_234, &[128u16; 100]);
        let mut source = Cursor::new(bytes);
        let toc = corrected_xing_toc(&mut source).expect("walk");
        assert_eq!(toc.xing_offset, 10 + 1_234);
        assert_eq!(toc.toc_offset, 10 + 1_234 + 52);
        assert_eq!(toc.magic_offset, 10 + 1_234 + 36);
    }

    #[test]
    #[ignore]
    fn the_real_file_walks_and_its_toc_lands_on_the_voice() {
        let path = std::env::var("POCKETLIBRARY_CLOCK_FILE").unwrap_or_default();
        if path.is_empty() {
            return;
        }
        let mut file = std::fs::File::open(&path).unwrap();
        let toc = corrected_xing_toc(&mut file).expect("walk the real file");
        // The numbers below are only useful if they describe a plausible
        // walk: the Xing header sits inside the first frame, the table
        // follows it, and the file has real audio. Printing without this
        // would make a broken walk look like coverage.
        assert_eq!(toc.toc.len(), 100, "toc length");
        assert!(toc.data_size > 0, "data_size {}", toc.data_size);
        assert!(toc.frame_count > 1, "frame_count {}", toc.frame_count);
        assert!(toc.duration_ms > 60_000, "duration_ms {}", toc.duration_ms);
        assert!(
            toc.magic_offset >= toc.xing_offset && toc.magic_offset - toc.xing_offset <= 36,
            "magic {} is not inside the first frame at {}",
            toc.magic_offset,
            toc.xing_offset
        );
        assert!(
            toc.toc_offset >= toc.magic_offset + 16,
            "toc {} does not follow the Xing fields at {}",
            toc.toc_offset,
            toc.magic_offset
        );
        assert!(toc.max_shift_ms >= 0, "max_shift_ms {}", toc.max_shift_ms);
        println!(
            "xing_offset={} toc_offset={} data_size={} duration_ms={} frames={} max_shift_ms={}",
            toc.xing_offset,
            toc.toc_offset,
            toc.data_size,
            toc.duration_ms,
            toc.frame_count,
            toc.max_shift_ms
        );
        println!(
            "toc={}",
            toc.toc
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        if let Some(original) = &toc.original_toc {
            println!(
                "original_toc={}",
                original
                    .iter()
                    .map(|b| b.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
    }

    #[test]
    fn a_file_whose_tag_carries_mllt_gets_no_patch() {
        // Media3 prefers an MLLT metadata seeker over both the Xing seeker
        // and the index seeker, so patching this file would change nothing.
        let mut bytes = make_mp3(64, &[128u16; 20]);
        bytes[20..24].copy_from_slice(b"MLLT");
        let mut source = Cursor::new(bytes);
        let error = corrected_xing_toc(&mut source).expect_err("MLLT must be refused");
        assert!(error.contains("MLLT"), "unexpected refusal: {error}");
    }

    #[test]
    fn a_xing_header_without_a_toc_gets_no_patch() {
        // Flags 0 at offset 40 (no frames/bytes/TOC fields): there is no
        // table to splice into, and writing 100 bytes there would corrupt
        // the audio that follows the header.
        let mut bytes = make_mp3(0, &[128u16; 20]);
        bytes[40..44].copy_from_slice(&0u32.to_be_bytes());
        let mut source = Cursor::new(bytes);
        assert!(corrected_xing_toc(&mut source).is_err());
    }

    #[test]
    fn a_file_with_no_xing_gets_no_patch() {
        let mut bytes = vec![0u8; 417];
        bytes[0] = 0xFF;
        bytes[1] = 0xFB;
        bytes[2] = 9 << 4;
        let mut source = Cursor::new(bytes);
        assert!(corrected_xing_toc(&mut source).is_err());
    }
}
