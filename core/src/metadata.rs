//! Embedded metadata and cover bytes for EPUB and PDF files.
//!
//! Extraction is deliberately forgiving: a file that cannot be opened at all is
//! rejected with a stable reason, while a readable file with thin metadata is
//! accepted and filled in from its filename. Online enrichment is deferred.

use std::io::Cursor;

use hayro::hayro_interpret::{InterpreterSettings, hayro_syntax::Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use rbook::Epub;

use crate::audio_chapters::{ParsedChapter, chapters_with_durations, chpl_marks};
use crate::models::{BookFormat, ScanIssueReason};

/// Metadata read from a file, before filename fallback is applied.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParsedMetadata {
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub series: Option<String>,
    pub language: Option<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub published_date: Option<String>,
    pub identifier: Option<String>,
    pub page_count: Option<i64>,
    /// The raw embedded cover image (PNG/JPEG) or a rendered PDF page.
    pub cover: Option<Vec<u8>>,
    /// Whether the cover bytes are an embedded image or a rendered page.
    pub cover_rendered: bool,
    /// How long an audio narration runs, from its container. `None` for text.
    pub duration_ms: Option<i64>,
    /// Chapter marks a single-file container declares. A folder of MP3s
    /// supplies its own list from the file names instead.
    pub chapters: Vec<ParsedChapter>,
}

/// Read metadata and a cover candidate from a book file.
///
/// The filename supplies `title` and `author` hints for fields the file leaves
/// empty; embedded values always win.
pub fn extract(
    format: BookFormat,
    bytes: &[u8],
    filename: &str,
) -> Result<ParsedMetadata, ScanIssueReason> {
    let hints = parse_filename(filename);
    let hint_title = hints
        .title
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty());
    let mut parsed = match format {
        BookFormat::Epub => parse_epub(bytes)?,
        BookFormat::Pdf => parse_pdf(bytes)?,
        BookFormat::Audio => parse_audio(bytes)?,
    };

    let embedded_title = parsed
        .title
        .as_deref()
        .map(clean_text)
        .filter(|value| !value.is_empty());
    parsed.title = match (embedded_title, hint_title) {
        (Some(embedded), Some(hint)) if filename_title_extends_short_embedded(&embedded, &hint) => {
            Some(hint)
        }
        (Some(embedded), _) => Some(embedded),
        (None, hint) => hint,
    };
    if parsed.authors.is_empty()
        && let Some(author) = hints.author
    {
        parsed.authors.push(author);
    }
    if parsed.published_date.is_none() {
        parsed.published_date = hints.year;
    }
    parsed.title = parsed
        .title
        .map(|value| clean_text(&value))
        .filter(|value| !value.is_empty());
    parsed.authors = parsed
        .authors
        .into_iter()
        .map(|value| clean_text(&value))
        .filter(|value| !value.is_empty())
        .collect();
    parsed.series = parsed.series.and_then(clean_optional);
    parsed.language = parsed.language.and_then(clean_optional);
    parsed.description = parsed
        .description
        .map(|value| clean_description(&value))
        .filter(|value| !value.is_empty());
    parsed.publisher = parsed.publisher.and_then(clean_optional);
    parsed.identifier = parsed.identifier.and_then(clean_optional);

    Ok(parsed)
}

fn clean_optional(value: String) -> Option<String> {
    let cleaned = clean_text(&value);
    (!cleaned.is_empty()).then_some(cleaned)
}

fn parse_epub(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    let epub = Epub::options()
        .skip_toc(true)
        .read(Cursor::new(bytes.to_vec()))
        .map_err(|_| ScanIssueReason::InvalidEpub)?;

    let metadata = epub.metadata();
    let mut parsed = ParsedMetadata {
        title: metadata.title().map(|title| title.value().to_owned()),
        authors: metadata
            .creators()
            .map(|creator| creator.value().to_owned())
            .collect(),
        series: metadata
            .by_property("belongs-to-collection")
            .next()
            .or_else(|| metadata.by_property("calibre:series").next())
            .map(|entry| entry.value().to_owned()),
        language: metadata.language().map(|value| value.value().to_owned()),
        description: metadata.description().map(|entry| entry.value().to_owned()),
        publisher: metadata
            .publishers()
            .next()
            .map(|entry| entry.value().to_owned()),
        published_date: metadata.published().map(|date| {
            let date = date.date();
            format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
        }),
        identifier: metadata
            .identifier()
            .or_else(|| metadata.identifiers().next())
            .map(|entry| entry.value().to_owned()),
        page_count: None,
        cover: epub
            .manifest()
            .cover_image()
            .and_then(|entry| entry.read_bytes().ok()),
        cover_rendered: false,
        duration_ms: None,
        chapters: Vec::new(),
    };

    // An extension-less EPUB 2 cover is common enough to be worth a second
    // look: the manifest property is the spec path, but a missing cover should
    // never stop the book from landing.
    if parsed.cover.is_none() {
        parsed.cover = epub
            .manifest()
            .images()
            .next()
            .and_then(|entry| entry.read_bytes().ok());
    }

    Ok(parsed)
}

