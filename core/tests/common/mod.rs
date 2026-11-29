#![allow(dead_code)]
//! Shared host-test fixtures: an in-memory SAF stand-in and generated books.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

use pocketlibrary_core::{Api, Error, FileSource, QuickBytes, Result, SourceEntry, SourceKind};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A small in-memory directory tree that stands in for SAF in host tests.
#[derive(Default)]
pub struct FakeDir {
    dirs: HashMap<String, Vec<SourceEntry>>,
    files: HashMap<String, Vec<u8>>,
    failures: HashSet<String>,
    root_missing: bool,
    full_reads: AtomicUsize,
}

impl FakeDir {
    pub fn new() -> Self {
        let mut dirs = HashMap::new();
        dirs.insert(String::new(), Vec::new());
        Self {
            dirs,
            ..Self::default()
        }
    }

    /// Add a valid fixture book whose bytes are unique to its path.
    pub fn file(self, path: &str) -> Self {
        let bytes = fixture_for(path);
        self.file_with(path, bytes)
    }

    pub fn file_with(mut self, path: &str, bytes: Vec<u8>) -> Self {
        let (parent, name) = split(path);
        self.dirs
            .entry(parent.to_owned())
            .or_default()
            .push(SourceEntry {
                name: name.to_owned(),
                path: path.to_owned(),
                kind: SourceKind::File,
                handle: path.to_owned(),
            });
        self.files.insert(path.to_owned(), bytes);
        self
    }

    pub fn dir(mut self, path: &str) -> Self {
        let (parent, name) = split(path);
        self.dirs
            .entry(parent.to_owned())
            .or_default()
            .push(SourceEntry {
                name: name.to_owned(),
                path: path.to_owned(),
                kind: SourceKind::Directory,
                handle: path.to_owned(),
            });
        self.dirs.entry(path.to_owned()).or_default();
        self
    }

    pub fn failing_dir(mut self, path: &str) -> Self {
        self = self.dir(path);
        self.failures.insert(path.to_owned());
        self
    }

    pub fn missing() -> Self {
        Self {
            root_missing: true,
            ..Self::default()
        }
    }

    pub fn bytes(&self, path: &str) -> Vec<u8> {
        self.files
            .get(path)
            .unwrap_or_else(|| panic!("fixture {path} exists"))
            .clone()
    }

    /// How many whole files the scan has read.
    pub fn full_reads(&self) -> usize {
        self.full_reads.load(Ordering::SeqCst)
    }

    pub fn reset_full_reads(&self) {
        self.full_reads.store(0, Ordering::SeqCst);
    }
}

impl FileSource for FakeDir {
    fn list(&self, dir_handle: Option<&str>) -> Result<Vec<SourceEntry>> {
        let key = dir_handle.unwrap_or("");
        if self.root_missing {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "folder is gone",
            )));
        }
        if self.failures.contains(key) {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("cannot list {key}"),
            )));
        }
        self.dirs
            .get(key)
            .cloned()
            .ok_or_else(|| Error::Io(std::io::Error::from(std::io::ErrorKind::NotFound)))
    }

    fn read_quick(&self, handle: &str) -> Result<QuickBytes> {
        let bytes = self.files.get(handle).ok_or_else(|| {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("cannot read {handle}"),
            ))
        })?;
        let span = pocketlibrary_core::QUICK_SPAN;
        let (head, tail) = if bytes.len() <= span * 2 {
            (bytes.clone(), Vec::new())
        } else {
            (bytes[..span].to_vec(), bytes[bytes.len() - span..].to_vec())
        };
        Ok(QuickBytes {
            length: bytes.len() as u64,
            head,
            tail,
        })
    }

    fn read_file(&self, handle: &str) -> Result<Vec<u8>> {
        self.full_reads.fetch_add(1, Ordering::SeqCst);
        self.files.get(handle).cloned().ok_or_else(|| {
            Error::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("cannot read {handle}"),
            ))
        })
    }
}

fn split(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((parent, name)) => (parent, name),
        None => ("", path),
    }
}

pub fn database() -> (TempDir, Api) {
    let (dir, _path, api) = database_at();
    (dir, api)
}

pub fn database_at() -> (TempDir, std::path::PathBuf, Api) {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    let api = Api::open(&path).expect("open catalog");
    (dir, path, api)
}

/// Valid-looking fixture bytes for a path, unique per path.
pub fn fixture_for(path: &str) -> Vec<u8> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".epub") {
        minimal_epub(path)
    } else if lower.ends_with(".m4b") || lower.ends_with(".m4a") {
        minimal_m4b(path, 5_400_000)
    } else if lower.ends_with(".mp3") {
        minimal_mp3(path, 14)
    } else {
        minimal_pdf(path)
    }
}

