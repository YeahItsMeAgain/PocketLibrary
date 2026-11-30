//! Decode one narration chapter to the PCM the aligner wants.
//!
//! Android hands us a real `std::fs::File` through SAF, so symphonia can seek
//! to a container chapter mark and decode only that chapter. Host checks may
//! use an absolute path. Nothing is accumulated into a whole-file buffer.

use std::path::Path;

use pocketlibrary_spine::align::AudioClip;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// The most audio one decode may hold in memory.
///
/// Decoding is the only place the aligner accumulates samples: a stereo 22-hour
/// container would be gigabytes, which is how a phone runs out of memory and
/// dies mid-transcription. Every caller passes a bounded window; this is the
/// backstop that turns a mistaken whole-book request into an error instead of
/// an allocation.
const MAX_DECODE_MS: i64 = 20 * 60 * 1000;

/// Decode `duration_ms` from `start_ms`. The caller owns cancellation at the
/// chapter boundary; decoding one chapter is bounded by the chapter length.
pub fn decode_chapter(
    app: &tauri::AppHandle,
    path: &str,
    start_ms: i64,
    duration_ms: i64,
) -> Result<AudioClip, String> {
    if duration_ms <= 0 {
        return Err(format!(
            "cannot decode {path}: the requested span has no length"
        ));
    }
    if duration_ms > MAX_DECODE_MS {
        return Err(format!(
            "cannot decode {} minutes at once; alignment takes one bounded window at a time",
            duration_ms / 60_000
        ));
    }
    let file = open_audio(app, path)?;
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    let mut hint = Hint::new();
    if !extension.is_empty() {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(
        Box::new(file),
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
        .map_err(|error| format!("probe {path}: {error}"))?;
    let mut format = probed.format;
    let (track_id, codec_params) = {
        let track = format
            .tracks()
            .iter()
            .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| format!("{path} has no decodable track"))?;
        (track.id, track.codec_params.clone())
    };
    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|error| format!("decoder for {path}: {error}"))?;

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
            .map_err(|error| format!("seek {start_ms} ms in {path}: {error}"))?;
    }

    let mut samples: Vec<f32> = Vec::new();
    let mut sample_buffer: Option<SampleBuffer<f32>> = None;
    let mut rate = codec_params.sample_rate.unwrap_or(44_100);
    let stop_after = if duration_ms > 0 {
        (duration_ms as u64).saturating_mul(rate as u64) / 1000
    } else {
        u64::MAX
    };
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
        return Err(format!("{path} produced no audio"));
    }
    Ok(AudioClip {
        sample_rate: rate,
        samples,
    })
}

#[cfg(target_os = "android")]
fn open_audio(app: &tauri::AppHandle, path: &str) -> Result<std::fs::File, String> {
    use tauri::Manager as _;
    use tauri_plugin_android_fs::AndroidFsExt as _;

    let api = app.state::<pocketlibrary_core::Api>();
    let token = api
        .library_folder()
        .map_err(|error| error.message)?
        .ok_or_else(|| "no library folder has been chosen".to_owned())?;
    let root = crate::parse_folder_token(&token);
    if !crate::grant_is_valid(app, &root) {
        return Err("the library folder is no longer accessible".to_owned());
    }
    let source = crate::SafSource::new(app.android_fs(), root);
    let uri = source
        .uri_for_path(path)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("{path} was not found in the library folder"))?;
    app.android_fs()
        .open_file_readable(&uri)
        .map_err(|error| format!("open {path}: {error}"))
}

#[cfg(not(target_os = "android"))]
fn open_audio(_app: &tauri::AppHandle, path: &str) -> Result<std::fs::File, String> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("audio decoding without SAF needs an absolute ALIGN_AUDIO_DIR path".to_owned());
    }
    std::fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))
}