fn parse_pdf(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    let info =
        lopdf::Document::load_metadata_mem(bytes).map_err(|_| ScanIssueReason::InvalidPdf)?;
    // Only the named junk cases are rejected; a real title is allowed to start
    // with "document" or mention a format.
    let filename_junk = |value: &str| {
        let lower = value.trim().to_ascii_lowercase();
        lower.is_empty() || lower == "untitled" || lower.starts_with("untitled ")
    };

    let publisher = custom_entry(&info, "Publisher");
    let series = custom_entry(&info, "Series");
    let language = custom_entry(&info, "Language");
    let identifier = custom_entry(&info, "Identifier");
    // `Microsoft Word - Draft.doc` is a producer artefact, not a title.
    let title = info.title.filter(|value| {
        !filename_junk(value)
            && !value
                .trim()
                .to_ascii_lowercase()
                .starts_with("microsoft word")
    });
    let authors = info
        .author
        .into_iter()
        .flat_map(|value| split_authors(&value))
        .collect();

    let (cover, cover_rendered) = match render_pdf_cover(bytes) {
        Some(cover) => (Some(cover), true),
        None => (None, false),
    };

    Ok(ParsedMetadata {
        title,
        authors,
        description: info.subject,
        published_date: info.creation_date.as_deref().and_then(pdf_year),
        publisher,
        identifier,
        series,
        language,
        page_count: Some(i64::from(info.page_count)),
        cover,
        cover_rendered,
        duration_ms: None,
        chapters: Vec::new(),
    })
}

/// Read what an audio container says about itself.
///
/// An `.m4b` is an ISO BMFF file: `ftyp` at the root, then `moov` holding an
/// `mvhd` (duration) and the sample entries, where a DRM'd file carries an
/// `encv`/`enca`/`drms` box. Tags are not read here; the filename supplies the
/// title and author, exactly as it does for a book with no embedded metadata.
fn parse_audio(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    if looks_like_mp3(bytes) {
        return parse_mp3(bytes);
    }
    parse_iso_bmff(bytes)
}

/// The MP4-container reader. An `.m4b` and `.m4a` land here; an MP3 set does
/// not, because its members are frame streams rather than boxes.
fn parse_iso_bmff(bytes: &[u8]) -> Result<ParsedMetadata, ScanIssueReason> {
    let mut has_ftyp = false;
    let mut duration_ms = None;
    let mut encrypted = false;
    let mut chapter_marks: Vec<(String, i64)> = Vec::new();

    let well_formed = for_each_box(bytes, |kind, body| {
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
fn for_each_box(data: &[u8], mut visit: impl FnMut([u8; 4], &[u8]) -> bool) -> bool {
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
                    return false;
                }
                let mut large = [0u8; 8];
                large.copy_from_slice(&data[cursor + 8..cursor + 16]);
                (16, u64::from_be_bytes(large) as usize)
            }
            other => (8, other),
        };
        if length < header || cursor + length > data.len() {
            return false;
        }
        if !visit(kind, &data[cursor + header..cursor + length]) {
            return false;
        }
        cursor += length;
    }
    cursor == data.len()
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

/// Look up a non-standard Info dictionary entry by name, case-insensitively.
fn custom_entry(info: &lopdf::PdfMetadata, name: &str) -> Option<String> {
    info.custom
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name.as_bytes()))
        .and_then(|(_, value)| match value {
            lopdf::Object::String(bytes, _) | lopdf::Object::Name(bytes) => {
                String::from_utf8(bytes.clone()).ok()
            }
            _ => None,
        })
}

