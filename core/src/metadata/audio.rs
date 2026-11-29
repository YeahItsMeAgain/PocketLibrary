//! Audio container metadata: ISO BMFF boxes and MPEG Layer III frames.
//!
//! An `.m4b`/`.m4a` is a box stream whose `moov` declares the duration; an
//! `.mp3` declares nothing and is a frame stream that has to be counted. Both
//! readers live here, apart from the EPUB/PDF and filename policy in the parent
//! module, because they share one box walker and one frame decoder.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{ParsedMetadata, with_filename_hints};
use crate::audio_chapters::{chapters_with_durations, chpl_marks};
use crate::models::ScanIssueReason;

/// Read what an audio container says from the first bytes of a file that is
/// longer than `bytes`.
///
/// A faststart `.m4b` puts `moov` in front of the media data, so the duration of
/// a file far larger than the slice is still in the slice. A box that runs past
/// the end is the expected cut here, where [`super::extract`] on a complete file
/// treats the same bytes as corruption. An MP3's duration is a frame count, so
/// it is left unset: the caller counts frames from the file itself.
pub fn extract_audio_prefix(bytes: &[u8], filename: &str) -> ParsedMetadata {
    let parsed = if looks_like_mp3(bytes) {
        ParsedMetadata::default()
    } else {
        parse_iso_bmff_inner(bytes, true).unwrap_or_default()
    };
    with_filename_hints(parsed, filename)
}

/// Read what an audio container says about itself.
///
/// An `.m4b` is an ISO BMFF file: `ftyp` at the root, then `moov` holding an
/// `mvhd` (duration) and the sample entries, where a DRM'd file carries an
/// `encv`/`enca`/`drms` box. Tags are not read here; the filename supplies the
/// title and author, exactly as it does for a book with no embedded metadata.
pub(super) fn parse_audio(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    if looks_like_mp3(bytes) {
        return parse_mp3(bytes);
    }
    parse_iso_bmff(bytes)
}

/// The MP4-container reader. An `.m4b` and `.m4a` land here; an MP3 set does
/// not, because its members are frame streams rather than boxes.
fn parse_iso_bmff(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    parse_iso_bmff_inner(bytes, false)
}

/// `allow_cut` accepts a box that runs past the end of `bytes`, which is what a
/// prefix of a longer file looks like. A complete file never allows it.
fn parse_iso_bmff_inner(bytes: &[u8], allow_cut: bool) -> Result<ParsedMetadata, ScanIssueReason> {
    let mut has_ftyp = false;
    let mut duration_ms = None;
    let mut encrypted = false;
    let mut chapter_marks: Vec<(String, i64)> = Vec::new();

    let well_formed = walk_boxes(bytes, |kind, body| {
        match &kind {
            b"ftyp" => has_ftyp = true,
            b"moov" => {
                for_each_box(body, |kind, body| {
                    match &kind {
                        b"mvhd" => duration_ms = mvhd_duration_ms(body),
                        b"trak" => encrypted |= holds_encryption(body, 0),
                        // Nero-style chapter lists live under `udta`; some
                        // writers put `chpl` directly in `moov`.
                        b"udta" | b"chpl" => {
                            let mut marks = Vec::new();
                            if kind == *b"chpl" {
                                marks = chpl_marks(body);
                            } else {
                                for_each_box(body, |kind, body| {
                                    if kind == *b"chpl" {
                                        marks = chpl_marks(body);
                                    }
                                    true
                                });
                            }
                            if !marks.is_empty() {
                                chapter_marks = marks;
                            }
                        }
                        _ => {}
                    }
                    true
                });
            }
            _ => {}
        }
        true
    });

    let well_formed = match well_formed {
        BoxWalk::Complete => true,
        BoxWalk::Cut => allow_cut,
        BoxWalk::Malformed => false,
    };
    if !well_formed || !has_ftyp {
        return Err(ScanIssueReason::InvalidAudio);
    }
    if encrypted {
        return Err(ScanIssueReason::DrmProtected);
    }

    Ok(ParsedMetadata {
        title: None,
        authors: Vec::new(),
        series: None,
        language: None,
        description: None,
        publisher: None,
        published_date: None,
        identifier: None,
        page_count: None,
        cover: None,
        cover_rendered: false,
        duration_ms,
        chapters: chapters_with_durations(chapter_marks, duration_ms),
    })
}

