//! The one answer to "is this image a usable Jacket?".
//!
//! A caller hands over bytes, names the [`Policy`] it is asking under and says
//! what type the transport declared. The gate sniffs the magic, decodes only as
//! far as that policy needs, refuses animation where it matters, applies the
//! policy's size and ratio rules, and returns either the bytes to keep (fitted
//! JPEG or the original preview) or the reason it refused.
//!
//! Every threshold lives in [`rules`]: one row per policy, no second copy.
//! Fetching, caching and storage stay with the callers.

use std::borrow::Cow;
use std::io::Cursor;

use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, Rgb, RgbImage};

/// Fitted Jackets are 600x900 JPEGs at this quality.
pub(crate) const COVER_WIDTH: u32 = 600;
pub(crate) const COVER_HEIGHT: u32 = 900;
const COVER_QUALITY: u8 = 80;
/// A hard ceiling for any Jacket response, before any decode.
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;

const PLATE: Rgb<u8> = Rgb([26, 13, 28]);
/// The ratio band every Jacket is expected to sit in.
const MIN_RATIO: f64 = 1.25;
const MAX_RATIO: f64 = 1.9;

/// Which caller is asking, and therefore which rules apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Policy {
    /// Automatic enrichment: the strict online gate.
    Automatic,
    /// The cover chooser: low-resolution and off-ratio images are accepted
    /// with a warning the reader must acknowledge.
    Manual,
    /// A Libgen search result preview, at one of its two sizes.
    Preview(PreviewSize),
}

/// The two preview shapes: the row thumbnail and the sheet's full jacket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreviewSize {
    Thumb,
    Full,
}

/// A usable image, with the bytes the caller should keep.
#[derive(Debug)]
pub(crate) struct Jacket<'a> {
    /// A fitted JPEG for the policies that store a normalised cover, or the
    /// caller's own bytes for a preview that must stay as the mirror sent it.
    pub bytes: Cow<'a, [u8]>,
    /// The source image's dimensions, before any fitting.
    pub width: u32,
    pub height: u32,
    /// Set when the policy admits the image but the reader must be warned.
    pub warning: Option<String>,
}

/// Why an image was not usable as a Jacket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CoverRejection {
    Empty,
    TooLarge,
    UnsupportedFormat,
    /// The body stopped before its own trailer, so the fetch was cut off.
    Incomplete,
    Animated,
    Corrupt,
    TooSmall {
        width: u32,
        height: u32,
    },
    Landscape {
        width: u32,
        height: u32,
    },
}

impl CoverRejection {
    /// Calm, specific copy for the UI. No URL or provider details leak here.
    pub fn message(&self) -> &'static str {
        match self {
            Self::Empty => "The cover image was empty.",
            Self::TooLarge => "The cover image was too large to use safely.",
            Self::UnsupportedFormat => "That file is not a supported cover image.",
            Self::Incomplete => "The cover image did not arrive in one piece.",
            Self::Animated => "Animated images cannot be used as a cover.",
            Self::Corrupt => "The cover image was damaged and could not be read.",
            Self::TooSmall { .. } => "The cover image was too small to use.",
            Self::Landscape { .. } => "That cover is landscape rather than a jacket.",
        }
    }
}

/// How far the policy needs the image decoded.
#[derive(Debug, Clone, Copy)]
enum Decode {
    /// Fully decode, so dimensions are trustworthy and animation is visible.
    Full,
    /// Read the header alone; the preview is not re-encoded.
    Header,
}

/// What an off-ratio image means to this policy.
#[derive(Debug, Clone, Copy)]
enum Ratio {
    Reject,
    Warn,
    Ignore,
}

/// What the caller keeps.
#[derive(Debug, Clone, Copy)]
enum Output {
    /// Fit inside 600x900 and re-encode as JPEG.
    Normalised,
    /// Hand the original bytes back untouched.
    AsIs,
}

