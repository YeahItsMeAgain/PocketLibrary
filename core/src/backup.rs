//! The versioned `.pocketlibrary` backup archive.
//!
//! An archive is a zip with one `manifest.json` and, optionally, cached covers
//! under `covers/`. The books themselves are never included: they live in the
//! user's library folder and are re-linked by content hash on restore.
//!
//! The manifest is deliberately a portable document, not a database dump. Books
//! are referenced by content hash rather than internal id, shelves by ordinal,
//! and labels by name, so an archive restores cleanly into a fresh catalogue.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::backup_objects::ManifestShelfObject;
use crate::backup_shelves::{ensure_shelves_fit, load_spaces, place_book};
use crate::backup_stacks::ManifestStack;
use crate::cover;
use crate::error::{Error, Result};
use crate::models::{
    BookFormat, CoverSource, DownloadState, NarrationShape, ReadingStatus, SpineStyle,
    StoredNarrationChapter,
};
use crate::shelf_room::DEFAULT_SHELF_WIDTH_PX;

/// Marker stored in `manifest.json` so another zip cannot be mistaken for one.
pub const BACKUP_KIND: &str = "pocketlibrary-backup";
/// The archive format this build writes and reads.
///
/// Version 2 adds narrations. Version 1 archives still restore; a newer archive
/// is refused rather than guessed at.
pub const BACKUP_FORMAT_VERSION: i64 = 2;
/// The oldest archive layout this build still understands.
const BACKUP_MIN_FORMAT_VERSION: i64 = 1;
/// File extension the UI should suggest in the system picker.
pub const BACKUP_EXTENSION: &str = "pocketlibrary";

const MANIFEST_NAME: &str = "manifest.json";
const COVERS_DIR: &str = "covers";

/// Device-local settings that must never travel between devices: the SAF
/// grant, and an unfinished tidy plan whose paths belong to this device.
const DEVICE_LOCAL_SETTINGS: &[&str] = &[
    "library_folder_uri",
    "library_folder_name",
    crate::library_layout::TIDY_PLAN_SETTING,
];

/// How an imported archive treats the current catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    /// Keep existing data, add missing books, and never delete anything.
    Merge,
    /// Clear catalogue metadata and restore the archive exactly.
    Replace,
}

/// What an import would do, computed before anything is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPreview {
    /// Archive books whose content hash is already in this library.
    pub matched: usize,
    /// Archive books this library does not have yet.
    pub new: usize,
}