/// An MP3 starts with an ID3 tag or an MPEG frame header. Anything else is
/// offered to the MP4 reader, which refuses junk as invalid audio.
fn looks_like_mp3(bytes: &[u8]) -> bool {
    bytes.starts_with(b"ID3") || mp3_frame(bytes, 0).is_some()
}

/// Whether these bytes begin an MPEG Layer III stream rather than an MP4
/// container. The landing path uses this to tell a duration it can trust from a
/// head slice (an MP4's `moov`) from one it cannot (an MP3's frame count).
pub fn is_mp3(bytes: &[u8]) -> bool {
    looks_like_mp3(bytes)
}

/// The duration of an `.mp3`, counted frame by frame from the file itself.
///
/// An MP3 declares no duration: it is the sum of its frames, so a slice of the
/// file only ever describes the part it holds. Walking the frames by seeking
/// over each body costs a handful of reads per frame and no memory, which is
/// how a part too large to read whole still lands with the right length.
///
/// Returns `None` when the stream cannot be walked; the book then lands with an
/// unknown duration rather than a short one.
pub fn mp3_duration_path(path: &Path) -> std::io::Result<Option<i64>> {
    let mut file = std::fs::File::open(path)?;
    let mut header = [0u8; 10];
    let read = read_up_to(&mut file, &mut header)?;
    let Some(start) = mp3_id3_len(&header[..read]) else {
        return Ok(None);
    };
    file.seek(SeekFrom::Start(start as u64))?;

    let mut frames = 0u64;
    let mut samples = 0u64;
    let mut sample_rate = 0u32;
    let mut frame_header = [0u8; 4];
    loop {
        if read_up_to(&mut file, &mut frame_header)? < frame_header.len() {
            break;
        }
        let Some(frame) = mp3_frame(&frame_header, 0) else {
            break;
        };
        if sample_rate == 0 {
            sample_rate = frame.sample_rate;
        }
        frames += 1;
        samples += u64::from(frame.samples);
        file.seek(SeekFrom::Current(frame.length as i64 - 4))?;
    }
    if frames == 0 || sample_rate == 0 {
        return Ok(None);
    }
    Ok(i64::try_from(samples.saturating_mul(1000) / u64::from(sample_rate)).ok())
}