/// One policy's rules. This is the only place the thresholds are written down.
struct Rules {
    min_width: u32,
    min_height: u32,
    /// Must the magic sniff as a Jacket format before decoding?
    sniff: bool,
    /// Is animation refused?
    animation: bool,
    decode: Decode,
    ratio: Ratio,
    /// After the minimum, below what size does the reader get a soft warning?
    soft_below: Option<(u32, u32)>,
    /// Must the transport's declared type name a Jacket image?
    declared: bool,
    output: Output,
}

/// The one table: automatic, manual and both preview sizes.
fn rules(policy: Policy) -> Rules {
    match policy {
        Policy::Automatic => Rules {
            min_width: 300,
            min_height: 450,
            sniff: true,
            animation: true,
            decode: Decode::Full,
            ratio: Ratio::Reject,
            soft_below: None,
            declared: true,
            output: Output::Normalised,
        },
        Policy::Manual => Rules {
            min_width: 200,
            min_height: 300,
            sniff: false,
            animation: true,
            decode: Decode::Full,
            ratio: Ratio::Warn,
            soft_below: Some((300, 450)),
            declared: false,
            output: Output::Normalised,
        },
        Policy::Preview(PreviewSize::Thumb) => Rules {
            min_width: 40,
            min_height: 40,
            sniff: true,
            animation: false,
            decode: Decode::Header,
            ratio: Ratio::Ignore,
            soft_below: None,
            declared: false,
            output: Output::AsIs,
        },
        Policy::Preview(PreviewSize::Full) => Rules {
            // The same floor the manual chooser uses: the automatic gate's
            // 300px width refuses real 292x500 jackets that preview perfectly.
            min_width: 200,
            min_height: 300,
            sniff: true,
            animation: false,
            decode: Decode::Header,
            ratio: Ratio::Ignore,
            soft_below: None,
            declared: false,
            output: Output::AsIs,
        },
    }
}

/// Admit `bytes` under `policy`.
///
/// `declared` is the transport's `Content-Type`, when the caller read one. Only
/// the automatic policy checks it; a missing type is not a refusal.
pub(crate) fn admit<'a>(
    bytes: &'a [u8],
    policy: Policy,
    declared: Option<&str>,
) -> Result<Jacket<'a>, CoverRejection> {
    let rules = rules(policy);
    if bytes.is_empty() {
        return Err(CoverRejection::Empty);
    }
    if bytes.len() > MAX_BYTES {
        return Err(CoverRejection::TooLarge);
    }
    if rules.declared && !declared_is_jacket(declared) {
        return Err(CoverRejection::UnsupportedFormat);
    }
    let mime = sniff(bytes);
    if rules.sniff && mime.is_none() {
        return Err(CoverRejection::UnsupportedFormat);
    }

    let (width, height, decoded) = match rules.decode {
        Decode::Full => {
            if rules.animation && animated(bytes, mime) {
                return Err(CoverRejection::Animated);
            }
            let image = image::load_from_memory(bytes).map_err(|_| CoverRejection::Corrupt)?;
            (image.width(), image.height(), Some(image))
        }
        Decode::Header => {
            if !is_complete(bytes) {
                return Err(CoverRejection::Incomplete);
            }
            let (width, height) = image_dimensions(bytes).ok_or(CoverRejection::Corrupt)?;
            (width, height, None)
        }
    };

    if width < rules.min_width || height < rules.min_height {
        return Err(CoverRejection::TooSmall { width, height });
    }
    let jacket_shaped = (MIN_RATIO..=MAX_RATIO).contains(&(f64::from(height) / f64::from(width)));
    let warning = match rules.ratio {
        Ratio::Reject if !jacket_shaped => {
            return Err(CoverRejection::Landscape { width, height });
        }
        Ratio::Warn if !jacket_shaped => Some(format!(
            "This image is {width}×{height} and not jacket-shaped. It will be fitted with a plain border."
        )),
        Ratio::Warn
            if rules.soft_below.is_some_and(|(soft_width, soft_height)| {
                width < soft_width || height < soft_height
            }) =>
        {
            Some(format!(
                "This image is only {width}×{height}. It may look soft on a large screen."
            ))
        }
        _ => None,
    };

    let bytes = match rules.output {
        Output::Normalised => {
            let image = decoded.ok_or(CoverRejection::Corrupt)?;
            Cow::Owned(fit(image).ok_or(CoverRejection::Corrupt)?)
        }
        Output::AsIs => Cow::Borrowed(bytes),
    };
    Ok(Jacket {
        bytes,
        width,
        height,
        warning,
    })
}