/// What an import changed.
///
/// Merge: `matched` books already existed, `new` were added, `skipped` reading
/// positions were kept because the local one was newer, and `replaced` is zero.
/// Replace: `matched`/`new` describe the archive against the pre-wipe catalogue,
/// `replaced` is the number of existing catalogue books that were cleared, and
/// `skipped` is zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReport {
    pub mode: ImportMode,
    pub matched: usize,
    pub new: usize,
    pub skipped: usize,
    pub replaced: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupManifest {
    kind: String,
    schema_version: i64,
    exported_at: i64,
    shelves: Vec<ManifestShelf>,
    books: Vec<ManifestBook>,
    labels: Vec<ManifestLabel>,
    book_labels: Vec<ManifestBookLabel>,
    reading_states: Vec<ManifestReadingState>,
    annotations: Vec<ManifestAnnotation>,
    settings: Vec<ManifestSetting>,
    downloads: Vec<ManifestDownload>,
    /// Version 1 archives have no narration table; the default keeps them
    /// readable.
    #[serde(default)]
    narrations: Vec<ManifestNarration>,
    /// Shelf objects, keyed by shelf ordinal and the book they overlap. Older
    /// archives simply omit the field and restore an undressed shelf.
    #[serde(default)]
    objects: Vec<ManifestShelfObject>,
    /// Stacks, each addressed by its base book's content hash. Older archives
    /// simply omit the field and restore a shelf of standing books.
    #[serde(default)]
    stacks: Vec<ManifestStack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestShelf {
    ordinal: i64,
    /// The board's width budget. Archives written before v9 carry `capacity`
    /// (a slot count) instead; those restore at the default width, repaired to
    /// fit by [`ensure_shelves_fit`].
    #[serde(default)]
    width_px: Option<i64>,
    /// Legacy slot count from a pre-v9 archive. Accepted so an older archive
    /// still imports; the value is ignored because a slot count is not a
    /// width, and the books themselves decide each shelf's width.
    #[serde(default, skip_serializing)]
    #[allow(dead_code)]
    capacity: Option<i64>,
}

impl ManifestShelf {
    /// The width this shelf should be created at.
    fn width(&self) -> i64 {
        self.width_px
            .filter(|width| *width > 0)
            .unwrap_or(DEFAULT_SHELF_WIDTH_PX)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestBook {
    content_hash: String,
    format: BookFormat,
    title: String,
    authors: Vec<String>,
    series: Option<String>,
    language: Option<String>,
    description: Option<String>,
    publisher: Option<String>,
    published_date: Option<String>,
    identifier: Option<String>,
    page_count: Option<i64>,
    /// NULL means the Art default; older archives simply omit the field.
    #[serde(default)]
    spine_style: Option<SpineStyle>,
    /// The reader-set lean, signed degrees; absent in an older archive or an
    /// unposed book. Rides with the binding, so it is exported per book.
    #[serde(default)]
    lean_deg: Option<f64>,
    /// The reader-set foot offset, scene px; absent in an older archive or a
    /// flush book. Rides with the same binding pose as the lean.
    #[serde(default)]
    foot_offset: Option<f64>,
    /// Zip entry name under `covers/`, absent when no cover was cached.
    cover_file: Option<String>,
    cover_source: Option<CoverSource>,
    /// The file's own cover, when it differs from the active (manual/online) one.
    #[serde(default)]
    file_cover_file: Option<String>,
    #[serde(default)]
    file_cover_source: Option<CoverSource>,
    /// Manual and online provenance rows. File-derived fields have no row.
    #[serde(default)]
    provenance: Vec<ManifestProvenance>,
    added_at: i64,
    shelf_ordinal: Option<i64>,
    slot_index: Option<i64>,
    #[serde(skip)]
    cover_path: Option<String>,
    #[serde(skip)]
    file_cover_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestProvenance {
    field: String,
    source: String,
    source_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestLabel {
    name: String,
    colour: String,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestBookLabel {
    book: String,
    label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestReadingState {
    book: String,
    status: ReadingStatus,
    status_source: String,
    progress: f64,
    locator: Option<String>,
    /// Added with schema 15; a backup from before it simply has no audio place.
    #[serde(default)]
    audio_position_ms: Option<i64>,
    last_opened_at: Option<i64>,
    finished_at: Option<i64>,
}

/// One narration, referenced by its Book's content hash.
///
/// The recording's own identity is `content_hash`; a folder set hashes its
/// ordered members. Chapter paths are library-relative, like the narration
/// path, so a restore on the same library folder can play before the next scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestNarration {
    /// The Book's content hash, never an internal id.
    book: String,
    content_hash: String,
    #[serde(default)]
    quick_key: Option<String>,
    /// The file, or the folder for an MP3 set.
    #[serde(default)]
    path: String,
    shape: NarrationShape,
    duration_ms: Option<i64>,
    #[serde(default = "default_narration_source")]
    source: String,
    #[serde(default = "default_true")]
    auto_pair: bool,
    #[serde(default)]
    missing: bool,
    #[serde(default)]
    added_at: i64,
    #[serde(default)]
    chapters: Vec<StoredNarrationChapter>,
}

fn default_narration_source() -> String {
    "scan".to_owned()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestAnnotation {
    book: String,
    kind: String,
    colour: Option<String>,
    note: Option<String>,
    locator: String,
    created_at: i64,
    updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestSetting {
    key: String,
    value: String,
    updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestDownload {
    md5: String,
    title: String,
    authors: Vec<String>,
    year: Option<i64>,
    format: BookFormat,
    source: String,
    mirror_urls: Vec<String>,
    state: DownloadState,
    bytes: i64,
    total_bytes: Option<i64>,
    error: Option<String>,
    error_code: Option<String>,
    book: Option<String>,
    filename: Option<String>,
    created_at: i64,
    updated_at: i64,
    finished_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupHeader {
    kind: String,
    schema_version: i64,
}

/// Serialise the catalogue into a zip archive. Readable covers are included;
/// unreadable or absent covers are silently skipped.
pub fn export(conn: &Connection, _cover_dir: &Path) -> Result<Vec<u8>> {
    let mut manifest = build_manifest(conn)?;
    let mut covers = HashMap::new();
    for book in &mut manifest.books {
        if let Some(path) = &book.cover_path
            && let Ok(bytes) = fs::read(path)
            && !bytes.is_empty()
        {
            let entry = format!("{COVERS_DIR}/{}.jpg", book.content_hash);
            book.cover_file = Some(entry.clone());
            covers.insert(entry, bytes);
        } else {
            book.cover_file = None;
        }
        let file_path = book.file_cover_path.clone();
        if let Some(path) = file_path
            && book.cover_file.is_some()
            && let Ok(bytes) = fs::read(&path)
            && !bytes.is_empty()
            && !covers
                .get(&format!("{COVERS_DIR}/{}.jpg", book.content_hash))
                .is_some_and(|existing| existing == &bytes)
        {
            let entry = format!("{COVERS_DIR}/{}-file.jpg", book.content_hash);
            book.file_cover_file = Some(entry.clone());
            covers.insert(entry, bytes);
        } else {
            book.file_cover_file = None;
        }
    }

    let json = serde_json::to_vec(&manifest).map_err(json_error)?;
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        zip.start_file(
            MANIFEST_NAME,
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .map_err(zip_error)?;
        zip.write_all(&json).map_err(Error::from)?;

        for (name, bytes) in covers {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .map_err(zip_error)?;
            zip.write_all(&bytes).map_err(Error::from)?;
        }
        zip.finish().map_err(zip_error)?;
    }
    Ok(buffer.into_inner())
}

/// Count matched and new books without applying anything.
pub fn preview(conn: &Connection, bytes: &[u8]) -> Result<BackupPreview> {
    let (manifest, _covers) = read_archive(bytes)?;
    let mut matched = 0;
    let mut new = 0;
    for book in &manifest.books {
        if find_book(conn, &book.content_hash)?.is_some() {
            matched += 1;
        } else {
            new += 1;
        }
    }
    Ok(BackupPreview { matched, new })
}

/// Apply an archive inside the caller's transaction.
pub fn import(
    tx: &Transaction<'_>,
    cover_dir: &Path,
    bytes: &[u8],
    mode: ImportMode,
) -> Result<BackupReport> {
    let (manifest, covers) = read_archive(bytes)?;
    validate(&manifest)?;
    match mode {
        ImportMode::Merge => merge(tx, cover_dir, &manifest, &covers),
        ImportMode::Replace => replace(tx, cover_dir, &manifest, &covers),
    }
}

fn build_manifest(conn: &Connection) -> Result<BackupManifest> {
    let mut shelves = Vec::new();
    {
        let mut statement =
            conn.prepare("SELECT ordinal, width_px FROM shelves ORDER BY ordinal")?;
        let rows = statement.query_map([], |row| {
            Ok(ManifestShelf {
                ordinal: row.get(0)?,
                width_px: row.get(1)?,
                capacity: None,
            })
        })?;
        for row in rows {
            shelves.push(row?);
        }
    }

    let mut labels = Vec::new();
    {
        let mut statement =
            conn.prepare("SELECT name, colour, created_at FROM labels ORDER BY created_at, id")?;
        let rows = statement.query_map([], |row| {
            Ok(ManifestLabel {
                name: row.get(0)?,
                colour: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        for row in rows {
            labels.push(row?);
        }
    }

    let mut books = Vec::new();
    {
        let mut statement = conn.prepare(
            "SELECT b.content_hash, b.format, b.title, b.authors, b.series,
                    b.language, b.description, b.publisher, b.published_date, b.identifier,
                    b.page_count, b.cover_path, b.cover_source, b.added_at, s.ordinal,
                    b.slot_index, b.file_cover_path, b.file_cover_source, b.spine_style,
                    p.lean_deg, p.foot_offset
             FROM books b
             LEFT JOIN shelves s ON s.id = b.shelf_id
             LEFT JOIN book_pose p ON p.book_id = b.id
             ORDER BY b.shelf_id IS NULL, b.shelf_id, b.slot_index, b.id",
        )?;
        let rows = statement.query_map([], |row| {
            let authors_json: String = row.get(3)?;
            let content_hash: String = row.get(0)?;
            let cover_path: Option<String> = row.get(11)?;
            let file_cover_path: Option<String> = row.get(16)?;
            let cover_file = cover_path
                .as_ref()
                .map(|_| format!("{COVERS_DIR}/{content_hash}.jpg"));
            let file_cover_file = file_cover_path
                .as_ref()
                .map(|_| format!("{COVERS_DIR}/{content_hash}-file.jpg"));
            Ok(ManifestBook {
                cover_file,
                content_hash,
                format: row.get(1)?,
                title: row.get(2)?,
                authors: serde_json::from_str(&authors_json).unwrap_or_default(),
                series: row.get(4)?,
                language: row.get(5)?,
                description: row.get(6)?,
                publisher: row.get(7)?,
                published_date: row.get(8)?,
                identifier: row.get(9)?,
                page_count: row.get(10)?,
                spine_style: row.get(18)?,
                lean_deg: row.get(19)?,
                foot_offset: row.get(20)?,
                cover_source: row.get(12)?,
                file_cover_file,
                file_cover_source: row.get(17)?,
                provenance: Vec::new(),
                added_at: row.get(13)?,
                shelf_ordinal: row.get(14)?,
                slot_index: row.get(15)?,
                cover_path,
                file_cover_path,
            })
        })?;
        for row in rows {
            books.push(row?);
        }
    }

    let mut provenance_by_hash: HashMap<String, Vec<ManifestProvenance>> = HashMap::new();
    {
        let mut statement = conn.prepare(
            "SELECT b.content_hash, p.field, p.source, p.source_url
             FROM field_provenance p JOIN books b ON b.id = p.book_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                ManifestProvenance {
                    field: row.get(1)?,
                    source: row.get(2)?,
                    source_url: row.get(3)?,
                },
            ))
        })?;
        for row in rows {
            let (hash, entry) = row?;
            provenance_by_hash.entry(hash).or_default().push(entry);
        }
    }
    for book in &mut books {
        book.provenance = provenance_by_hash
            .remove(&book.content_hash)
            .unwrap_or_default();
    }

    let mut reading_states = Vec::new();
    {
        let mut statement = conn.prepare(
            "SELECT b.content_hash, r.status, r.status_source, r.progress, r.locator,
                    r.audio_position_ms, r.last_opened_at, r.finished_at
             FROM reading_state r JOIN books b ON b.id = r.book_id
             ORDER BY b.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ManifestReadingState {
                book: row.get(0)?,
                status: row.get(1)?,
                status_source: row.get(2)?,
                progress: row.get(3)?,
                locator: row.get(4)?,
                audio_position_ms: row.get(5)?,
                last_opened_at: row.get(6)?,
                finished_at: row.get(7)?,
            })
        })?;
        for row in rows {
            reading_states.push(row?);
        }
    }

    let mut annotations = Vec::new();
    {
        let mut statement = conn.prepare(
            "SELECT b.content_hash, a.kind, a.colour, a.note, a.locator, a.created_at, a.updated_at
             FROM annotations a JOIN books b ON b.id = a.book_id
             ORDER BY a.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ManifestAnnotation {
                book: row.get(0)?,
                kind: row.get(1)?,
                colour: row.get(2)?,
                note: row.get(3)?,
                locator: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        for row in rows {
            annotations.push(row?);
        }
    }

    let mut book_labels = Vec::new();
    {
        let mut statement = conn.prepare(
            "SELECT b.content_hash, l.name
             FROM book_labels bl
             JOIN books b ON b.id = bl.book_id
             JOIN labels l ON l.id = bl.label_id
             ORDER BY b.id, l.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ManifestBookLabel {
                book: row.get(0)?,
                label: row.get(1)?,
            })
        })?;
        for row in rows {
            book_labels.push(row?);
        }
    }

    let mut settings = Vec::new();
    {
        let mut statement =
            conn.prepare("SELECT key, value, updated_at FROM settings ORDER BY key")?;
        let rows = statement.query_map([], |row| {
            Ok(ManifestSetting {
                key: row.get(0)?,
                value: row.get(1)?,
                updated_at: row.get(2)?,
            })
        })?;
        for row in rows {
            let setting: ManifestSetting = row?;
            if !DEVICE_LOCAL_SETTINGS.contains(&setting.key.as_str()) {
                settings.push(setting);
            }
        }
    }

    let mut downloads = Vec::new();
    {
        let mut statement = conn.prepare(
            "SELECT d.md5, d.title, d.authors, d.year, d.format, d.source, d.mirror_urls,
                    d.state, d.bytes, d.total_bytes, d.error, d.error_code, b.content_hash,
                    d.filename, d.created_at, d.updated_at, d.finished_at
             FROM downloads d LEFT JOIN books b ON b.id = d.book_id
             ORDER BY d.created_at, d.id",
        )?;
        let rows = statement.query_map([], |row| {
            let authors_json: String = row.get(2)?;
            let mirror_json: String = row.get(6)?;
            Ok(ManifestDownload {
                md5: row.get(0)?,
                title: row.get(1)?,
                authors: serde_json::from_str(&authors_json).unwrap_or_default(),
                year: row.get(3)?,
                format: row.get(4)?,
                source: row.get(5)?,
                mirror_urls: serde_json::from_str(&mirror_json).unwrap_or_default(),
                state: row.get(7)?,
                bytes: row.get(8)?,
                total_bytes: row.get(9)?,
                error: row.get(10)?,
                error_code: row.get(11)?,
                book: row.get(12)?,
                filename: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
                finished_at: row.get(16)?,
            })
        })?;
        for row in rows {
            downloads.push(row?);
        }
    }

    let mut narrations = Vec::new();
    {
        let mut statement = conn.prepare(
            "SELECT b.content_hash, n.content_hash, n.quick_key, n.path, n.shape,
                    n.duration_ms, n.source, n.auto_pair, n.missing, n.added_at, n.chapters
             FROM narrations n JOIN books b ON b.id = n.book_id
             ORDER BY b.id",
        )?;
        let rows = statement.query_map([], |row| {
            let shape: String = row.get(4)?;
            let chapters_json: String = row.get(10)?;
            Ok(ManifestNarration {
                book: row.get(0)?,
                content_hash: row.get(1)?,
                quick_key: row.get(2)?,
                path: row.get(3)?,
                shape: NarrationShape::from_code(&shape).ok_or_else(|| {
                    rusqlite::Error::InvalidColumnType(
                        4,
                        "shape".to_owned(),
                        rusqlite::types::Type::Text,
                    )
                })?,
                duration_ms: row.get(5)?,
                source: row.get(6)?,
                auto_pair: row.get::<_, i64>(7)? != 0,
                missing: row.get::<_, i64>(8)? != 0,
                added_at: row.get(9)?,
                chapters: serde_json::from_str(&chapters_json).unwrap_or_default(),
            })
        })?;
        for row in rows {
            narrations.push(row?);
        }
    }
    let objects = super::backup_objects::build(conn)?;
    let stacks = super::backup_stacks::build(conn)?;

    Ok(BackupManifest {
        kind: BACKUP_KIND.to_owned(),
        schema_version: BACKUP_FORMAT_VERSION,
        exported_at: unix_timestamp(),
        shelves,
        books,
        labels,
        book_labels,
        reading_states,
        annotations,
        settings,
        downloads,
        narrations,
        objects,
        stacks,
    })
}

fn read_archive(bytes: &[u8]) -> Result<(BackupManifest, HashMap<String, Vec<u8>>)> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;

    let manifest_bytes = {
        let mut entry = archive
            .by_name(MANIFEST_NAME)
            .map_err(|_| Error::ArchiveCorrupt {
                message: format!("{MANIFEST_NAME} is missing"),
            })?;
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| Error::ArchiveCorrupt {
                message: error.to_string(),
            })?;
        bytes
    };

    let header: BackupHeader =
        serde_json::from_slice(&manifest_bytes).map_err(|error| Error::ArchiveCorrupt {
            message: format!("{MANIFEST_NAME} is not readable: {error}"),
        })?;
    if header.kind != BACKUP_KIND {
        return Err(Error::ArchiveWrongSchema);
    }
    if !(BACKUP_MIN_FORMAT_VERSION..=BACKUP_FORMAT_VERSION).contains(&header.schema_version) {
        return Err(Error::ArchiveUnsupportedVersion {
            found: header.schema_version,
            supported: BACKUP_FORMAT_VERSION,
        });
    }

    let manifest: BackupManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|error| Error::ArchiveCorrupt {
            message: error.to_string(),
        })?;

    let mut covers = HashMap::new();
    for book in &manifest.books {
        let Some(name) = &book.cover_file else {
            continue;
        };
        if !name.starts_with(&format!("{COVERS_DIR}/")) || name.contains("..") {
            continue;
        }
        if let Ok(mut entry) = archive.by_name(name) {
            let mut cover_bytes = Vec::new();
            if entry.read_to_end(&mut cover_bytes).is_ok() {
                covers.insert(name.clone(), cover_bytes);
            }
        }
        // A missing optional cover is not an error: metadata still restores.
    }

    Ok((manifest, covers))
}

fn validate(manifest: &BackupManifest) -> Result<()> {
    let mut ordinals = HashSet::new();
    for shelf in &manifest.shelves {
        if shelf.ordinal < 0 || shelf.width() <= 0 {
            return Err(corrupt("a shelf has an invalid ordinal or width"));
        }
        if !ordinals.insert(shelf.ordinal) {
            return Err(corrupt("two shelves share an ordinal"));
        }
    }

    let mut label_names = HashSet::new();
    for label in &manifest.labels {
        let name = label.name.trim();
        if name.is_empty() || label.colour.trim().is_empty() {
            return Err(corrupt("a label has no name or no colour"));
        }
        if !label_names.insert(name.to_ascii_lowercase()) {
            return Err(corrupt("two labels share a name"));
        }
    }

    let mut hashes = HashSet::new();
    let mut placements = HashSet::new();
    for book in &manifest.books {
        if book.content_hash.trim().is_empty() || !hashes.insert(book.content_hash.clone()) {
            return Err(corrupt("a book has a missing or duplicate content hash"));
        }
        match (book.shelf_ordinal, book.slot_index) {
            (None, None) => {}
            (Some(ordinal), Some(slot)) => {
                if !ordinals.contains(&ordinal) || slot < 0 {
                    return Err(corrupt("a book points at a missing shelf or negative slot"));
                }
                if !placements.insert((ordinal, slot)) {
                    return Err(corrupt("two books share a shelf slot"));
                }
            }
            _ => return Err(corrupt("a book has only half a placement")),
        }
    }

    for link in &manifest.book_labels {
        if !hashes.contains(&link.book) || !label_names.contains(&link.label.to_ascii_lowercase()) {
            return Err(corrupt(
                "a book-label link points at a missing book or label",
            ));
        }
    }
    for book in &manifest.books {
        if let Some(lean) = book.lean_deg
            && (!lean.is_finite() || lean.abs() > crate::models::MAX_BOOK_LEAN_DEGREES)
        {
            return Err(corrupt("a book lean is outside the fixed range"));
        }
        if let Some(offset) = book.foot_offset
            && (!offset.is_finite() || offset.abs() > crate::models::MAX_FOOT_OFFSET_PX)
        {
            return Err(corrupt("a book foot offset is outside the fixed range"));
        }
    }
    for state in &manifest.reading_states {
        if !hashes.contains(&state.book) {
            return Err(corrupt("a reading state points at a missing book"));
        }
        if !(0.0..=1.0).contains(&state.progress) {
            return Err(corrupt("a reading position is outside 0..1"));
        }
    }
    for annotation in &manifest.annotations {
        if !hashes.contains(&annotation.book) || annotation.locator.trim().is_empty() {
            return Err(corrupt("an annotation points at a missing book or locator"));
        }
    }
    for setting in &manifest.settings {
        if setting.key.trim().is_empty() {
            return Err(corrupt("a setting has no key"));
        }
    }
    for download in &manifest.downloads {
        if let Some(book) = &download.book
            && !hashes.contains(book)
        {
            return Err(corrupt("a download points at a missing book"));
        }
    }

    let mut narrated = HashSet::new();
    for narration in &manifest.narrations {
        if !hashes.contains(&narration.book) {
            return Err(corrupt("a narration points at a missing book"));
        }
        if narration.content_hash.trim().is_empty() {
            return Err(corrupt("a narration has no content hash"));
        }
        if !narrated.insert(narration.book.clone()) {
            return Err(corrupt("a book has two narrations"));
        }
        if narration.duration_ms.is_some_and(|duration| duration < 0) {
            return Err(corrupt("a narration has a negative duration"));
        }
        if narration.source != "scan" && narration.source != "acquisition" {
            return Err(corrupt("a narration has an unknown source"));
        }
        if !is_library_relative(&narration.path) {
            return Err(corrupt("a narration path escapes the library folder"));
        }
        for chapter in &narration.chapters {
            if chapter.start_ms < 0 || chapter.duration_ms < 0 {
                return Err(corrupt("a narration chapter has a negative timing"));
            }
            if !is_library_relative(&chapter.path) {
                return Err(corrupt("a chapter path escapes the library folder"));
            }
        }
    }
    super::backup_objects::validate(&manifest.objects, &ordinals, &hashes)?;
    super::backup_stacks::validate(&manifest.stacks, &ordinals, &hashes)?;

    Ok(())
}

/// Archive paths are library-relative: never absolute and never climbing out.
fn is_library_relative(path: &str) -> bool {
    !path.starts_with('/') && !path.split(['/', '\\']).any(|segment| segment == "..")
}

fn merge(
    tx: &Transaction<'_>,
    cover_dir: &Path,
    manifest: &BackupManifest,
    covers: &HashMap<String, Vec<u8>>,
) -> Result<BackupReport> {
    let mut report = BackupReport {
        mode: ImportMode::Merge,
        matched: 0,
        new: 0,
        skipped: 0,
        replaced: 0,
    };

    // Add shelves the archive has and this library does not. Existing shelves
    // keep their width.
    for shelf in &manifest.shelves {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM shelves WHERE ordinal = ?1",
                [shelf.ordinal],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            tx.execute(
                "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
                params![shelf.ordinal, shelf.width()],
            )?;
        }
    }

    let mut label_ids: HashMap<String, i64> = HashMap::new();
    for label in &manifest.labels {
        let id: Option<i64> = tx
            .query_row(
                "SELECT id FROM labels WHERE name = ?1 COLLATE NOCASE",
                [&label.name],
                |row| row.get(0),
            )
            .optional()?;
        let id = match id {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO labels (name, colour, created_at) VALUES (?1, ?2, ?3)",
                    params![label.name.trim(), label.colour, label.created_at],
                )?;
                tx.last_insert_rowid()
            }
        };
        label_ids.insert(label.name.to_ascii_lowercase(), id);
    }

    let mut spaces = load_spaces(tx)?;
    let mut book_ids: HashMap<String, i64> = HashMap::new();

    for book in &manifest.books {
        if let Some(id) = find_book(tx, &book.content_hash)? {
            report.matched += 1;
            book_ids.insert(book.content_hash.clone(), id);
            // Filling a missing cover is additive; an existing cover wins.
            if let Some(path) = install_cover(cover_dir, &book.content_hash, book, covers) {
                tx.execute(
                    "UPDATE books SET cover_path = COALESCE(cover_path, ?1),
                                      cover_source = COALESCE(cover_source, ?2)
                     WHERE id = ?3",
                    params![path, book.cover_source, id],
                )?;
            }
            if book.spine_style.is_some() {
                tx.execute(
                    "UPDATE books SET spine_style = ?1 WHERE id = ?2",
                    params![book.spine_style, id],
                )?;
            }
            // A pose is additive on merge: a local pose the reader already set
            // wins, and an unposed book adopts the archive's lean and foot.
            merge_pose(tx, id, book)?;
            install_provenance(tx, id, book)?;
            continue;
        }

        report.new += 1;
        let (shelf_id, slot_index) = place_book(
            tx,
            &mut spaces,
            book.shelf_ordinal,
            book.slot_index,
            &book.content_hash,
            &book.title,
            &book.authors,
        )?;
        let cover_path = install_cover(cover_dir, &book.content_hash, book, covers);
        let file_cover_path = install_file_cover(cover_dir, &book.content_hash, book, covers)
            .or_else(|| cover_path.clone());
        insert_book(
            tx,
            book,
            Some(shelf_id),
            Some(slot_index),
            cover_path.as_deref(),
            file_cover_path.as_deref(),
        )?;
        let id = tx.last_insert_rowid();
        install_provenance(tx, id, book)?;
        install_pose(tx, id, book)?;
        book_ids.insert(book.content_hash.clone(), id);
    }

    // A local narration always wins a merge; the archive fills a Book that has
    // none, so merging never replaces what the reader already has.
    for narration in &manifest.narrations {
        let Some(book_id) = book_ids.get(&narration.book) else {
            continue;
        };
        if !book_has_narration(tx, *book_id)? {
            insert_narration(tx, *book_id, narration)?;
        }
    }

    for link in &manifest.book_labels {
        let (Some(book_id), Some(label_id)) = (
            book_ids.get(&link.book),
            label_ids.get(&link.label.to_ascii_lowercase()),
        ) else {
            continue;
        };
        tx.execute(
            "INSERT OR IGNORE INTO book_labels (book_id, label_id) VALUES (?1, ?2)",
            params![book_id, label_id],
        )?;
    }

    for state in &manifest.reading_states {
        let Some(book_id) = book_ids.get(&state.book) else {
            continue;
        };
        match read_reading_state(tx, *book_id)? {
            None => insert_reading_state(tx, *book_id, state)?,
            Some(existing) if is_newer(state, &existing) => {
                update_reading_state(tx, *book_id, state)?;
            }
            Some(_) => report.skipped += 1,
        }
    }

    for annotation in &manifest.annotations {
        let Some(book_id) = book_ids.get(&annotation.book) else {
            continue;
        };
        tx.execute(
            "INSERT INTO annotations
                 (book_id, kind, colour, note, locator, created_at, updated_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
             WHERE NOT EXISTS (
                 SELECT 1 FROM annotations
                 WHERE book_id = ?1 AND kind = ?2 AND locator = ?5 AND created_at = ?6
             )",
            params![
                book_id,
                annotation.kind,
                annotation.colour,
                annotation.note,
                annotation.locator,
                annotation.created_at,
                annotation.updated_at
            ],
        )?;
    }

    for setting in &manifest.settings {
        tx.execute(
            "INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![setting.key, setting.value, setting.updated_at],
        )?;
    }

    for download in &manifest.downloads {
        let book_id = download
            .book
            .as_ref()
            .and_then(|hash| book_ids.get(hash))
            .copied();
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM downloads WHERE md5 = ?1 AND created_at = ?2 AND title = ?3",
                params![download.md5, download.created_at, download.title],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            insert_download(tx, download, book_id)?;
        }
    }

    super::backup_objects::install(tx, &manifest.objects, true)?;
    super::backup_stacks::install(tx, &manifest.stacks, true)?;
    ensure_shelves_fit(tx)?;
    // Piles and board objects install after placement and are not counted by
    // it, so the merged row can still paint past the drawn board. The schema-21
    // fit pass runs here, inside the import transaction, exactly as it runs
    // on a database upgrade: an archive never lands a row wider than the case.
    crate::migrations::board_fit::fit_shelves_to_drawn_board(tx)?;

    Ok(report)
}

fn replace(
    tx: &Transaction<'_>,
    cover_dir: &Path,
    manifest: &BackupManifest,
    covers: &HashMap<String, Vec<u8>>,
) -> Result<BackupReport> {
    let mut matched = 0;
    let mut new = 0;
    for book in &manifest.books {
        if find_book(tx, &book.content_hash)?.is_some() {
            matched += 1;
        } else {
            new += 1;
        }
    }
    let existing: i64 = tx.query_row("SELECT COUNT(*) FROM books", [], |row| row.get(0))?;

    // Clear catalogue metadata only. Book files live outside this database and
    // are never touched by a restore.
    tx.execute("DELETE FROM annotations", [])?;
    tx.execute("DELETE FROM reading_state", [])?;
    tx.execute("DELETE FROM book_labels", [])?;
    tx.execute("DELETE FROM downloads", [])?;
    tx.execute("DELETE FROM book_pose", [])?;
    tx.execute("DELETE FROM narrations", [])?;
    tx.execute("DELETE FROM stack_member", [])?;
    tx.execute("DELETE FROM shelf_object", [])?;
    tx.execute("DELETE FROM books", [])?;
    tx.execute("DELETE FROM labels", [])?;
    tx.execute("DELETE FROM shelves", [])?;
    // The SAF folder grant is device-local, not catalogue data. A restore must
    // not disconnect the library the user is currently reading from.
    tx.execute(
        "DELETE FROM settings WHERE key NOT IN ('library_folder_uri', 'library_folder_name')",
        [],
    )?;

    if manifest.shelves.is_empty() {
        tx.execute(
            "INSERT INTO shelves (ordinal, width_px) VALUES (0, ?1)",
            [DEFAULT_SHELF_WIDTH_PX],
        )?;
    }
    let mut shelf_ids: HashMap<i64, i64> = HashMap::new();
    for shelf in &manifest.shelves {
        tx.execute(
            "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
            params![shelf.ordinal, shelf.width()],
        )?;
        shelf_ids.insert(shelf.ordinal, tx.last_insert_rowid());
    }

    let mut label_ids: HashMap<String, i64> = HashMap::new();
    for label in &manifest.labels {
        tx.execute(
            "INSERT INTO labels (name, colour, created_at) VALUES (?1, ?2, ?3)",
            params![label.name.trim(), label.colour, label.created_at],
        )?;
        label_ids.insert(label.name.to_ascii_lowercase(), tx.last_insert_rowid());
    }

    let mut book_ids: HashMap<String, i64> = HashMap::new();
    for book in &manifest.books {
        let shelf_id = book
            .shelf_ordinal
            .and_then(|ordinal| shelf_ids.get(&ordinal))
            .copied();
        let cover_path = install_cover(cover_dir, &book.content_hash, book, covers);
        let file_cover_path = install_file_cover(cover_dir, &book.content_hash, book, covers)
            .or_else(|| cover_path.clone());
        insert_book(
            tx,
            book,
            shelf_id,
            book.slot_index,
            cover_path.as_deref(),
            file_cover_path.as_deref(),
        )?;
        let id = tx.last_insert_rowid();
        install_provenance(tx, id, book)?;
        install_pose(tx, id, book)?;
        book_ids.insert(book.content_hash.clone(), id);
    }

    for narration in &manifest.narrations {
        let Some(book_id) = book_ids.get(&narration.book) else {
            continue;
        };
        insert_narration(tx, *book_id, narration)?;
    }

    for link in &manifest.book_labels {
        let (Some(book_id), Some(label_id)) = (
            book_ids.get(&link.book),
            label_ids.get(&link.label.to_ascii_lowercase()),
        ) else {
            continue;
        };
        tx.execute(
            "INSERT OR IGNORE INTO book_labels (book_id, label_id) VALUES (?1, ?2)",
            params![book_id, label_id],
        )?;
    }

    for state in &manifest.reading_states {
        let Some(book_id) = book_ids.get(&state.book) else {
            continue;
        };
        insert_reading_state(tx, *book_id, state)?;
    }

    for annotation in &manifest.annotations {
        let Some(book_id) = book_ids.get(&annotation.book) else {
            continue;
        };
        tx.execute(
            "INSERT INTO annotations
                 (book_id, kind, colour, note, locator, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                book_id,
                annotation.kind,
                annotation.colour,
                annotation.note,
                annotation.locator,
                annotation.created_at,
                annotation.updated_at
            ],
        )?;
    }

    for setting in &manifest.settings {
        // Ignore device-local keys if an archive happens to carry them; the
        // current folder grant wins.
        tx.execute(
            "INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![setting.key, setting.value, setting.updated_at],
        )?;
    }

    for download in &manifest.downloads {
        let book_id = download
            .book
            .as_ref()
            .and_then(|hash| book_ids.get(hash))
            .copied();
        insert_download(tx, download, book_id)?;
    }

    super::backup_objects::install(tx, &manifest.objects, false)?;
    super::backup_stacks::install(tx, &manifest.stacks, false)?;

    // Replace installs the archive's shelves, books and piles exactly as
    // written, and a pre-21 archive carries the prototype's 640 px floor
    // plan: without this pass a restore on a current install would recreate
    // shelves packed past the drawn board, with no later migration to
    // repair them. The schema-21 fit splits any such row in place, in
    // order, inside this transaction.
    crate::migrations::board_fit::fit_shelves_to_drawn_board(tx)?;

    Ok(BackupReport {
        mode: ImportMode::Replace,
        matched,
        new,
        skipped: 0,
        replaced: existing as usize,
    })
}

fn find_book(conn: &Connection, hash: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM books WHERE content_hash = ?1",
            [hash],
            |row| row.get(0),
        )
        .optional()?)
}

fn book_has_narration(conn: &Connection, book_id: i64) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM narrations WHERE book_id = ?1",
        [book_id],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn insert_narration(conn: &Connection, book_id: i64, narration: &ManifestNarration) -> Result<()> {
    let chapters = serde_json::to_string(&narration.chapters).map_err(json_error)?;
    let added_at = if narration.added_at > 0 {
        narration.added_at
    } else {
        unix_timestamp()
    };
    conn.execute(
        "INSERT INTO narrations (
             book_id, path, content_hash, shape, duration_ms, source, missing,
             added_at, auto_pair, quick_key, chapters
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            book_id,
            narration.path,
            narration.content_hash,
            narration.shape.as_str(),
            narration.duration_ms,
            narration.source,
            i64::from(narration.missing as u8),
            added_at,
            i64::from(narration.auto_pair as u8),
            narration.quick_key,
            chapters,
        ],
    )?;
    Ok(())
}

