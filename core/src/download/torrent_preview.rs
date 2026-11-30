//! The arithmetic behind a 60-second torrent audition.
//!
//! A preview is not a download: it reads a container's index and the opening
//! seconds of its media data, then builds one small, playable file in memory.
//! Two realities shape the ranges:
//!
//! * A faststart `.m4b` keeps `moov` in front; `ftyp`, `moov` and the first
//!   media bytes are enough.
//! * An `.m4b` written by a plain encoder keeps `moov` after `mdat`. The index
//!   is then only reachable at the tail, and every chunk offset in it points
//!   into the original media data. Moving `moov` in front means adding the
//!   length of `moov` to every `stco`/`co64` entry. The opening media bytes are
//!   still the only media bytes fetched.
//!
//! This module is pure: the engine hands it box headers and bytes, so the
//! range math and the offset rewrite are asserted offline. Nothing here opens
//! a socket, writes a file or knows what a torrent is.

#[cfg(test)]
use std::ops::Range;

/// Long enough to judge a narrator, short enough to stay a bounded read.
pub const PREVIEW_SECONDS: u32 = 60;
/// The clip is held as a base64 data URL in the WebView. A container index
/// larger than this is a reason to say no, not to build a 50 MB string.
pub const MAX_CLIP_BYTES: u64 = 16 * 1024 * 1024;
/// Roughly 60 seconds at the highest bitrate a source may claim.
const MAX_MEDIA_BYTES: u64 = 4 * 1024 * 1024;
/// Below this, a "preview" would be a click, not a sentence.
const MIN_MEDIA_BYTES: u64 = 512 * 1024;

/// A half-open byte range inside one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub len: u64,
}

impl ByteRange {
    #[cfg(test)]
    pub fn end(&self) -> u64 {
        self.start.saturating_add(self.len)
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// One ISO BMFF box header, enough to skip or fetch its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxHeader {
    /// Four ASCII bytes, or the closest valid UTF-8 lossy equivalent.
    pub kind: [u8; 4],
    pub start: u64,
    /// 8 for an ordinary box, 16 when it carries a 64-bit length.
    pub header_len: u64,
    /// The whole box, header included.
    pub len: u64,
}

impl BoxHeader {
    pub fn end(&self) -> u64 {
        self.start.saturating_add(self.len)
    }

    pub fn data_start(&self) -> u64 {
        self.start.saturating_add(self.header_len)
    }