/// Fit and re-encode image bytes as a JPEG Jacket. Returns `None` when the
/// bytes are not a decodable image.
pub(crate) fn normalise(bytes: &[u8]) -> Option<Vec<u8>> {
    fit(image::load_from_memory(bytes).ok()?)
}

/// Fit an already decoded image inside the 600x900 plate and encode it.
pub(crate) fn fit(image: DynamicImage) -> Option<Vec<u8>> {
    let fitted = image.resize(
        COVER_WIDTH,
        COVER_HEIGHT,
        image::imageops::FilterType::Lanczos3,
    );
    // Preserve the artwork: centre it on a neutral plate instead of cropping.
    let mut plate = RgbImage::from_pixel(COVER_WIDTH, COVER_HEIGHT, PLATE);
    let x = (COVER_WIDTH.saturating_sub(fitted.width())) / 2;
    let y = (COVER_HEIGHT.saturating_sub(fitted.height())) / 2;
    image::imageops::overlay(&mut plate, &fitted.to_rgb8(), i64::from(x), i64::from(y));
    encode_jpeg(&DynamicImage::ImageRgb8(plate))
}

/// Encode a decoded image as a JPEG Jacket.
pub(crate) fn encode_jpeg(image: &DynamicImage) -> Option<Vec<u8>> {
    let rgb = image.to_rgb8();
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, COVER_QUALITY);
    encoder.encode_image(&DynamicImage::ImageRgb8(rgb)).ok()?;
    Some(out)
}

/// A data URL for bytes, sniffing the type the same way the gate does.
pub(crate) fn data_url(bytes: &[u8]) -> String {
    let mime = sniff(bytes).map_or("application/octet-stream", Mime::as_str);
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mime {
    Jpeg,
    Png,
    Webp,
}

impl Mime {
    fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }
}

/// The one magic table.
fn sniff(bytes: &[u8]) -> Option<Mime> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        Some(Mime::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(Mime::Png)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(Mime::Webp)
    } else {
        None
    }
}

fn declared_is_jacket(declared: Option<&str>) -> bool {
    let Some(declared) = declared else {
        return true;
    };
    let declared = declared.trim().to_ascii_lowercase();
    declared.is_empty()
        || declared.starts_with("image/jpeg")
        || declared.starts_with("image/jpg")
        || declared.starts_with("image/png")
        || declared.starts_with("image/webp")
}

fn animated(bytes: &[u8], mime: Option<Mime>) -> bool {
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return true;
    }
    match mime {
        Some(Mime::Png) => bytes.windows(4).any(|window| window == b"acTL"),
        Some(Mime::Webp) => bytes.windows(4).any(|window| window == b"ANIM"),
        _ => false,
    }
}