/// Restore one book's stored pose: its lean and its foot offset.
///
/// A missing, zero or out-of-range value writes nothing: absence means `0`, and
/// the row clamps on render anyway. Both values land in one `book_pose` row so
/// the binding keeps the two poses the archive shipped.
fn install_pose(conn: &Connection, book_id: i64, book: &ManifestBook) -> Result<()> {
    let lean = book.lean_deg.filter(|lean| {
        lean.is_finite() && *lean != 0.0 && lean.abs() <= crate::models::MAX_BOOK_LEAN_DEGREES
    });
    let foot = book.foot_offset.filter(|offset| {
        offset.is_finite() && *offset != 0.0 && offset.abs() <= crate::models::MAX_FOOT_OFFSET_PX
    });
    if lean.is_none() && foot.is_none() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO book_pose (book_id, lean_deg, foot_offset, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(book_id) DO UPDATE SET
             lean_deg = CASE WHEN ?2 <> 0 THEN ?2 ELSE book_pose.lean_deg END,
             foot_offset = CASE WHEN ?3 <> 0 THEN ?3 ELSE book_pose.foot_offset END,
             updated_at = ?4",
        params![
            book_id,
            lean.unwrap_or(0.0),
            foot.unwrap_or(0.0),
            unix_timestamp()
        ],
    )?;
    Ok(())
}

