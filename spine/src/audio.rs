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