/// Split a PDF author field on semicolons and the word `and`.
///
/// Commas are deliberately kept: `Le Guin, Ursula K.` is one author, not two.
fn split_authors(value: &str) -> Vec<String> {
    let mut authors = Vec::new();
    for chunk in value.split(';') {
        for part in split_on_word(chunk, "and") {
            let part = part.trim();
            if !part.is_empty() {
                authors.push(part.to_owned());
            }
        }
    }
    authors
}

/// Split on a whole word, case-insensitively, keeping the surrounding text.
fn split_on_word<'a>(value: &'a str, word: &str) -> Vec<&'a str> {
    let lower = value.to_ascii_lowercase();
    let needle = word.to_ascii_lowercase();
    let mut parts = Vec::new();
    let mut start = 0;
    while let Some(found) = lower[start..].find(&needle) {
        let at = start + found;
        let before_ok = at == 0
            || !lower[..at]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        let after = at + needle.len();
        let after_ok = after == lower.len()
            || !lower[after..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
        if before_ok && after_ok {
            parts.push(&value[start..at]);
            start = after;
        } else {
            start = at + needle.len();
        }
    }
    parts.push(&value[start..]);
    parts
}

/// Render a jacket-like page to a PNG at roughly 600 px wide.
///
/// PDF page one is often a text-only title page. Sample the first few pages
/// and choose the first one with substantial ink and colour, which is much
/// more likely to be the jacket than a wall of title-page text. If no page
/// looks jacket-like, keep page one so unusual PDFs still get a cover.
fn render_pdf_cover(bytes: &[u8]) -> Option<Vec<u8>> {
    const CANDIDATE_PAGES: usize = 4;
    const COVER_SCORE: f32 = 0.18;

    let pdf = Pdf::new(bytes.to_vec()).ok()?;
    let pages = pdf.pages();
    if pages.is_empty() {
        return None;
    }
    let index = (0..pages.len().min(CANDIDATE_PAGES))
        .find(|index| page_cover_score(&pages[*index]).is_some_and(|score| score >= COVER_SCORE))?;
    let page = &pages[index];
    let (width, _height) = page.render_dimensions();
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let scale = (600.0 / width).clamp(0.2, 4.0);
    let cache = RenderCache::new();
    let pixmap = render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    pixmap.into_png().ok()
}

/// Score how much a page looks like a printed jacket rather than a title page.
/// Colour carries most of the signal; ink stops an almost-blank page from
/// winning just because its few pixels are coloured.
fn page_cover_score(page: &hayro::hayro_syntax::page::Page<'_>) -> Option<f32> {
    const SAMPLE_WIDTH: f32 = 120.0;

    let (width, _height) = page.render_dimensions();
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let scale = (SAMPLE_WIDTH / width).clamp(0.02, 1.0);
    let cache = RenderCache::new();
    let pixmap = render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let data = pixmap.data_as_u8_slice();
    let mut sampled = 0u32;
    let mut ink = 0u32;
    let mut colour = 0u32;
    for pixel in data.as_chunks::<4>().0 {
        let (red, green, blue, alpha) = (pixel[0], pixel[1], pixel[2], pixel[3]);
        if alpha == 0 {
            continue;
        }
        sampled += 1;
        if u16::from(red) + u16::from(green) + u16::from(blue) < 720 {
            ink += 1;
        }
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        if max - min > 18 {
            colour += 1;
        }
    }
    let total = sampled.max(1) as f32;
    let ink_fraction = ink as f32 / total;
    let colour_fraction = colour as f32 / total;
    Some(ink_fraction * (0.35 + colour_fraction))
}

/// Pull a four-digit year out of a PDF `D:YYYY...` date.
fn pdf_year(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).take(4).collect();
    (digits.len() == 4).then_some(digits)
}

/// Hints parsed from a filename such as `Author - Title (Year).epub`.
#[derive(Debug, Default, PartialEq, Eq)]
struct FilenameHints {
    title: Option<String>,
    author: Option<String>,
    year: Option<String>,
}

/// The publication year carried by a filename such as `Author - Title (1991)`.
///
/// This is a better match signal for PDFs than their `CreationDate`, which is
/// the scan or export timestamp rather than the book's publication year.
pub(crate) fn filename_year(filename: &str) -> Option<i64> {
    parse_filename(filename).year?.parse().ok()
}