/// Merge one archive book's pose into an existing library row.
///
/// A pose the reader already set locally wins field by field, so importing an
/// archive never overwrites a hand-placed lean or foot; a value the archive
/// has and the local book lacks is adopted.
fn merge_pose(conn: &Connection, book_id: i64, book: &ManifestBook) -> Result<()> {
    let lean = book.lean_deg.filter(|lean| {
        lean.is_finite() && *lean != 0.0 && lean.abs() <= crate::models::MAX_BOOK_LEAN_DEGREES
    });
    let foot = book.foot_offset.filter(|offset| {
        offset.is_finite() && *offset != 0.0 && offset.abs() <= crate::models::MAX_FOOT_OFFSET_PX
    });
    if lean.is_none() && foot.is_none() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO book_pose (book_id, lean_deg, foot_offset, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(book_id) DO UPDATE SET
             lean_deg = CASE WHEN book_pose.lean_deg = 0 THEN excluded.lean_deg
                             ELSE book_pose.lean_deg END,
             foot_offset = CASE WHEN book_pose.foot_offset = 0 THEN excluded.foot_offset
                                ELSE book_pose.foot_offset END",
        params![
            book_id,
            lean.unwrap_or(0.0),
            foot.unwrap_or(0.0),
            unix_timestamp()
        ],
    )?;
    Ok(())
}