    fn range(&self) -> ByteRange {
        ByteRange {
            start: self.start,
            len: self.len,
        }
    }
}

/// Read a box header from the first 16 bytes at `start`.
///
/// `file_len` is needed for the two forms that do not carry an explicit length:
/// `size == 0` means "to the end of the file", and an extended size is 64-bit.
pub fn parse_box_header(bytes: &[u8], start: u64, file_len: u64) -> Option<BoxHeader> {
    let head = bytes.get(..8)?;
    let size32 = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
    let kind = [head[4], head[5], head[6], head[7]];
    let (header_len, len) = match size32 {
        0 => (8, file_len.saturating_sub(start)),
        1 => {
            let wide = bytes.get(8..16)?;
            (16, u64::from_be_bytes(wide.try_into().ok()?))
        }
        size => (8, size),
    };
    if len < header_len || start.saturating_add(len) > file_len {
        return None;
    }
    Some(BoxHeader {
        kind,
        start,
        header_len,
        len,
    })
}

/// The bytes to read for a 60-second sample, from the source's own bitrate.
///
/// A page's bitrate can be wrong, so the window carries a 25% margin and is
/// bounded both ways. The piece scheduler downloads whole pieces anyway; this
/// is the read window, not a promise about network bytes.
pub fn media_window(bitrate_kbps: Option<u32>, seconds: u32) -> u64 {
    let rate = u64::from(bitrate_kbps.unwrap_or(128).clamp(32, 320));
    let seconds = u64::from(seconds.clamp(30, 120));
    (rate * 125 * seconds * 5 / 4).clamp(MIN_MEDIA_BYTES, MAX_MEDIA_BYTES)
}

/// The ID3v2 tag length at the start of an MP3, or 0 when there is none.
///
/// Keeping the tag in the clip is allowed, but skipping it means the 60-second
/// window is audio rather than a large cover image. Syncsafe bytes are seven
/// bits each; a corrupt value is treated as no tag.
pub fn id3_len(bytes: &[u8]) -> u64 {
    if bytes.len() < 10 || &bytes[..3] != b"ID3" {
        return 0;
    }
    let flags = bytes[5];
    let size = bytes[6..10]
        .iter()
        .fold(0u64, |value, byte| (value << 7) | u64::from(byte & 0x7f));
    let footer = if flags & 0x10 != 0 { 10 } else { 0 };
    10 + size + footer
}

/// True for the two byte patterns an MP3 can begin with.
pub fn looks_like_mp3(bytes: &[u8]) -> bool {
    bytes.starts_with(b"ID3") || mp3_frame(bytes)
}

fn mp3_frame(bytes: &[u8]) -> bool {
    let Some(head) = bytes.get(..4) else {
        return false;
    };
    head[0] == 0xff && head[1] & 0xe0 == 0xe0
}

/// Which pieces a range touches, as a half-open piece-index range.
///
/// The engine fetches whole pieces; this is what makes the cost of a tail
/// `moov` visible instead of pretending a byte range is free.
#[cfg(test)]
pub fn pieces_for(range: &ByteRange, piece_len: u64) -> Range<u64> {
    if range.len == 0 || piece_len == 0 {
        return 0..0;
    }
    let first = range.start / piece_len;
    let last = range.end().saturating_sub(1) / piece_len;
    first..last.saturating_add(1)
}

/// The whole pieces a range touches, including the partial pieces at its ends.
#[cfg(test)]
pub fn piece_bytes(range: &ByteRange, piece_len: u64) -> u64 {
    let pieces = pieces_for(range, piece_len);
    pieces
        .end
        .saturating_sub(pieces.start)
        .saturating_mul(piece_len)
}

/// How to build a playable MP4 from an index box and the opening media bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mp4Plan {
    /// `ftyp` (or everything before the first box we keep) in the source.
    pub ftyp: ByteRange,
    pub moov: ByteRange,
    pub mdat_header: ByteRange,
    /// The opening media bytes, starting at `mdat`'s body.
    pub media: ByteRange,
    /// Added to every chunk offset when `moov` moves in front of `mdat`.
    pub delta: i64,
}

impl Mp4Plan {
    /// The clip this plan assembles, before base64.
    pub fn clip_len(&self) -> u64 {
        self.ftyp.len + self.moov.len + self.mdat_header.len + self.media.len
    }
}

/// Build the plan for a non-fragmented MP4.
///
/// `moov` may sit before or after `mdat`. In both cases the clip is laid out as
/// `ftyp` + `moov` + `mdat`; when `moov` was in front and nothing moved, the
/// delta is zero. Padding boxes between the kept boxes are dropped.
pub fn plan_mp4(
    ftyp: BoxHeader,
    moov: BoxHeader,
    mdat: BoxHeader,
    file_len: u64,
    window: u64,
) -> Result<Mp4Plan, String> {
    let ftyp = ByteRange {
        start: 0,
        len: ftyp.end().min(file_len),
    };
    if ftyp.is_empty() {
        return Err("the file has no ftyp box to carry".to_owned());
    }
    if moov.end() > file_len {
        return Err("the moov box runs past the end of the file".to_owned());
    }
    let media_start = mdat.data_start();
    if media_start >= file_len {
        return Err("the media box has no data".to_owned());
    }
    let media_len = window
        .min(mdat.end().saturating_sub(media_start))
        .min(file_len.saturating_sub(media_start));
    if media_len == 0 {
        return Err("the media box has no data".to_owned());
    }
    let new_mdat_data = ftyp.len + moov.len + mdat.header_len;
    let old_mdat_data = mdat.data_start();
    let delta = i64::try_from(new_mdat_data)
        .ok()
        .and_then(|new| i64::try_from(old_mdat_data).ok().map(|old| new - old))
        .ok_or_else(|| "the container offsets are too large to move".to_owned())?;

    let plan = Mp4Plan {
        ftyp,
        moov: moov.range(),
        mdat_header: ByteRange {
            start: mdat.start,
            len: mdat.header_len,
        },
        media: ByteRange {
            start: media_start,
            len: media_len,
        },
        delta,
    };
    if plan.clip_len() > MAX_CLIP_BYTES {
        return Err(format!(
            "the container index and opening audio are {} bytes, over the {} byte preview ceiling",
            plan.clip_len(),
            MAX_CLIP_BYTES
        ));
    }
    Ok(plan)
}