/// Every fixture MP3 frame is 72 ms: MPEG 2.5 Layer III, 8 kHz, 576 samples.
pub const MP3_FRAME_MS: i64 = 72;

/// A minimal frame-stream MP3: an ID3v2 tag carrying `marker`, then `frames`
/// valid 72-byte MPEG 2.5 Layer III frames.
pub fn minimal_mp3(marker: &str, frames: usize) -> Vec<u8> {
    let body = marker.as_bytes();
    let size = body.len();
    let syncsafe = [
        ((size >> 21) & 0x7f) as u8,
        ((size >> 14) & 0x7f) as u8,
        ((size >> 7) & 0x7f) as u8,
        (size & 0x7f) as u8,
    ];

    let mut bytes = Vec::with_capacity(10 + size + frames * 72);
    bytes.extend_from_slice(b"ID3");
    bytes.extend_from_slice(&[0x03, 0x00, 0x00]);
    bytes.extend_from_slice(&syncsafe);
    bytes.extend_from_slice(body);
    for _ in 0..frames {
        bytes.extend_from_slice(&[0xff, 0xe3, 0x18, 0x00]);
        bytes.extend_from_slice(&[0u8; 68]);
    }
    bytes
}

/// The duration a [`minimal_mp3`] fixture reports for its frame count.
pub fn mp3_duration_ms(frames: usize) -> i64 {
    frames as i64 * MP3_FRAME_MS
}

/// A minimal ISO BMFF audio container: `ftyp`, then `moov/mvhd` carrying the
/// duration, then a `free` box whose bytes make each fixture hash differently.
pub fn minimal_m4b(marker: &str, duration_ms: u64) -> Vec<u8> {
    let mut mvhd = vec![0u8; 20];
    mvhd[0] = 0; // version 0
    mvhd[12..16].copy_from_slice(&1_000u32.to_be_bytes()); // timescale
    mvhd[16..20].copy_from_slice(&(duration_ms as u32).to_be_bytes());
    m4b_with_moov(marker, &[iso_box(b"mvhd", &mvhd)])
}

/// An MP4 container whose track holds an encrypted sample entry.
pub fn drm_m4b(marker: &str) -> Vec<u8> {
    let drms = iso_box(b"drms", &[]);
    m4b_with_moov(marker, &[iso_box(b"trak", &drms)])
}

/// An `.m4b` carrying a Nero `chpl` chapter list under `moov/udta`.
///
/// `chapters` is `(title, start_ms)`, in listening order.
pub fn m4b_with_chapters(marker: &str, duration_ms: u64, chapters: &[(&str, u64)]) -> Vec<u8> {
    let mut mvhd = vec![0u8; 20];
    mvhd[0] = 0; // version 0
    mvhd[12..16].copy_from_slice(&1_000u32.to_be_bytes()); // timescale
    mvhd[16..20].copy_from_slice(&(duration_ms as u32).to_be_bytes());

    let mut chpl = vec![0u8; 9]; // version/flags, reserved, count placeholder
    chpl[8] = u8::try_from(chapters.len()).expect("chapter count fits");
    for (title, start_ms) in chapters {
        // `chpl` starts are in 100-nanosecond units.
        chpl.extend_from_slice(&(start_ms * 10_000).to_be_bytes());
        chpl.push(u8::try_from(title.len()).expect("chapter title fits"));
        chpl.extend_from_slice(title.as_bytes());
    }
    let udta = iso_box(b"udta", &iso_box(b"chpl", &chpl));
    m4b_with_moov(marker, &[iso_box(b"mvhd", &mvhd), udta])
}

fn m4b_with_moov(marker: &str, children: &[Vec<u8>]) -> Vec<u8> {
    let mut ftyp = Vec::new();
    ftyp.extend_from_slice(b"M4B \0\0\0\0M4B mp42");
    let ftyp = iso_box(b"ftyp", &ftyp);
    let moov_body = children.concat();
    let moov = iso_box(b"moov", &moov_body);
    let free = iso_box(b"free", marker.as_bytes());
    [ftyp, moov, free].concat()
}

fn iso_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(8 + body.len()).expect("fixture box fits");
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

/// Build a minimal EPUB 3 container. The unique marker keeps hashes distinct.
pub fn minimal_epub(marker: &str) -> Vec<u8> {
    epub_with(marker, &[], None)
}