fn parse_filename(filename: &str) -> FilenameHints {
    let stem = filename
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(filename);
    let mut cleaned = stem.replace('_', " ");

    // Common acquisition junk that must not end up in a title.
    for junk in [
        "(z-lib.org)",
        "(z-lib)",
        "[z-lib.org]",
        "[libgen]",
        "(libgen)",
        "(annas-archive)",
        "[annas-archive]",
        "_annas_archive",
    ] {
        cleaned = replace_ignore_ascii_case(&cleaned, junk, " ");
    }
    cleaned = strip_trailing_brackets(&cleaned, '[');

    let (mut title_part, mut year) = (cleaned.trim().to_owned(), None);
    if let Some((before, inside)) = split_trailing_parenthetical(&title_part)
        && inside.len() == 4
        && inside.chars().all(|c| c.is_ascii_digit())
    {
        year = Some(inside.to_owned());
        title_part = before.trim().to_owned();
    }
    if let Some((before, inside)) = split_trailing_parenthetical(&title_part)
        && !inside.is_empty()
        && year.is_some()
    {
        title_part = before.trim().to_owned();
    }

    let (author, title) = match title_part.split_once(" - ") {
        Some((author, title)) if !author.trim().is_empty() && !title.trim().is_empty() => (
            Some(collapse_spaces(author)),
            strip_trailing_acquisition_words(title),
        ),
        _ => (None, strip_trailing_acquisition_words(&title_part)),
    };

    FilenameHints {
        title: (!title.is_empty()).then_some(title),
        author,
        year,
    }
}

/// Drop trailing acquisition markers such as `ebook` from a filename title.
///
/// Libgen rows often append a format word to the title. A lone title that is
/// itself the marker is kept, so a book genuinely named `Ebook` is untouched.
fn strip_trailing_acquisition_words(value: &str) -> String {
    let mut value = collapse_spaces(value);
    while let Some((before, last)) = value.rsplit_once(' ') {
        let word =
            last.trim_matches(|character: char| !character.is_alphanumeric() && character != '-');
        if word.eq_ignore_ascii_case("ebook") || word.eq_ignore_ascii_case("e-book") {
            value = before.trim_end().to_owned();
        } else {
            break;
        }
    }
    value
}

/// Whether a filename title clearly completes a suspiciously short embedded
/// title, as with an EPUB whose title is only `MAN` but whose filename says
/// `The Whisper Man`.
///
/// Embedded metadata stays authoritative unless it is a whole-word suffix of a
/// longer filename title and is at most two words long. That covers truncated
/// or suffix-only titles without letting a filename override a real one.
fn filename_title_extends_short_embedded(embedded: &str, hint: &str) -> bool {
    let embedded_words = embedded.split_whitespace().count();
    let hint_words = hint.split_whitespace().count();
    if embedded_words == 0 || embedded_words > 2 || hint_words <= embedded_words {
        return false;
    }

    let embedded = embedded.to_lowercase();
    let hint = hint.to_lowercase();
    if embedded == hint {
        return false;
    }
    let Some(prefix) = hint.strip_suffix(&embedded) else {
        return false;
    };
    prefix
        .chars()
        .next_back()
        .is_some_and(|character| !character.is_alphanumeric())
}

/// The title and author a filename offers for a narration.
///
/// Unpairing an audio file back into its own Book has no fresh container read,
/// so these filename hints are the only identity available.
pub(crate) struct FilenameIdentity {
    pub title: Option<String>,
    pub author: Option<String>,
}

pub(crate) fn filename_identity(path: &str) -> FilenameIdentity {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let hints = parse_filename(name);
    FilenameIdentity {
        title: hints
            .title
            .map(|title| clean_text(&title))
            .filter(|title| !title.is_empty()),
        author: hints
            .author
            .map(|author| clean_text(&author))
            .filter(|author| !author.is_empty()),
    }
}

/// The title a rescan should use for an already-indexed book, if the stored/// title is a truncated embedded title that the current filename completes.
///
/// Returns `None` for normal titles so a rescan never rewrites them.
pub(crate) fn repaired_filename_title(current_title: &str, filename: &str) -> Option<String> {
    let hint = parse_filename(filename).title?;
    title_from_hint(current_title, &hint)
}