/// Assemble the clip from the four ranges `plan_mp4` named.
///
/// The caller reads exactly those ranges; this function rewrites the `moov`
/// chunk offsets, truncates the `mdat` header to the bytes actually present,
/// and puts the boxes in playing order.
pub fn assemble_mp4(
    plan: &Mp4Plan,
    ftyp: &[u8],
    moov: &[u8],
    mdat_header: &[u8],
    media: &[u8],
) -> Result<Vec<u8>, String> {
    if ftyp.len() as u64 != plan.ftyp.len
        || moov.len() as u64 != plan.moov.len
        || mdat_header.len() as u64 != plan.mdat_header.len
        || media.len() as u64 != plan.media.len
    {
        return Err("the bytes read do not match the preview plan".to_owned());
    }
    let mut moov = moov.to_vec();
    let patched = shift_chunk_offsets(&mut moov, plan.delta)?;
    if patched == 0 {
        // A fragmented container has no stco/co64; its sample offsets live in
        // moof boxes. The engine falls back to a prefix copy for those.
        return Err("the container has no chunk-offset table".to_owned());
    }
    let mut mdat_header = mdat_header.to_vec();
    rewrite_mdat_size(&mut mdat_header, media.len() as u64)?;
    let total = ftyp.len() + moov.len() + mdat_header.len() + media.len();
    if total as u64 > MAX_CLIP_BYTES {
        return Err("the assembled preview is larger than the ceiling".to_owned());
    }
    let mut clip = Vec::with_capacity(total);
    clip.extend_from_slice(ftyp);
    clip.extend_from_slice(&moov);
    clip.extend_from_slice(&mdat_header);
    clip.extend_from_slice(media);
    Ok(clip)
}

/// Rewrite the first `mdat` size to the bytes the clip actually carries.
fn rewrite_mdat_size(header: &mut [u8], data_len: u64) -> Result<(), String> {
    if header.len() < 8 {
        return Err("the media box header is shorter than a box".to_owned());
    }
    let size32 = u32::from_be_bytes(header[..4].try_into().map_err(|_| "bad mdat size")?);
    let total = data_len
        .checked_add(header.len() as u64)
        .ok_or_else(|| "the media size overflowed".to_owned())?;
    match (size32, header.len()) {
        (1, len) if len >= 16 => {
            header[8..16].copy_from_slice(&total.to_be_bytes());
        }
        _ => {
            let small = u32::try_from(total)
                .map_err(|_| "the media is too large for a 32-bit box".to_owned())?;
            header[..4].copy_from_slice(&small.to_be_bytes());
        }
    }
    Ok(())
}

/// Add `delta` to every `stco`/`co64` offset inside a `moov` box.
///
/// Returns how many offset boxes were rewritten. A `moov` with none is not a
/// non-fragmented file this module knows how to place.
pub fn shift_chunk_offsets(moov: &mut [u8], delta: i64) -> Result<usize, String> {
    shift_box_offsets(moov, delta, 0)
}