/// Build an EPUB with the supplied metadata rows and an optional cover image.
///
/// `metadata` entries are raw OPF `dc:`/`meta:` fragments.
pub fn epub_with(marker: &str, metadata: &[String], cover: Option<&[u8]>) -> Vec<u8> {
    let mut opf_meta = format!(
        r#"<dc:identifier id="bookid">urn:uuid:{}</dc:identifier><dc:language>en</dc:language>"#,
        marker.replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    for entry in metadata {
        opf_meta.push_str(entry);
    }

    let cover_manifest = if cover.is_some() {
        r#"<item id="cover" href="cover.png" media-type="image/png" properties="cover-image"/>"#
    } else {
        ""
    };
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">{opf_meta}</metadata>
  <manifest>
    <item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/>
    {cover_manifest}
  </manifest>
  <spine><itemref idref="chapter"/></spine>
</package>"#
    );
    let container = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
    let chapter = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter</title></head><body><p>Text.</p></body></html>"#;

    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, contents) in [
            ("mimetype", b"application/epub+zip".to_vec()),
            ("META-INF/container.xml", container.as_bytes().to_vec()),
            ("OEBPS/content.opf", opf.into_bytes()),
            ("OEBPS/chapter.xhtml", chapter.as_bytes().to_vec()),
            ("OEBPS/unique.txt", marker.as_bytes().to_vec()),
        ] {
            zip.start_file(name, options).expect("zip entry");
            std::io::Write::write_all(&mut zip, &contents).expect("write entry");
        }
        if let Some(cover) = cover {
            zip.start_file("OEBPS/cover.png", options)
                .expect("cover entry");
            std::io::Write::write_all(&mut zip, cover).expect("write cover");
        }
        zip.finish().expect("finish epub");
    }
    buffer.into_inner()
}

/// A rich EPUB used by metadata and cover tests.
pub fn rich_epub(cover: Option<&[u8]>) -> Vec<u8> {
    epub_with(
        "rich-book",
        &[
            "<dc:title>The Dispossessed</dc:title>".to_owned(),
            "<dc:creator>Ursula K. Le Guin</dc:creator>".to_owned(),
            "<dc:description>&lt;p&gt;A quiet &lt;b&gt;revolution&lt;/b&gt;.&lt;/p&gt;</dc:description>"
                .to_owned(),
            "<dc:publisher>Harper &amp; Row</dc:publisher>".to_owned(),
            "<dc:date>1974-05-01</dc:date>".to_owned(),
            "<meta property=\"belongs-to-collection\" id=\"series\">Hainish</meta>".to_owned(),
            "<meta refines=\"#series\" property=\"collection-type\">series</meta>".to_owned(),
        ],
        cover,
    )
}

/// An EPUB 2 package whose metadata uses the legacy `<meta name= ...>` form.
pub fn epub2_with(marker: &str, metadata: &[String]) -> Vec<u8> {
    let mut opf_meta = format!(
        r#"<dc:identifier id="bookid">urn:uuid:{}</dc:identifier>"#,
        marker.replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    for entry in metadata {
        opf_meta.push_str(entry);
    }
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">{opf_meta}</metadata>
  <manifest>
    <item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="chapter"/></spine>
</package>"#
    );
    epub_zip(marker, &opf, &[], None)
}

/// An EPUB with an image in the manifest but no `cover-image` property.
pub fn epub_with_plain_image(marker: &str, image: &[u8]) -> Vec<u8> {
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="bookid">urn:uuid:{}</dc:identifier><dc:title>Plain Image</dc:title></metadata>
  <manifest>
    <item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/>
    <item id="pic" href="pic.png" media-type="image/png"/>
  </manifest>
  <spine><itemref idref="chapter"/></spine>
</package>"#,
        marker.replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    epub_zip(marker, &opf, &[("OEBPS/pic.png", image.to_vec())], None)
}

fn epub_zip(marker: &str, opf: &str, extra: &[(&str, Vec<u8>)], cover: Option<&[u8]>) -> Vec<u8> {
    let container = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
    let chapter = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter</title></head><body><p>Text.</p></body></html>"#;

    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut entries = vec![
            ("mimetype", b"application/epub+zip".to_vec()),
            ("META-INF/container.xml", container.as_bytes().to_vec()),
            ("OEBPS/content.opf", opf.as_bytes().to_vec()),
            ("OEBPS/chapter.xhtml", chapter.as_bytes().to_vec()),
            ("OEBPS/unique.txt", marker.as_bytes().to_vec()),
        ];
        for (name, bytes) in extra {
            entries.push((name, bytes.clone()));
        }
        if let Some(cover) = cover {
            entries.push(("OEBPS/cover.png", cover.to_vec()));
        }
        for (name, contents) in entries {
            zip.start_file(name, options).expect("zip entry");
            std::io::Write::write_all(&mut zip, &contents).expect("write entry");
        }
        zip.finish().expect("finish epub");
    }
    buffer.into_inner()
}

