//! The acquisition download queue and landing a finished file.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::mp3_set::single_shape;
use super::pairing::{PairCandidate, folder_of, pick_pair_target, unpaired_text_books};
use super::placement::{NewBook, allocate_slot, insert_book, load_shelf_slots};
use super::{Service, unix_timestamp};
use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};
use crate::models::{
    BookFormat, CoverSource, Download, DownloadPhase, DownloadRequest, Landing, NarrationShape,
    StoredNarrationChapter,
};
use crate::source::ScannedBook;
use crate::spine_width::spine_width_px;
use crate::{cover, identity, metadata};

const DOWNLOAD_COLUMNS: &str =
    "id, md5, title, authors, year, format, source, mirror_urls, state, mirror, phase,
     bytes, total_bytes, error, error_code, book_id, filename, created_at, finished_at,
     part_number, part_count, cover_url";

impl Service {
    /// Put interrupted rows back in the queue. A row that was running when the
    /// process died keeps its bytes so the next attempt can use a Range.
    ///
    /// Only the start of a worker calls this: a live transfer is also
    /// `running`, so calling it while a worker is alive would requeue a
    /// transfer that is already moving (the shell has one worker per process
    /// and keeps the service alive across a swipe).
    pub fn recover_downloads(&self) -> Result<()> {
        let conn = self.connection()?;
        let recovered = conn.execute(
            "UPDATE downloads SET state = 'queued', phase = 'queued', updated_at = ?1
             WHERE state = 'running'",
            [unix_timestamp()],
        )?;
        if recovered > 0 {
            // A row was still `running` at launch, which means the previous
            // process went away without finishing it: the system killed the
            // service, the user force-stopped the app, or it crashed. The
            // diagnostic explains why a transfer stopped in a bug report.
            log_event(
                Level::Warn,
                "download.recovered",
                &format!(
                    "{recovered} interrupted download(s) were still running at launch; requeued with their bytes"
                ),
            );
        }
        Ok(())
    }