/// Fill `buffer` unless the file ends first; returns how many bytes arrived.
fn read_up_to(file: &mut std::fs::File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        let read = file.read(&mut buffer[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

/// How long a chapter MP3 runs, counted from its frames.
///
/// This reads the frame stream rather than trusting a VBR header, so a file
/// whose duration tag is missing still contributes its real length. ID3v2 at
/// the front is skipped; trailing tags and junk after the last complete frame
/// are ignored.
fn parse_mp3(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    let start = match mp3_id3_len(bytes) {
        Some(start) if start <= bytes.len() => start,
        Some(_) => return Err(ScanIssueReason::InvalidAudio),
        None => return Err(ScanIssueReason::InvalidAudio),
    };

    let mut at = start;
    let mut frames = 0u64;
    let mut samples = 0u64;
    let mut sample_rate = 0u32;

    while at + 4 <= bytes.len() {
        let Some(frame) = mp3_frame(bytes, at) else {
            break;
        };
        if at + frame.length > bytes.len() {
            break;
        }
        if sample_rate == 0 {
            sample_rate = frame.sample_rate;
        }
        frames += 1;
        // A stream with a changing rate is not a valid chapter; count its
        // frames at the first rate rather than inventing a second timeline.
        samples += u64::from(frame.samples);
        at += frame.length;
    }

    if frames == 0 || sample_rate == 0 {
        return Err(ScanIssueReason::InvalidAudio);
    }
    let duration_ms = i64::try_from(samples.saturating_mul(1000) / u64::from(sample_rate)).ok();

    Ok(ParsedMetadata {
        title: None,
        authors: Vec::new(),
        series: None,
        language: None,
        description: None,
        publisher: None,
        published_date: None,
        identifier: None,
        page_count: None,
        cover: None,
        cover_rendered: false,
        duration_ms,
        chapters: Vec::new(),
    })
}

/// The byte after an ID3v2 tag, or zero when there is no tag.
fn mp3_id3_len(bytes: &[u8]) -> Option<usize> {
    if !bytes.starts_with(b"ID3") {
        return Some(0);
    }
    if bytes.len() < 10 {
        return None;
    }
    let size = bytes[6..10].iter().fold(0usize, |value, byte| {
        (value << 7) | usize::from(byte & 0x7f)
    });
    let footer = usize::from(bytes[5] & 0x10 != 0) * 10;
    Some(10 + size + footer)
}

struct Mp3Frame {
    length: usize,
    samples: u16,
    sample_rate: u32,
}

/// Decode one MPEG Layer III frame header, or return `None` when these bytes
/// are not a frame. Layer I and II are not accepted: an `.mp3` in the library
/// is a Layer III stream.
fn mp3_frame(bytes: &[u8], at: usize) -> Option<Mp3Frame> {
    let header = bytes.get(at..at + 4)?;
    if header[0] != 0xff || header[1] & 0xe0 != 0xe0 {
        return None;
    }
    let version = (header[1] >> 3) & 0x03;
    let layer = (header[1] >> 1) & 0x03;
    let bitrate_index = (header[2] >> 4) & 0x0f;
    let rate_index = (header[2] >> 2) & 0x03;
    let padding = usize::from((header[2] >> 1) & 1);
    if version == 1 || layer != 1 || bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
        return None;
    }

    let bitrates: &[u32; 15] = if version == 3 {
        &[
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
        ]
    } else {
        &[8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0]
    };
    let sample_rates: &[u32; 3] = if version == 3 {
        &[44_100, 48_000, 32_000]
    } else if version == 2 {
        &[22_050, 24_000, 16_000]
    } else {
        &[11_025, 12_000, 8_000]
    };

    let bitrate = bitrates[usize::from(bitrate_index) - 1];
    let sample_rate = sample_rates[usize::from(rate_index)];
    let samples = if version == 3 { 1152u16 } else { 576u16 };
    // Layer III frame length in bytes, including the 4-byte header.
    let length =
        (usize::from(samples) / 8) * bitrate as usize * 1000 / sample_rate as usize + padding;
    (length >= 4).then_some(Mp3Frame {
        length,
        samples,
        sample_rate,
    })
}

/// Visit every ISO BMFF box in `data` in order. Returns false if the data is
/// not a well-formed box stream, which is what tells an audio file from junk.
/// How far a walk over a slice of boxes got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxWalk {
    /// The boxes filled the slice exactly.
    Complete,
    /// A box declared more bytes than the slice holds: the slice is a prefix.
    Cut,
    /// The boxes are malformed, not merely short.
    Malformed,
}

fn for_each_box(data: &[u8], visit: impl FnMut([u8; 4], &[u8]) -> bool) -> bool {
    walk_boxes(data, visit) == BoxWalk::Complete
}

/// Visit every complete box in `data`, reporting how the walk ended.
///
/// A caller that only needs a verdict uses [`for_each_box`]; the audio prefix
/// reader needs the difference between a file that ends mid-box and one whose
/// boxes are corrupt.
fn walk_boxes(data: &[u8], mut visit: impl FnMut([u8; 4], &[u8]) -> bool) -> BoxWalk {
    let mut cursor = 0usize;
    while cursor + 8 <= data.len() {
        let size = u32::from_be_bytes([
            data[cursor],
            data[cursor + 1],
            data[cursor + 2],
            data[cursor + 3],
        ]) as usize;
        let kind = [
            data[cursor + 4],
            data[cursor + 5],
            data[cursor + 6],
            data[cursor + 7],
        ];
        let (header, length) = match size {
            0 => (8, data.len() - cursor),
            1 => {
                if cursor + 16 > data.len() {
                    return BoxWalk::Cut;
                }
                let mut large = [0u8; 8];
                large.copy_from_slice(&data[cursor + 8..cursor + 16]);
                (16, u64::from_be_bytes(large) as usize)
            }
            other => (8, other),
        };
        if length < header {
            return BoxWalk::Malformed;
        }
        if cursor + length > data.len() {
            return BoxWalk::Cut;
        }
        if !visit(kind, &data[cursor + header..cursor + length]) {
            return BoxWalk::Malformed;
        }
        cursor += length;
    }
    if cursor == data.len() {
        BoxWalk::Complete
    } else {
        BoxWalk::Cut
    }
}

/// The `mvhd` duration in milliseconds, for version 0 and version 1 boxes.
fn mvhd_duration_ms(body: &[u8]) -> Option<i64> {
    let (timescale_at, duration_at, wide) = match body.first()? {
        0 => (12, 16, false),
        1 => (20, 24, true),
        _ => return None,
    };
    let timescale = u32::from_be_bytes(body.get(timescale_at..timescale_at + 4)?.try_into().ok()?);
    if timescale == 0 {
        return None;
    }
    let units = if wide {
        u64::from_be_bytes(body.get(duration_at..duration_at + 8)?.try_into().ok()?)
    } else {
        u64::from(u32::from_be_bytes(
            body.get(duration_at..duration_at + 4)?.try_into().ok()?,
        ))
    };
    // 0xFFFF_FFFF / 0xFFFF_FFFF_FFFF_FFFF means "unknown", not a duration.
    let unknown = if wide {
        units == u64::MAX
    } else {
        units == u64::from(u32::MAX)
    };
    if unknown {
        return None;
    }
    i64::try_from(units.saturating_mul(1000) / u64::from(timescale)).ok()
}

/// Whether a `trak` holds an encrypted sample entry, at any depth.
fn holds_encryption(data: &[u8], depth: usize) -> bool {
    if depth > 8 {
        return false;
    }
    let mut found = false;
    for_each_box(data, |kind, body| {
        if matches!(&kind, b"encv" | b"enca" | b"drms") {
            found = true;
            return true;
        }
        if holds_encryption(body, depth + 1) {
            found = true;
            return true;
        }
        true
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::extract;
    use crate::models::BookFormat;

    #[test]
    fn an_mp3s_duration_is_counted_from_the_file_itself() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("chapter.mp3");
        // An empty ID3v2 tag, then MPEG 2.5 Layer III frames of 72 bytes each.
        let mut bytes = Vec::from(*b"ID3\x03\x00\x00\x00\x00\x00\x00");
        let frames = 1_000i64;
        for _ in 0..frames {
            bytes.extend_from_slice(&[0xff, 0xe3, 0x18, 0x00]);
            bytes.extend_from_slice(&[0u8; 68]);
        }
        std::fs::write(&path, &bytes).expect("write");
        assert_eq!(
            mp3_duration_path(&path).expect("duration"),
            Some(frames * 72),
            "the whole stream, not a prefix of it"
        );
        assert_eq!(
            mp3_duration_path(&path).expect("duration"),
            parse_mp3(&bytes).expect("parse").duration_ms
        );

        let not_mp3 = dir.path().join("book.m4b");
        std::fs::write(&not_mp3, b"\x00\x00\x00\x18ftypM4B \0\0\0\0M4B mp42").expect("write");
        assert_eq!(mp3_duration_path(&not_mp3).expect("duration"), None);
    }

    #[test]
    fn a_prefix_of_a_faststart_m4b_still_reports_its_duration() {
        // `ftyp`, then `moov/mvhd` with a ten-minute duration, then an `mdat`
        // that declares more bytes than the slice holds, exactly what a head
        // read of a gigabyte-long narration looks like.
        let mvhd = {
            let mut body = vec![0u8; 20];
            body[12..16].copy_from_slice(&1_000u32.to_be_bytes());
            body[16..20].copy_from_slice(&600_000u32.to_be_bytes());
            iso_box(*b"mvhd", &body)
        };
        let moov = iso_box(*b"moov", &mvhd);
        let ftyp = iso_box(*b"ftyp", b"M4B \0\0\0\0M4B mp42");
        let mut head = [ftyp, moov].concat();
        let mut mdat_header = (4_000_000_000u32).to_be_bytes().to_vec();
        mdat_header.extend_from_slice(b"mdat");
        head.extend_from_slice(&mdat_header);

        assert!(
            extract(BookFormat::Audio, &head, "Book.m4b").is_err(),
            "a complete read refuses a cut box chain"
        );
        let prefix = extract_audio_prefix(&head, "An Author - Book.m4b");
        assert_eq!(prefix.duration_ms, Some(600_000));
        assert_eq!(prefix.title.as_deref(), Some("Book"));
        assert_eq!(prefix.authors, vec!["An Author".to_owned()]);
    }

    fn iso_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (8 + body.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(body);
        out
    }
}