fn shift_box_offsets(data: &mut [u8], delta: i64, depth: usize) -> Result<usize, String> {
    if depth > 12 {
        return Err("the container boxes are nested too deeply".to_owned());
    }
    let mut cursor = 0usize;
    let mut patched = 0usize;
    while cursor + 8 <= data.len() {
        let size32 = u32::from_be_bytes(
            data[cursor..cursor + 4]
                .try_into()
                .map_err(|_| "a box length could not be read")?,
        ) as usize;
        let kind = [
            data[cursor + 4],
            data[cursor + 5],
            data[cursor + 6],
            data[cursor + 7],
        ];
        let (header, size) = match size32 {
            0 => (8, data.len() - cursor),
            1 => {
                if cursor + 16 > data.len() {
                    return Err("an extended box length was cut short".to_owned());
                }
                let large = u64::from_be_bytes(
                    data[cursor + 8..cursor + 16]
                        .try_into()
                        .map_err(|_| "an extended box length could not be read")?,
                );
                let size = usize::try_from(large)
                    .map_err(|_| "an extended box length is too large".to_owned())?;
                (16, size)
            }
            other => (8, other),
        };
        if size < header || cursor + size > data.len() {
            return Err("a container box runs past its parent".to_owned());
        }
        let body = cursor + header;
        match &kind {
            b"stco" => {
                patch_offsets(&mut data[body..cursor + size], delta, 4)?;
                patched += 1;
            }
            b"co64" => {
                patch_offsets(&mut data[body..cursor + size], delta, 8)?;
                patched += 1;
            }
            // Only the sample-table path holds chunk offsets. Walking the
            // whole tree would also enter `meta`, whose body starts with
            // version/flags and is not a box sequence.
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
                patched += shift_box_offsets(&mut data[body..cursor + size], delta, depth + 1)?;
            }
            _ => {}
        }
        cursor += size;
    }
    if cursor != data.len() {
        return Err("a container had trailing bytes that are not a box".to_owned());
    }
    Ok(patched)
}

fn patch_offsets(body: &mut [u8], delta: i64, width: usize) -> Result<(), String> {
    if body.len() < 8 {
        return Err("a chunk-offset box is too short".to_owned());
    }
    let count = u32::from_be_bytes(
        body[4..8]
            .try_into()
            .map_err(|_| "a chunk-offset count could not be read")?,
    ) as usize;
    let needed = 8usize
        .checked_add(
            count
                .checked_mul(width)
                .ok_or_else(|| "a chunk-offset count overflowed".to_owned())?,
        )
        .ok_or_else(|| "a chunk-offset count overflowed".to_owned())?;
    if body.len() < needed {
        return Err("a chunk-offset table is shorter than its count".to_owned());
    }
    for index in 0..count {
        let at = 8 + index * width;
        match width {
            4 => {
                let old = u32::from_be_bytes(
                    body[at..at + 4]
                        .try_into()
                        .map_err(|_| "a chunk offset could not be read")?,
                ) as i64;
                let next = old
                    .checked_add(delta)
                    .filter(|value| *value >= 0 && *value <= i64::from(u32::MAX))
                    .ok_or_else(|| "a moved chunk offset does not fit the table".to_owned())?;
                body[at..at + 4].copy_from_slice(&(next as u32).to_be_bytes());
            }
            8 => {
                let old = u64::from_be_bytes(
                    body[at..at + 8]
                        .try_into()
                        .map_err(|_| "a chunk offset could not be read")?,
                ) as i128;
                let next = old
                    .checked_add(i128::from(delta))
                    .filter(|value| *value >= 0 && *value <= i128::from(u64::MAX))
                    .ok_or_else(|| "a moved chunk offset does not fit the table".to_owned())?;
                body[at..at + 8].copy_from_slice(&(next as u64).to_be_bytes());
            }
            _ => return Err("an unknown chunk-offset width".to_owned()),
        }
    }
    Ok(())
}

/// True when a `moov` carries `mvex`, which means the sample table is split
/// into `moof` fragments and the offsets are not in `stco`/`co64`.
pub fn is_fragmented(moov: &[u8]) -> bool {
    contain_box(moov, b"mvex", 0)
}