    /// Persist a queued download. An active row for the same md5 is returned
    /// instead of being queued twice.
    pub fn insert_download(&self, request: &DownloadRequest) -> Result<Download> {
        let conn = self.connection()?;
        if let Some(existing) = active_download_for_md5(&conn, &request.md5)? {
            return Ok(existing);
        }
        let authors = serde_json::to_string(&request.authors).map_err(|error| {
            Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
        })?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO downloads (
                 md5, title, authors, year, format, source, mirror_urls, state, phase,
                 bytes, created_at, updated_at, cover_url
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'queued', 'queued', 0, ?8, ?8, ?9)",
            params![
                request.md5.trim().to_ascii_lowercase(),
                request.title,
                authors,
                request.year,
                request.format,
                request.source,
                serde_json::to_string(&request.mirror_urls).unwrap_or_else(|_| "[]".to_owned()),
                now,
                request.cover_url
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(download_by_id(&conn, id)?)
    }

    /// Record a completed duplicate without touching the network.
    pub fn insert_duplicate_download(
        &self,
        request: &DownloadRequest,
        book_id: Option<i64>,
        filename: Option<&str>,
    ) -> Result<Download> {
        let conn = self.connection()?;
        if let Some(existing) = active_download_for_md5(&conn, &request.md5)? {
            return Ok(existing);
        }
        let authors = serde_json::to_string(&request.authors).map_err(|error| {
            Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
        })?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO downloads (
                 md5, title, authors, year, format, source, mirror_urls, state,
                 bytes, error, error_code, book_id, filename, created_at, updated_at,
                 finished_at, cover_url
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'completed', 0,
                       'Already in your library', 'duplicate', ?8, ?9, ?10, ?10, ?10, ?11)",
            params![
                request.md5.trim().to_ascii_lowercase(),
                request.title,
                authors,
                request.year,
                request.format,
                request.source,
                serde_json::to_string(&request.mirror_urls).unwrap_or_else(|_| "[]".to_owned()),
                book_id,
                filename.and_then(download_basename),
                now,
                request.cover_url
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(download_by_id(&conn, id)?)
    }

    /// The newest completed download for an md5, used for the pre-fetch check.
    pub fn completed_download_for_md5(&self, md5: &str) -> Result<Option<Download>> {
        let conn = self.connection()?;
        let row = conn
            .query_row(
                &format!(
                    "SELECT {DOWNLOAD_COLUMNS} FROM downloads
                     WHERE md5 = ?1 COLLATE NOCASE AND state = 'completed'
                     ORDER BY finished_at DESC, id DESC LIMIT 1"
                ),
                [md5.trim()],
                download_from_row,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_downloads(&self) -> Result<Vec<Download>> {
        let conn = self.connection()?;
        let mut statement = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLUMNS} FROM downloads
             ORDER BY created_at DESC, id DESC"
        ))?;
        let rows = statement
            .query_map([], download_from_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Move up to `limit` queued rows into `running` and return them.
    pub fn claim_queued_downloads(&self, limit: usize) -> Result<Vec<Download>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.connection()?;
        let ids: Vec<i64> = {
            let mut statement = conn.prepare(
                "SELECT id FROM downloads WHERE state = 'queued'
                 ORDER BY created_at, id LIMIT ?1",
            )?;
            let rows = statement.query_map([limit as i64], |row| row.get::<_, i64>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let now = unix_timestamp();
        for id in &ids {
            conn.execute(
                "UPDATE downloads SET state = 'running', phase = 'resolving',
                                        updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
        }
        ids.into_iter()
            .map(|id| download_by_id(&conn, id).map_err(Error::from))
            .collect()
    }

    pub fn update_download_progress(
        &self,
        id: i64,
        bytes: u64,
        total: Option<u64>,
        phase: DownloadPhase,
    ) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "UPDATE downloads SET bytes = ?1, total_bytes = COALESCE(?2, total_bytes),
                                  phase = ?3, updated_at = ?4
             WHERE id = ?5 AND state = 'running'",
            params![
                bytes as i64,
                total.map(|value| value as i64),
                phase,
                unix_timestamp(),
                id
            ],
        )?;
        Ok(())
    }

    /// Move a running row to another phase without changing its byte counters.
    pub fn update_download_phase(&self, id: i64, phase: DownloadPhase) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "UPDATE downloads SET phase = ?1, updated_at = ?2
             WHERE id = ?3 AND state = 'running'",
            params![phase, unix_timestamp(), id],
        )?;
        Ok(())
    }

    /// Record which part of a multi-file set is in flight. Single files and
    /// torrents never call this, so their rows keep both columns null.
    pub fn update_download_part(&self, id: i64, part_number: u32, part_count: u32) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "UPDATE downloads SET part_number = ?1, part_count = ?2, updated_at = ?3
             WHERE id = ?4 AND state = 'running'",
            params![part_number, part_count, unix_timestamp(), id],
        )?;
        Ok(())
    }

    /// Record which mirror a running row is using, and optionally a transient
    /// note that the UI can show while failover is in progress. Looking for a
    /// mirror is the `resolving` phase.
    pub fn update_download_attempt(&self, id: i64, mirror: &str, note: Option<&str>) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "UPDATE downloads SET mirror = ?1, error = ?2, phase = 'resolving',
                                  updated_at = ?3
             WHERE id = ?4 AND state = 'running'",
            params![mirror, note, unix_timestamp(), id],
        )?;
        Ok(())
    }

    pub fn complete_download(
        &self,
        id: i64,
        book_id: i64,
        filename: &str,
        duplicate: bool,
    ) -> Result<()> {
        let conn = self.connection()?;
        let now = unix_timestamp();
        let (error, code) = if duplicate {
            (Some("Already in your library"), Some("duplicate"))
        } else {
            (None, None)
        };
        // Only a bare filename may cross the command wire. A caller that hands
        // us a library path (or nothing at all) records no filename.
        let filename = download_basename(filename);
        conn.execute(
            "UPDATE downloads SET state = 'completed', book_id = ?1, filename = ?2,
                                  error = ?3, error_code = ?4, phase = NULL,
                                  finished_at = ?5, updated_at = ?5
             WHERE id = ?6 AND state <> 'cancelled'",
            params![book_id, filename, error, code, now, id],
        )?;
        Ok(())
    }

    pub fn fail_download(&self, id: i64, code: &str, message: &str) -> Result<()> {
        let conn = self.connection()?;
        let now = unix_timestamp();
        conn.execute(
            "UPDATE downloads SET state = 'failed', error = ?1, error_code = ?2,
                                  phase = NULL, finished_at = ?3, updated_at = ?3
             WHERE id = ?4 AND state <> 'cancelled'",
            params![message, code, now, id],
        )?;
        Ok(())
    }

    pub fn mark_download_cancelled(&self, id: i64) -> Result<()> {
        let conn = self.connection()?;
        let now = unix_timestamp();
        conn.execute(
            "UPDATE downloads SET state = 'cancelled', error = NULL, error_code = NULL,
                                  phase = NULL, finished_at = ?1, updated_at = ?1
             WHERE id = ?2 AND state IN ('queued', 'running', 'failed')",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn retry_download(&self, id: i64) -> Result<Download> {
        let conn = self.connection()?;
        let changed = conn.execute(
            "UPDATE downloads SET state = 'queued', error = NULL, error_code = NULL,
                                  mirror = NULL, phase = 'queued', finished_at = NULL,
                                  part_number = NULL, part_count = NULL,
                                  updated_at = ?1
             WHERE id = ?2 AND state IN ('failed', 'cancelled')",
            params![unix_timestamp(), id],
        )?;
        if changed == 0 {
            return Err(Error::DownloadNotFound { id });
        }
        Ok(download_by_id(&conn, id)?)
    }

    /// The catalogue id for a content hash, used for the post-download dedupe.
    pub fn find_book_by_hash(&self, hash: &str) -> Result<Option<i64>> {
        find_book_by_hash(self, hash)
    }

    /// The jacket URL a queued result carried, if any. It stays on the row so
    /// an import after an app restart can still apply it; the UI never needs it.
    pub fn download_cover_url(&self, id: i64) -> Result<Option<String>> {
        let conn = self.connection()?;
        let url = conn
            .query_row(
                "SELECT cover_url FROM downloads WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(url)
    }

    /// Hash and ingest a downloaded file already written at `path`.
    ///
    /// `path` is the library-relative path the sink actually created, so the
    /// catalogue records the Book folder and not the library root. If the bytes
    /// already exist, nothing is written to the catalogue and the existing book
    /// is returned so the queue can link to it.
    pub fn land_download(&self, path: &str, bytes: &[u8]) -> Result<Landing> {
        let name = crate::library_layout::basename(path);
        let format = match Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("epub") => BookFormat::Epub,
            Some("pdf") => BookFormat::Pdf,
            _ => return Err(Error::DownloadInvalidBook),
        };
        let content_hash = identity::content_hash(bytes);
        if let Some(book_id) = find_book_by_hash(self, &content_hash)? {
            return Ok(Landing::Duplicate { book_id });
        }
        let parsed =
            metadata::extract(format, bytes, name).map_err(|_| Error::DownloadInvalidBook)?;
        let cover = cover::ensure(
            &self.cover_dir,
            &content_hash,
            parsed.cover.as_deref(),
            if parsed.cover_rendered {
                CoverSource::Rendered
            } else {
                CoverSource::Embedded
            },
        );
        let quick_key = identity::quick_key(bytes);
        let scanned = ScannedBook {
            name: name.to_owned(),
            path: path.to_owned(),
            handle: String::new(),
            format,
        };

        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let mut shelves = load_shelf_slots(&tx)?;
        let width_px = spine_width_px(
            &content_hash,
            parsed.title.as_deref().unwrap_or(""),
            &parsed.authors,
        );
        let (shelf_id, slot_index, shelf_ordinal, _) = allocate_slot(&tx, &mut shelves, width_px)?;
        insert_book(
            &tx,
            NewBook {
                scanned: &scanned,
                content_hash: &content_hash,
                quick_key: &quick_key,
                metadata: &parsed,
                cover: cover.as_ref(),
                shelf_id,
                slot_index,
                added_at: unix_timestamp(),
            },
        )?;
        let book_id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Landing::Added {
            book_id,
            shelf_id,
            shelf_ordinal,
        })
    }

    /// Land a narration that the download queue wrote through its sink.
    ///
    /// The scan's pairing rule is applied here too, and comes from the same
    /// function: a co-located text Book, an exact normalised title with
    /// identical authors, or the only unpaired text Book in the library takes
    /// the narration instead of a second Book appearing on the shelf. Two or
    /// more unpaired text Books wait for the Flip. Everything else becomes one
    /// audio Book with one narration and its parts in listening order.
    pub(crate) fn land_audio_download(
        &self,
        download: &Download,
        folder: Option<&str>,
        files: &[LandedAudioFile],
        online_cover: Option<&[u8]>,
    ) -> Result<Landing> {
        let title = download.title.as_str();
        let authors = download.authors.as_slice();
        let Some(first) = files.first() else {
            return Err(Error::DownloadInvalidBook);
        };
        // The shape and path follow the files actually landed, exactly as the
        // scan would read them: two or more files are a set; one file is its
        // own narration, even when the download put it in a folder.
        let (shape, narration_path) = narration_layout(files, folder);
        // A set's identity is its ordered files. A single file standing on its
        // own is identified by its own bytes, as the scan hashes a container or
        // a loose MP3; a lone MP3 inside a folder is the scan's one-chapter set
        // and keeps that folder's set identity.
        let set_identity = files.len() > 1 || (shape == NarrationShape::Mp3Set && folder.is_some());
        let content_hash = if set_identity {
            identity::set_content_hash(
                &files
                    .iter()
                    .map(|file| (file.content_hash.clone(), file.bytes))
                    .collect::<Vec<_>>(),
            )
        } else {
            first.content_hash.clone()
        };
        let quick_key = if set_identity {
            identity::set_quick_key(
                &files
                    .iter()
                    .map(|file| (file.quick_key.clone(), file.bytes))
                    .collect::<Vec<_>>(),
            )
        } else {
            first.quick_key.clone()
        };

        let mut conn = self.connection()?;
        let tx = conn.transaction()?;

        let existing: Option<i64> = tx
            .query_row(
                "SELECT book_id FROM narrations WHERE content_hash = ?1
                 UNION SELECT id FROM books WHERE content_hash = ?1
                 LIMIT 1",
                [&content_hash],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(book_id) = existing {
            return Ok(Landing::Duplicate { book_id });
        }

        let duration_ms = if set_identity {
            files
                .iter()
                .map(|file| file.duration_ms.unwrap_or(0))
                .fold(0i64, i64::saturating_add)
        } else {
            first.duration_ms.unwrap_or(0)
        };
        let chapters = chapters_for(files, &shape);

        // The scan's pairing rule, shared rather than copied: a co-located text
        // Book, an exact title with identical authors, or the only unpaired
        // text Book in the library. Two or more unpaired Books wait for the
        // Flip instead of guessing.
        let target = {
            let candidates: Vec<PairCandidate> = unpaired_text_books(&tx)?;
            pick_pair_target(folder_of(&narration_path), title, authors, &candidates)
                .map(|index| candidates[index].book_id)
        };

        if let Some(book_id) = target {
            insert_narration(
                &tx,
                book_id,
                &narration_path,
                &content_hash,
                &quick_key,
                shape,
                duration_ms,
                &chapters,
            )?;
            let (shelf_id, slot_index): (Option<i64>, Option<i64>) = tx.query_row(
                "SELECT shelf_id, slot_index FROM books WHERE id = ?1",
                [book_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let shelf_ordinal: i64 = shelf_id
                .map(|shelf_id| {
                    tx.query_row(
                        "SELECT ordinal FROM shelves WHERE id = ?1",
                        [shelf_id],
                        |row| row.get(0),
                    )
                })
                .transpose()?
                .unwrap_or(0);
            let _ = slot_index;
            tx.commit()?;
            return Ok(Landing::Added {
                book_id,
                shelf_id: shelf_id.unwrap_or(0),
                shelf_ordinal,
            });
        }

        let mut shelves = load_shelf_slots(&tx)?;
        let width_px = spine_width_px(&content_hash, title, authors);
        let (shelf_id, slot_index, shelf_ordinal, _) =
            allocate_slot(&tx, &mut shelves, width_px)?;
        let parsed = metadata::ParsedMetadata {
            title: Some(title.to_owned())
                .filter(|title| !title.trim().is_empty())
                .or_else(|| first.title.clone()),
            authors: authors.to_vec(),
            duration_ms: Some(duration_ms),
            ..metadata::ParsedMetadata::default()
        };
        let cover = online_cover
            .and_then(|bytes| acquisition_cover(&self.cover_dir, bytes))
            .or_else(|| {
                cover::ensure(&self.cover_dir, &content_hash, None, CoverSource::Generated)
            });
        let scanned = ScannedBook {
            name: narration_path.clone(),
            path: narration_path.clone(),
            handle: String::new(),
            format: BookFormat::Audio,
        };
        insert_book(
            &tx,
            NewBook {
                scanned: &scanned,
                content_hash: &content_hash,
                quick_key: &quick_key,
                metadata: &parsed,
                cover: cover.as_ref(),
                shelf_id,
                slot_index,
                added_at: unix_timestamp(),
            },
        )?;
        let book_id = tx.last_insert_rowid();
        if cover
            .as_ref()
            .is_some_and(|(_, source)| *source == CoverSource::AudiobookBay)
        {
            // An acquisition jacket is not a file cover: the recording itself
            // supplied none. Keep it as the current cover and record where it
            // came from so enrichment does not replace it.
            tx.execute(
                "UPDATE books SET file_cover_path = NULL, file_cover_source = NULL
                 WHERE id = ?1",
                [book_id],
            )?;
            let cover_url: Option<String> = tx
                .query_row(
                    "SELECT cover_url FROM downloads WHERE id = ?1",
                    [download.id],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            crate::enrichment::write_provenance(
                &tx,
                book_id,
                "cover",
                crate::enrichment::SOURCE_AUDIOBOOKBAY,
                cover_url.as_deref(),
            )?;
        }
        insert_narration(
            &tx,
            book_id,
            &narration_path,
            &content_hash,
            &quick_key,
            shape,
            duration_ms,
            &chapters,
        )?;
        tx.commit()?;
        Ok(Landing::Added {
            book_id,
            shelf_id,
            shelf_ordinal,
        })
    }
}

/// One audio file the download queue wrote and measured.
pub(crate) struct LandedAudioFile {
    /// The name the sink wrote, relative to the library root.
    pub name: String,
    /// The narration path: the file itself, or the folder for a set.
    pub path: String,
    pub content_hash: String,
    pub quick_key: String,
    pub bytes: u64,
    pub duration_ms: Option<i64>,
    pub title: Option<String>,
}

/// The shape and narration path the landed files make.
///
/// More than one file is a set whose path is the folder the download wrote.
/// One file is its own narration even when it sits in that folder: a container
/// has no set to belong to, and its own path is what playback and Delete can
/// resolve. A lone `.mp3` keeps the set shape and the folder, matching how the
/// scan stores any MP3 in a folder as a one-chapter set.
fn narration_layout(files: &[LandedAudioFile], folder: Option<&str>) -> (NarrationShape, String) {
    if files.is_empty() {
        return (NarrationShape::Mp3Set, String::new());
    }
    let first = &files[0];
    let shape = if files.len() > 1 {
        NarrationShape::Mp3Set
    } else {
        single_shape(&first.name)
    };
    if shape == NarrationShape::Mp3Set {
        return (
            shape,
            folder
                .map(str::to_owned)
                .unwrap_or_else(|| first.path.clone()),
        );
    }
    (shape, first.path.clone())
}

fn chapters_for(files: &[LandedAudioFile], shape: &NarrationShape) -> String {
    if matches!(shape, NarrationShape::M4b | NarrationShape::M4a) {
        return "[]".to_owned();
    }
    let mut started = 0i64;
    let chapters: Vec<StoredNarrationChapter> = files
        .iter()
        .map(|file| {
            let duration_ms = file.duration_ms.unwrap_or(0);
            let chapter = StoredNarrationChapter {
                title: file
                    .title
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| file.name.clone()),
                path: file.path.clone(),
                start_ms: started,
                duration_ms,
            };
            started = started.saturating_add(duration_ms);
            chapter
        })
        .collect();
    serde_json::to_string(&chapters).unwrap_or_else(|_| "[]".to_owned())
}

#[allow(clippy::too_many_arguments)]
fn insert_narration(
    conn: &Connection,
    book_id: i64,
    path: &str,
    content_hash: &str,
    quick_key: &str,
    shape: NarrationShape,
    duration_ms: i64,
    chapters: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO narrations (
             book_id, path, content_hash, shape, duration_ms, chapters,
             source, added_at, quick_key
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'acquisition', ?7, ?8)",
        params![
            book_id,
            path,
            content_hash,
            shape.as_str(),
            duration_ms,
            chapters,
            unix_timestamp(),
            quick_key,
        ],
    )?;
    Ok(())
}

fn find_book_by_hash(service: &Service, hash: &str) -> Result<Option<i64>> {
    let conn = service.connection()?;
    let id = conn
        .query_row(
            "SELECT id FROM books WHERE content_hash = ?1",
            [hash],
            |row| row.get(0),
        )
        .optional()?;
    Ok(id)
}

fn active_download_for_md5(conn: &Connection, md5: &str) -> Result<Option<Download>> {
    let row = conn
        .query_row(
            &format!(
                "SELECT {DOWNLOAD_COLUMNS} FROM downloads
                 WHERE md5 = ?1 COLLATE NOCASE AND state IN ('queued', 'running')
                 ORDER BY id DESC LIMIT 1"
            ),
            [md5.trim()],
            download_from_row,
        )
        .optional()?;
    Ok(row)
}

fn download_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Download> {
    conn.query_row(
        &format!("SELECT {DOWNLOAD_COLUMNS} FROM downloads WHERE id = ?1"),
        [id],
        download_from_row,
    )
}

fn download_from_row(row: &Row<'_>) -> rusqlite::Result<Download> {
    let authors_json: String = row.get(3)?;
    let authors = serde_json::from_str(&authors_json).unwrap_or_default();
    Ok(Download {
        id: row.get(0)?,
        md5: row.get(1)?,
        title: row.get(2)?,
        authors,
        year: row.get::<_, Option<i64>>(4)?.map(|year| year as u16),
        format: row.get(5)?,
        source: row.get(6)?,
        mirror_urls: serde_json::from_str(&row.get::<_, String>(7)?).unwrap_or_default(),
        state: row.get(8)?,
        mirror: row.get(9)?,
        phase: row.get(10)?,
        bytes: row.get::<_, i64>(11)? as u64,
        total_bytes: row.get::<_, Option<i64>>(12)?.map(|value| value as u64),
        part_number: row.get::<_, Option<i64>>(19)?.map(|value| value as u32),
        part_count: row.get::<_, Option<i64>>(20)?.map(|value| value as u32),
        error: row.get(13)?,
        error_code: row.get(14)?,
        book_id: row.get(15)?,
        // Legacy rows may hold a library path; the wire never sees one.
        filename: row
            .get::<_, Option<String>>(16)?
            .as_deref()
            .and_then(download_basename)
            .map(str::to_owned),
        created_at: row.get(17)?,
        finished_at: row.get(18)?,
    })
}

/// Admit the source's jacket under the same rules as a chosen image and store
/// it as a normalised JPEG. A too-small or broken image is simply absent.
fn acquisition_cover(cover_dir: &Path, bytes: &[u8]) -> Option<(std::path::PathBuf, CoverSource)> {
    let jacket = crate::cover::gate::admit(bytes, crate::cover::gate::Policy::Manual, None).ok()?;
    let path = cover::store(cover_dir, &jacket.bytes)?;
    Some((path, CoverSource::AudiobookBay))
}

/// The last component of a path, or `None` when there is nothing to show.
fn download_basename(value: &str) -> Option<&str> {
    let name = value.rsplit(['/', '\\']).next().unwrap_or(value).trim();
    if name.is_empty() || name == "." || name == ".." {
        None
    } else {
        Some(name)
    }
}