fn insert_book(
    conn: &Connection,
    book: &ManifestBook,
    shelf_id: Option<i64>,
    slot_index: Option<i64>,
    cover_path: Option<&str>,
    file_cover_path: Option<&str>,
) -> Result<()> {
    let authors = serde_json::to_string(&book.authors).map_err(json_error)?;
    conn.execute(
        // A restored book has no device-local path yet. The next scan matches it
        // by content hash and fills the path from the file it actually finds.
        "INSERT INTO books (
             content_hash, quick_key, path, format, title, authors, series, language,
             description, publisher, published_date, identifier, page_count, cover_path,
             cover_source, added_at, shelf_id, slot_index,
             file_cover_path, file_cover_source, file_description, spine_style
         ) VALUES (?1, NULL, '', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        params![
            book.content_hash,
            book.format,
            book.title,
            authors,
            book.series,
            book.language,
            book.description,
            book.publisher,
            book.published_date,
            book.identifier,
            book.page_count,
            cover_path,
            book.cover_source,
            book.added_at,
            shelf_id,
            slot_index,
            file_cover_path,
            book.file_cover_source.or(book.cover_source),
            book.description,
            book.spine_style,
        ],
    )?;
    Ok(())
}

fn install_file_cover(
    cover_dir: &Path,
    hash: &str,
    book: &ManifestBook,
    covers: &HashMap<String, Vec<u8>>,
) -> Option<String> {
    let bytes = covers.get(book.file_cover_file.as_deref()?)?;
    if bytes.is_empty() {
        return None;
    }
    let path = cover_dir.join(format!("{hash}-file.jpg"));
    if !path.is_file() {
        fs::create_dir_all(path.parent()?).ok()?;
        fs::write(&path, bytes).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

fn install_provenance(conn: &Connection, book_id: i64, book: &ManifestBook) -> Result<()> {
    for entry in &book.provenance {
        if entry.field != "description" && entry.field != "cover" {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO field_provenance (book_id, field, source, source_url)
             VALUES (?1, ?2, ?3, ?4)",
            params![book_id, entry.field, entry.source, entry.source_url],
        )?;
    }
    Ok(())
}

fn install_cover(
    cover_dir: &Path,
    hash: &str,
    book: &ManifestBook,
    covers: &HashMap<String, Vec<u8>>,
) -> Option<String> {
    let bytes = covers.get(book.cover_file.as_deref()?)?;
    if bytes.is_empty() {
        return None;
    }
    let path = cover::cover_path(cover_dir, hash);
    if !path.is_file() {
        fs::create_dir_all(path.parent()?).ok()?;
        fs::write(&path, bytes).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

struct ExistingReadingState {
    progress: f64,
    last_opened_at: Option<i64>,
    finished_at: Option<i64>,
}

fn read_reading_state(conn: &Connection, book_id: i64) -> Result<Option<ExistingReadingState>> {
    Ok(conn
        .query_row(
            "SELECT progress, last_opened_at, finished_at
             FROM reading_state WHERE book_id = ?1",
            [book_id],
            |row| {
                Ok(ExistingReadingState {
                    progress: row.get(0)?,
                    last_opened_at: row.get(1)?,
                    finished_at: row.get(2)?,
                })
            },
        )
        .optional()?)
}

fn is_newer(incoming: &ManifestReadingState, existing: &ExistingReadingState) -> bool {
    let incoming_recency = recency(incoming.last_opened_at, incoming.finished_at);
    let existing_recency = recency(existing.last_opened_at, existing.finished_at);
    if incoming_recency != existing_recency {
        return incoming_recency > existing_recency;
    }
    if incoming.finished_at.unwrap_or(0) != existing.finished_at.unwrap_or(0) {
        return incoming.finished_at.unwrap_or(0) > existing.finished_at.unwrap_or(0);
    }
    // A tie on timestamps still lets real forward progress through, but never
    // moves a reader backwards.
    incoming.progress > existing.progress
}

fn recency(last_opened_at: Option<i64>, finished_at: Option<i64>) -> i64 {
    last_opened_at.unwrap_or(0).max(finished_at.unwrap_or(0))
}

fn insert_reading_state(
    conn: &Connection,
    book_id: i64,
    state: &ManifestReadingState,
) -> Result<()> {
    conn.execute(
        "INSERT INTO reading_state
             (book_id, status, status_source, progress, locator, audio_position_ms,
              last_opened_at, finished_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            book_id,
            state.status,
            state.status_source,
            state.progress,
            state.locator,
            state.audio_position_ms,
            state.last_opened_at,
            state.finished_at
        ],
    )?;
    Ok(())
}

fn update_reading_state(
    conn: &Connection,
    book_id: i64,
    state: &ManifestReadingState,
) -> Result<()> {
    conn.execute(
        "UPDATE reading_state SET status = ?1, status_source = ?2, progress = ?3,
                                  locator = ?4, audio_position_ms = ?5,
                                  last_opened_at = ?6, finished_at = ?7
         WHERE book_id = ?8",
        params![
            state.status,
            state.status_source,
            state.progress,
            state.locator,
            state.audio_position_ms,
            state.last_opened_at,
            state.finished_at,
            book_id
        ],
    )?;
    Ok(())
}

fn insert_download(
    conn: &Connection,
    download: &ManifestDownload,
    book_id: Option<i64>,
) -> Result<()> {
    let authors = serde_json::to_string(&download.authors).map_err(json_error)?;
    let mirrors = serde_json::to_string(&download.mirror_urls).map_err(json_error)?;
    // A download that was running when the backup was taken is safe to resume.
    let state = if download.state == DownloadState::Running {
        DownloadState::Queued
    } else {
        download.state
    };
    conn.execute(
        "INSERT INTO downloads (
             md5, title, authors, year, format, source, mirror_urls, state, bytes,
             total_bytes, error, error_code, book_id, filename, created_at, updated_at,
             finished_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            download.md5,
            download.title,
            authors,
            download.year,
            download.format,
            download.source,
            mirrors,
            state,
            download.bytes,
            download.total_bytes,
            download.error,
            download.error_code,
            book_id,
            download.filename,
            download.created_at,
            download.updated_at,
            download.finished_at
        ],
    )?;
    Ok(())
}

fn corrupt(message: &str) -> Error {
    Error::ArchiveCorrupt {
        message: message.to_owned(),
    }
}

fn zip_error(error: zip::result::ZipError) -> Error {
    Error::ArchiveCorrupt {
        message: error.to_string(),
    }
}

fn json_error(error: serde_json::Error) -> Error {
    Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