/// The dimensions in an image header, without decoding the pixels.
fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Reject bodies that were cut off mid-stream.
///
/// A truncated JPEG still yields header dimensions, so the trailer is the
/// honest completeness check. Unknown formats are refused.
fn is_complete(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let end = bytes
            .iter()
            .rposition(|byte| !byte.is_ascii_whitespace())
            .map(|index| index + 1)
            .unwrap_or(0);
        end >= 4 && bytes[end - 2] == 0xFF && bytes[end - 1] == 0xD9
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        bytes.ends_with(b"IEND\xaeB`\x82")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        let Some(size) = bytes
            .get(4..8)
            .and_then(|field| <[u8; 4]>::try_from(field).ok())
        else {
            return false;
        };
        u32::from_le_bytes(size) as usize + 8 <= bytes.len()
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One independent expectation per policy, so a single table can hold the
    /// whole disagreement between automatic, manual and preview.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Expected {
        Pass,
        Warn,
        Empty,
        TooLarge,
        UnsupportedFormat,
        Incomplete,
        Animated,
        Corrupt,
        TooSmall,
        Landscape,
    }

    struct Case {
        name: &'static str,
        bytes: Vec<u8>,
        automatic: Expected,
        manual: Expected,
        preview: Expected,
        thumb: Expected,
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image =
            DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb([190, 80, 60])));
        let mut bytes = Vec::new();
        image
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encode png");
        bytes
    }

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = RgbImage::from_pixel(width, height, Rgb([120, 60, 40]));
        let mut bytes = Vec::new();
        JpegEncoder::new(&mut bytes)
            .encode_image(&DynamicImage::ImageRgb8(image))
            .expect("encode jpeg");
        bytes
    }

    fn case(
        name: &'static str,
        bytes: Vec<u8>,
        automatic: Expected,
        manual: Expected,
        preview: Expected,
        thumb: Expected,
    ) -> Case {
        Case {
            name,
            bytes,
            automatic,
            manual,
            preview,
            thumb,
        }
    }

    fn verdict(result: Result<Jacket<'_>, CoverRejection>) -> Expected {
        match result {
            Ok(jacket) if jacket.warning.is_some() => Expected::Warn,
            Ok(_) => Expected::Pass,
            Err(CoverRejection::Empty) => Expected::Empty,
            Err(CoverRejection::TooLarge) => Expected::TooLarge,
            Err(CoverRejection::UnsupportedFormat) => Expected::UnsupportedFormat,
            Err(CoverRejection::Incomplete) => Expected::Incomplete,
            Err(CoverRejection::Animated) => Expected::Animated,
            Err(CoverRejection::Corrupt) => Expected::Corrupt,
            Err(CoverRejection::TooSmall { .. }) => Expected::TooSmall,
            Err(CoverRejection::Landscape { .. }) => Expected::Landscape,
        }
    }

    #[test]
    fn one_image_list_through_every_policy() {
        let mut truncated = jpeg(324, 500);
        truncated.truncate(truncated.len() - 100);
        let mut animated_png = png(500, 750);
        let iend = animated_png.len() - 12;
        let _ = animated_png.splice(iend..iend, b"acTL".iter().copied());

        let cases = [
            case(
                "portrait jacket",
                png(400, 600),
                Expected::Pass,
                Expected::Pass,
                Expected::Pass,
                Expected::Pass,
            ),
            case(
                "real 292x500 jacket rejected by the automatic gate",
                png(292, 500),
                Expected::TooSmall,
                Expected::Warn,
                Expected::Pass,
                Expected::Pass,
            ),
            case(
                "250x400 is soft but usable by the chooser",
                png(250, 400),
                Expected::TooSmall,
                Expected::Warn,
                Expected::Pass,
                Expected::Pass,
            ),
            case(
                "180x270 is below every full-size floor",
                png(180, 270),
                Expected::TooSmall,
                Expected::TooSmall,
                Expected::TooSmall,
                Expected::Pass,
            ),
            case(
                "40x60 is only a thumbnail",
                png(40, 60),
                Expected::TooSmall,
                Expected::TooSmall,
                Expected::TooSmall,
                Expected::Pass,
            ),
            case(
                "39x60 is below the thumbnail floor",
                png(39, 60),
                Expected::TooSmall,
                Expected::TooSmall,
                Expected::TooSmall,
                Expected::TooSmall,
            ),
            case(
                "landscape is refused only automatically",
                png(900, 500),
                Expected::Landscape,
                Expected::Warn,
                Expected::Pass,
                Expected::Pass,
            ),
            case(
                "too tall is refused only automatically",
                png(500, 1100),
                Expected::Landscape,
                Expected::Warn,
                Expected::Pass,
                Expected::Pass,
            ),
            case(
                "html is not an image",
                b"<!doctype html>".to_vec(),
                Expected::UnsupportedFormat,
                Expected::Corrupt,
                Expected::UnsupportedFormat,
                Expected::UnsupportedFormat,
            ),
            case(
                "gif animation is refused by the gates that decode pixels",
                b"GIF89a".to_vec(),
                Expected::UnsupportedFormat,
                Expected::Animated,
                Expected::UnsupportedFormat,
                Expected::UnsupportedFormat,
            ),
            case(
                "animation is refused by the gates that decode pixels",
                animated_png,
                Expected::Animated,
                Expected::Animated,
                Expected::Pass,
                Expected::Pass,
            ),
            case(
                "a truncated jpeg is refused only where the trailer is checked",
                truncated,
                Expected::Pass,
                Expected::Pass,
                Expected::Incomplete,
                Expected::Incomplete,
            ),
            case(
                "empty",
                Vec::new(),
                Expected::Empty,
                Expected::Empty,
                Expected::Empty,
                Expected::Empty,
            ),
        ];

        for case in cases {
            let automatic = verdict(admit(&case.bytes, Policy::Automatic, Some("image/png")));
            let manual = verdict(admit(&case.bytes, Policy::Manual, None));
            let preview = verdict(admit(&case.bytes, Policy::Preview(PreviewSize::Full), None));
            let thumb = verdict(admit(
                &case.bytes,
                Policy::Preview(PreviewSize::Thumb),
                None,
            ));
            assert_eq!(automatic, case.automatic, "automatic: {}", case.name);
            assert_eq!(manual, case.manual, "manual: {}", case.name);
            assert_eq!(preview, case.preview, "preview: {}", case.name);
            assert_eq!(thumb, case.thumb, "thumb: {}", case.name);
        }
    }

    #[test]
    fn an_oversized_body_is_refused_by_every_policy() {
        let oversized = vec![0u8; MAX_BYTES + 1];
        for policy in [
            Policy::Automatic,
            Policy::Manual,
            Policy::Preview(PreviewSize::Thumb),
            Policy::Preview(PreviewSize::Full),
        ] {
            assert!(matches!(
                admit(&oversized, policy, None),
                Err(CoverRejection::TooLarge)
            ));
        }
    }

    #[test]
    fn fitted_jackets_come_back_as_full_plate_jpegs() {
        let source = png(500, 750);
        let jacket = admit(&source, Policy::Automatic, Some("image/png")).expect("valid");
        assert_eq!((jacket.width, jacket.height), (500, 750));
        let decoded = image::load_from_memory(&jacket.bytes).expect("jpeg");
        assert_eq!(
            (decoded.width(), decoded.height()),
            (COVER_WIDTH, COVER_HEIGHT)
        );
    }

    #[test]
    fn previews_keep_the_mirrors_bytes_and_an_off_ratio_image_is_warned() {
        let source = png(500, 750);
        let jacket = admit(&source, Policy::Preview(PreviewSize::Full), None).expect("valid");
        assert_eq!(jacket.bytes.as_ref(), source.as_slice());

        let source = png(800, 300);
        let jacket = admit(&source, Policy::Manual, None).expect("landscape");
        assert!(jacket.warning.is_some());
    }

    #[test]
    fn data_urls_sniff_the_one_magic_table() {
        assert!(data_url(&jpeg(40, 60)).starts_with("data:image/jpeg;base64,"));
        assert!(data_url(&png(40, 60)).starts_with("data:image/png;base64,"));
        assert!(data_url(b"RIFF\x00\x00\x00\x00WEBP").starts_with("data:image/webp;base64,"));
        assert!(data_url(b"not an image").starts_with("data:application/octet-stream;base64,"));
    }
}