pub fn png_cover(width: u32, height: u32) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        width,
        height,
        image::Rgb([190, 80, 60]),
    ));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encode fixture cover");
    bytes
}

/// A minimal one-page PDF. `title`/`author` are omitted when `None`.
pub fn pdf_with(marker: &str, title: Option<&str>, author: Option<&str>) -> Vec<u8> {
    let mut fields = vec![];
    if let Some(title) = title {
        fields.push(("Title", title));
    }
    if let Some(author) = author {
        fields.push(("Author", author));
    }
    pdf_with_info(marker, &fields, 1)
}

/// A PDF with arbitrary Info entries and a page count.
pub fn pdf_with_info(marker: &str, fields: &[(&str, &str)], pages: u32) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let content_id = doc.add_object(Stream::new(
        dictionary! {},
        b"0.12 0.06 0.16 rg 0 0 300 400 re f".to_vec(),
    ));
    let kids: Vec<Object> = (0..pages)
        .map(|_| {
            let id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
                "Contents" => content_id,
                "Resources" => dictionary! {},
            });
            Object::Reference(id)
        })
        .collect();
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => i64::from(pages),
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);

    let mut info = dictionary! { "Producer" => Object::string_literal(marker.to_owned()) };
    for (key, value) in fields {
        info.set(*key, Object::string_literal((*value).to_owned()));
    }
    let info_id = doc.add_object(info);
    doc.trailer.set("Info", info_id);

    let mut buffer = Cursor::new(Vec::new());
    doc.save_to(&mut buffer).expect("save fixture pdf");
    buffer.into_inner()
}

pub fn minimal_pdf(marker: &str) -> Vec<u8> {
    pdf_with(marker, None, None)
}

/// A text-only PDF standing in for the acquired *Needful Things* copy.
///
/// The page has no jacket-like ink or colour, so cover extraction falls back to
/// the generated plate: that is the "missing cover" the online path must fill.
/// `identifier` lets a test model the same file with or without an ISBN.
pub fn needful_things_pdf(identifier: Option<&str>) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let title_content = doc.add_object(Stream::new(
        dictionary! {},
        b"0 0 0 rg 30 340 240 8 re f 30 315 200 8 re f 30 290 220 8 re f".to_vec(),
    ));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
        "Contents" => title_content,
        "Resources" => dictionary! {},
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page)],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let mut info = dictionary! {
        "Title" => Object::string_literal("Needful Things"),
        "Author" => Object::string_literal("Stephen King"),
        // A scan timestamp, not the 1991 publication year.
        "CreationDate" => Object::string_literal("D:20110101000000"),
    };
    if let Some(identifier) = identifier {
        info.set("Identifier", Object::string_literal(identifier.to_owned()));
    }
    let info_id = doc.add_object(info);
    doc.trailer.set("Info", info_id);

    let mut buffer = Cursor::new(Vec::new());
    doc.save_to(&mut buffer).expect("save fixture pdf");
    buffer.into_inner()
}

/// A two-page PDF whose first page is a text-like title page and whose second
/// page is a coloured jacket. Used to verify that cover extraction does not
/// blindly choose page one.
pub fn pdf_with_title_page_then_cover(marker: &str) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let title_content = doc.add_object(Stream::new(
        dictionary! {},
        b"0 0 0 rg 30 340 240 8 re f 30 315 200 8 re f 30 290 220 8 re f".to_vec(),
    ));
    let cover_content = doc.add_object(Stream::new(
        dictionary! {},
        b"0.55 0.10 0.15 rg 0 0 300 400 re f 0.90 0.80 0.60 rg 55 110 190 190 re f".to_vec(),
    ));
    let title_page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
        "Contents" => title_content,
        "Resources" => dictionary! {},
    });
    let cover_page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
        "Contents" => cover_content,
        "Resources" => dictionary! {},
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(title_page), Object::Reference(cover_page)],
            "Count" => 2,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal("Needful Things"),
        "Producer" => Object::string_literal(marker.to_owned()),
    });
    doc.trailer.set("Info", info_id);

    let mut buffer = Cursor::new(Vec::new());
    doc.save_to(&mut buffer).expect("save fixture pdf");
    buffer.into_inner()
}