/// Complete a short stored title from any trusted title hint, such as an
/// acquisition history row or a filename. Returns `None` when the hint does
/// not clearly extend the stored title.
pub(crate) fn title_from_hint(current_title: &str, hint: &str) -> Option<String> {
    let cleaned = clean_text(hint);
    let candidate = clean_text(&strip_trailing_acquisition_words(&cleaned));
    if candidate.is_empty() {
        return None;
    }
    let current = clean_text(current_title);
    filename_title_extends_short_embedded(&current, &candidate).then_some(candidate)
}

fn split_trailing_parenthetical(value: &str) -> Option<(&str, &str)> {
    let value = value.trim_end();
    if !value.ends_with(')') {
        return None;
    }
    let open = value.rfind('(')?;
    Some((&value[..open], &value[open + 1..value.len() - 1]))
}

fn strip_trailing_brackets(value: &str, open: char) -> String {
    let close = if open == '[' { ']' } else { ')' };
    let mut value = value.trim().to_owned();
    while value.ends_with(close) {
        let Some(start) = value.rfind(open) else {
            break;
        };
        value.truncate(start);
        value = value.trim_end().to_owned();
    }
    value
}

fn replace_ignore_ascii_case(haystack: &str, needle: &str, replacement: &str) -> String {
    let lower_haystack = haystack.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut result = String::with_capacity(haystack.len());
    let mut cursor = 0;
    while let Some(found) = lower_haystack[cursor..].find(&lower_needle) {
        let start = cursor + found;
        result.push_str(&haystack[cursor..start]);
        result.push_str(replacement);
        cursor = start + needle.len();
    }
    result.push_str(&haystack[cursor..]);
    result
}

fn collapse_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_text(value: &str) -> String {
    collapse_spaces(value)
}

/// Turn HTML-ish descriptions into a readable plain-text blurb.
fn clean_description(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut in_tag = false;
    for character in value.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    let decoded = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    collapse_spaces(&decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_hints_read_author_title_and_year() {
        assert_eq!(
            parse_filename("Ursula K. Le Guin - The Dispossessed (1974).epub"),
            FilenameHints {
                title: Some("The Dispossessed".to_owned()),
                author: Some("Ursula K. Le Guin".to_owned()),
                year: Some("1974".to_owned()),
            }
        );
        assert_eq!(
            parse_filename("Just A Title.pdf"),
            FilenameHints {
                title: Some("Just A Title".to_owned()),
                author: None,
                year: None,
            }
        );
    }

    #[test]
    fn acquisition_junk_is_stripped_from_filenames() {
        let hints = parse_filename("Author - Real Title (2001) [z-lib.org].epub");
        assert_eq!(hints.title.as_deref(), Some("Real Title"));
        assert_eq!(hints.author.as_deref(), Some("Author"));
        assert_eq!(hints.year.as_deref(), Some("2001"));
    }

    #[test]
    fn trailing_acquisition_words_are_stripped_from_filename_titles() {
        assert_eq!(
            parse_filename("Alex North - The Whisper Man ebook (2019).epub"),
            FilenameHints {
                title: Some("The Whisper Man".to_owned()),
                author: Some("Alex North".to_owned()),
                year: Some("2019".to_owned()),
            }
        );
        assert_eq!(
            parse_filename("Some Title e-book.epub"),
            FilenameHints {
                title: Some("Some Title".to_owned()),
                author: None,
                year: None,
            }
        );
    }

    #[test]
    fn pdf_authors_split_on_semicolons_and_and_but_not_commas() {
        assert_eq!(
            split_authors("Le Guin, Ursula K.; Ada Lovelace"),
            vec!["Le Guin, Ursula K.", "Ada Lovelace"]
        );
        assert_eq!(
            split_authors("Ursula K. Le Guin and Ada Lovelace"),
            vec!["Ursula K. Le Guin", "Ada Lovelace"]
        );
        assert_eq!(
            split_authors("Le Guin, Ursula K."),
            vec!["Le Guin, Ursula K."]
        );
    }

    #[test]
    fn descriptions_lose_markup_and_whitespace() {
        assert_eq!(
            clean_description("<p>A&nbsp;quiet&nbsp;<b>room</b>.</p>"),
            "A quiet room ."
        );
    }
}