fn contain_box(data: &[u8], wanted: &[u8; 4], depth: usize) -> bool {
    if depth > 12 {
        return false;
    }
    let mut cursor = 0usize;
    while cursor + 8 <= data.len() {
        let size32 =
            u32::from_be_bytes(data[cursor..cursor + 4].try_into().unwrap_or([0; 4])) as usize;
        let kind = &data[cursor + 4..cursor + 8];
        let (header, size) = match size32 {
            0 => (8, data.len() - cursor),
            1 => {
                let Some(wide) = data.get(cursor + 8..cursor + 16) else {
                    return false;
                };
                let size = u64::from_be_bytes(wide.try_into().unwrap_or([0; 8]));
                let Ok(size) = usize::try_from(size) else {
                    return false;
                };
                (16, size)
            }
            other => (8, other),
        };
        if size < header || cursor + size > data.len() {
            return false;
        }
        if kind == wanted {
            return true;
        }
        if matches!(kind, b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl")
            && contain_box(&data[cursor + header..cursor + size], wanted, depth + 1)
        {
            return true;
        }
        cursor += size;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((8 + body.len()) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(body);
        out
    }

    fn stco(offsets: &[u32]) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 0];
        body.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
        for offset in offsets {
            body.extend_from_slice(&offset.to_be_bytes());
        }
        iso_box(*b"stco", &body)
    }

    fn co64(offsets: &[u64]) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 0];
        body.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
        for offset in offsets {
            body.extend_from_slice(&offset.to_be_bytes());
        }
        iso_box(*b"co64", &body)
    }

    fn moov_with(stbl: Vec<u8>) -> Vec<u8> {
        let stbl = iso_box(*b"stbl", &stbl);
        let minf = iso_box(*b"minf", &stbl);
        let mdia = iso_box(*b"mdia", &minf);
        let trak = iso_box(*b"trak", &mdia);
        iso_box(*b"moov", &trak)
    }

    fn box_header(bytes: &[u8], start: u64, file_len: u64) -> BoxHeader {
        parse_box_header(&bytes[start as usize..], start, file_len).expect("header")
    }

    #[test]
    fn a_window_is_bounded_and_carries_a_margin() {
        assert_eq!(media_window(Some(128), 60), 1_200_000);
        assert_eq!(media_window(Some(64), 60), 600_000);
        assert_eq!(media_window(Some(16), 60), MIN_MEDIA_BYTES);
        assert_eq!(media_window(Some(9_999), 60), 3_000_000);
        // A tiny window is raised to the 30-second floor, not to 15 seconds.
        assert_eq!(media_window(None, 15), 600_000);
    }

    #[test]
    fn id3_is_skipped_without_guessing_a_length() {
        let mut tag = b"ID3\x04\x00\x00".to_vec();
        tag.extend_from_slice(&[0, 0, 0x02, 0x01]); // syncsafe 257
        assert_eq!(id3_len(&tag), 10 + 257);
        assert_eq!(id3_len(b"ID3"), 0);
        assert_eq!(id3_len(b"\xff\xfb\x90\x00"), 0);
        assert!(looks_like_mp3(b"ID3\x04\x00\x00\x00\x00\x00\x00"));
        assert!(looks_like_mp3(b"\xff\xfb\x90\x00"));
        assert!(!looks_like_mp3(b"\x00\x00\x00\x18ftyp"));
    }

    #[test]
    fn a_range_touches_only_the_pieces_under_it() {
        let range = ByteRange {
            start: 512 * 1024 - 10,
            len: 20,
        };
        assert_eq!(pieces_for(&range, 512 * 1024), 0..2);
        assert_eq!(piece_bytes(&range, 512 * 1024), 1024 * 1024);
        let aligned = ByteRange {
            start: 0,
            len: 512 * 1024,
        };
        assert_eq!(pieces_for(&aligned, 512 * 1024), 0..1);
        let empty = ByteRange { start: 7, len: 0 };
        assert_eq!(pieces_for(&empty, 512 * 1024), 0..0);
    }

    #[test]
    fn a_faststart_plan_keeps_the_file_start_and_has_no_delta() {
        // ftyp | moov | mdat
        let ftyp = iso_box(*b"ftyp", b"M4B \0\0\0\0M4B mp42");
        let moov = iso_box(*b"moov", b"");
        let mdat = iso_box(*b"mdat", &[0u8; 100]);
        let mut file = ftyp.clone();
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
        let len = file.len() as u64;
        let plan = plan_mp4(
            box_header(&file, 0, len),
            box_header(&file, ftyp.len() as u64, len),
            box_header(&file, (ftyp.len() + moov.len()) as u64, len),
            len,
            40,
        )
        .expect("plan");
        assert_eq!(
            plan.ftyp,
            ByteRange {
                start: 0,
                len: ftyp.len() as u64
            }
        );
        assert_eq!(plan.delta, 0);
        assert_eq!(plan.media.start, (ftyp.len() + moov.len() + 8) as u64);
        assert_eq!(plan.media.len, 40);
        assert_eq!(plan.clip_len(), (ftyp.len() + moov.len() + 8 + 40) as u64);
    }

    #[test]
    fn an_end_moov_plan_reads_the_tail_and_moves_the_chunk_table() {
        // ftyp (32) | free (8) | mdat (8 + 100) | moov (8)
        let ftyp = iso_box(*b"ftyp", b"M4B \0\0\0\0M4B mp42");
        let free = iso_box(*b"free", b"");
        let mdat = iso_box(*b"mdat", &[0u8; 100]);
        let moov = iso_box(*b"moov", b"");
        let mut file = ftyp.clone();
        file.extend_from_slice(&free);
        file.extend_from_slice(&mdat);
        file.extend_from_slice(&moov);
        let len = file.len() as u64;
        let moov_at = (ftyp.len() + free.len() + mdat.len()) as u64;
        let plan = plan_mp4(
            box_header(&file, 0, len),
            box_header(&file, moov_at, len),
            box_header(&file, (ftyp.len() + free.len()) as u64, len),
            len,
            40,
        )
        .expect("plan");
        // The clip drops `free`; ftyp + moov happens to equal the old offset.
        assert_eq!(plan.delta, 0);
        assert_eq!(plan.media.start, (ftyp.len() + moov.len() + 8) as u64);
        assert_eq!(
            plan.moov,
            ByteRange {
                start: moov_at,
                len: 8
            }
        );
    }

    #[test]
    fn moving_moov_shifts_every_stco_and_co64_entry() {
        let mut moov = moov_with([stco(&[100, 200, 300]), co64(&[100, 200])].concat());
        let patched = shift_chunk_offsets(&mut moov, 50).expect("shift");
        assert_eq!(patched, 2);
        let text = String::from_utf8_lossy(&moov);
        assert!(text.contains("stco"));
        // Read the two tables back by walking the known layout.
        let stco_at = find_box(&moov, b"stco").expect("stco");
        let body = &moov[stco_at + 8..];
        assert_eq!(
            [150u32, 250, 350],
            [
                u32::from_be_bytes(body[8..12].try_into().unwrap()),
                u32::from_be_bytes(body[12..16].try_into().unwrap()),
                u32::from_be_bytes(body[16..20].try_into().unwrap()),
            ]
        );
        let co64_at = find_box(&moov, b"co64").expect("co64");
        let body = &moov[co64_at + 8..];
        assert_eq!(
            [150u64, 250],
            [
                u64::from_be_bytes(body[8..16].try_into().unwrap()),
                u64::from_be_bytes(body[16..24].try_into().unwrap()),
            ]
        );
    }

    #[test]
    fn a_negative_shift_is_allowed_but_not_below_zero() {
        let mut moov = moov_with(stco(&[100]));
        shift_chunk_offsets(&mut moov, -100).expect("zero");
        assert!(shift_chunk_offsets(&mut moov, -1).is_err());
    }

    #[test]
    fn assembling_puts_moov_before_mdat_and_truncates_its_size() {
        let ftyp = iso_box(*b"ftyp", b"M4B \0\0\0\0M4B mp42");
        let mut stbl = stco(&[100, 200]);
        stbl = iso_box(*b"stbl", &stbl);
        let minf = iso_box(*b"minf", &stbl);
        let mdia = iso_box(*b"mdia", &minf);
        let trak = iso_box(*b"trak", &mdia);
        let moov = iso_box(*b"moov", &trak);
        let mdat = iso_box(*b"mdat", &[0u8; 100]);
        // keep the last 40 bytes of mdat, at offset 32+moov+8
        let plan = Mp4Plan {
            ftyp: ByteRange {
                start: 0,
                len: ftyp.len() as u64,
            },
            moov: ByteRange {
                start: 0,
                len: moov.len() as u64,
            },
            mdat_header: ByteRange { start: 0, len: 8 },
            media: ByteRange { start: 0, len: 40 },
            delta: 50,
        };
        let clip = assemble_mp4(&plan, &ftyp, &moov, &mdat[..8], &[7u8; 40]).expect("clip");
        assert_eq!(&clip[..4], &(ftyp.len() as u32).to_be_bytes());
        assert_eq!(&clip[4..8], b"ftyp");
        let moov_at = ftyp.len();
        assert_eq!(&clip[moov_at + 4..moov_at + 8], b"moov");
        let mdat_at = moov_at + moov.len();
        assert_eq!(&clip[mdat_at + 4..mdat_at + 8], b"mdat");
        assert_eq!(
            u32::from_be_bytes(clip[mdat_at..mdat_at + 4].try_into().unwrap()),
            48
        );
        // stco values moved by 50.
        let stco_at = find_box(&clip, b"stco").expect("stco");
        let body = &clip[stco_at + 8..];
        assert_eq!(u32::from_be_bytes(body[8..12].try_into().unwrap()), 150);
        assert_eq!(u32::from_be_bytes(body[12..16].try_into().unwrap()), 250);
    }

    #[test]
    fn a_container_without_a_chunk_table_is_not_relocated() {
        let ftyp = iso_box(*b"ftyp", b"M4B \0\0\0\0M4B mp42");
        let moov = iso_box(*b"moov", b"");
        let mdat = iso_box(*b"mdat", &[0u8; 100]);
        let mut file = ftyp.clone();
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
        let len = file.len() as u64;
        let plan = plan_mp4(
            box_header(&file, 0, len),
            box_header(&file, ftyp.len() as u64, len),
            box_header(&file, (ftyp.len() + moov.len()) as u64, len),
            len,
            10,
        )
        .expect("plan");
        let error = assemble_mp4(&plan, &ftyp, &moov, &[0u8; 8], &[0u8; 10]).expect_err("no stco");
        assert!(error.contains("chunk-offset"));
    }

    #[test]
    fn a_fragmented_moov_is_recognised() {
        let mvex = iso_box(*b"mvex", b"");
        let moov = iso_box(*b"moov", &mvex);
        assert!(is_fragmented(&moov));
        let plain = iso_box(*b"moov", &iso_box(*b"trak", b""));
        assert!(!is_fragmented(&plain));
    }

    fn find_box(data: &[u8], wanted: &[u8; 4]) -> Option<usize> {
        let mut cursor = 0usize;
        while cursor + 8 <= data.len() {
            let size = u32::from_be_bytes(data[cursor..cursor + 4].try_into().ok()?) as usize;
            let kind = &data[cursor + 4..cursor + 8];
            if kind == wanted {
                return Some(cursor);
            }
            if size < 8 || cursor + size > data.len() {
                return None;
            }
            if matches!(kind, b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl")
                && let Some(found) = find_box(&data[cursor + 8..cursor + size], wanted)
            {
                // Tests only need the offset inside the nested body; the
                // assertions read from that body, not from the file start.
                return Some(cursor + 8 + found);
            }
            cursor += size;
        }
        None
    }
}
