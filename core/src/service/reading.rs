//! Reading progress, annotations, bookmarks and per-book status.
//!
//! Reading and listening share one `reading_state` row per Book: `progress` is
//! the scalar the shelf shows, `locator` is the reader's document and
//! `audio_position_ms` is the voice's exact millisecond. One side moving never
//! erases the other's place.

use rusqlite::{OptionalExtension, Row, params};

use super::catalog::ensure_book;
use super::{Service, unix_timestamp};
use crate::error::{Error, Result};
use crate::models::{
    Annotation, AnnotationKind, Bookmark, NarrationFile, NarrationShape, ReadingState,
    ReadingStatus, StoredNarrationChapter,
};

impl Service {
    /// A book's reading position, defaulting to unread when it has no row.
    ///
    /// This is the seam the reading surface (ticket 06) will drive; ticket 03
    /// tests use it to prove a rename keeps progress and locator.
    pub fn reading_state(&self, book_id: i64) -> Result<ReadingState> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let state = conn
            .query_row(
                "SELECT status, status_source, progress, locator, audio_position_ms
                 FROM reading_state WHERE book_id = ?1",
                [book_id],
                |row| {
                    Ok(ReadingState {
                        status: row.get(0)?,
                        status_source: row.get(1)?,
                        progress: row.get(2)?,
                        locator: row.get(3)?,
                        audio_position_ms: row.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(state.unwrap_or(ReadingState {
            status: ReadingStatus::Unread,
            status_source: "auto".to_owned(),
            progress: 0.0,
            locator: None,
            audio_position_ms: None,
        }))
    }

    /// Set reading status, progress and locator, as a manual override.
    pub fn set_reading_state(
        &self,
        book_id: i64,
        status: ReadingStatus,
        progress: f64,
        locator: Option<&str>,
    ) -> Result<()> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        conn.execute(
            "INSERT INTO reading_state (book_id, status, status_source, progress, locator, last_opened_at)
             VALUES (?1, ?2, 'manual', ?3, ?4, ?5)
             ON CONFLICT(book_id) DO UPDATE SET
                 status = excluded.status,
                 status_source = 'manual',
                 progress = excluded.progress,
                 locator = excluded.locator,
                 last_opened_at = excluded.last_opened_at",
            params![book_id, status, progress, locator, unix_timestamp()],
        )?;
        Ok(())
    }

    /// Set a status by hand; the manual source wins over later auto updates.
    pub fn set_reading_status(&self, book_id: i64, status: ReadingStatus) -> Result<()> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO reading_state
                 (book_id, status, status_source, progress, finished_at)
             VALUES (?1, ?2, 'manual', 0, ?3)
             ON CONFLICT(book_id) DO UPDATE SET
                 status = excluded.status,
                 status_source = 'manual',
                 finished_at = CASE
                     WHEN excluded.status = 'finished'
                     THEN COALESCE(reading_state.finished_at, excluded.finished_at)
                     ELSE reading_state.finished_at
                 END",
            params![book_id, status, now],
        )?;
        Ok(())
    }

    /// The reader's auto-on-open rule: first open marks a book reading.
    ///
    /// A manual override wins, and a finished book is never knocked back to
    /// reading. The reader wiring lands in ticket 07; this is the operation.
    pub fn record_open(&self, book_id: i64) -> Result<()> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        conn.execute(
            "INSERT INTO reading_state
                 (book_id, status, status_source, progress, last_opened_at)
             VALUES (?1, 'reading', 'auto', 0, ?2)
             ON CONFLICT(book_id) DO UPDATE SET
                 status = CASE
                     WHEN reading_state.status_source = 'manual'
                          OR reading_state.status = 'finished'
                     THEN reading_state.status
                     ELSE 'reading'
                 END,
                 last_opened_at = excluded.last_opened_at",
            params![book_id, unix_timestamp()],
        )?;
        Ok(())
    }

    /// The narration position most recently left by the listener.
    ///
    /// Narration positions live in their own column, so a later read cannot
    /// erase one. This is how a restart finds the Book and the millisecond to
    /// reopen at; only the newest row is considered, and only when that row
    /// carries a listening position — a read that followed a listen means the
    /// reader was the last thing used.
    pub fn last_audio_position(&self) -> Result<Option<(i64, i64)>> {
        let conn = self.connection()?;
        let row = conn
            .query_row(
                "SELECT book_id, audio_position_ms FROM reading_state
                 ORDER BY last_opened_at DESC, book_id DESC
                 LIMIT 1",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(book_id, position)| position.map(|at| (book_id, at))))
    }

    /// A Book's stored narration position, when the listener left one.
    ///
    /// The legacy `audio:<ms>` locator is still read for a database that has
    /// not run the migration yet; new writes never use it.
    pub fn audio_position(&self, book_id: i64) -> Result<Option<i64>> {
        let state = self.reading_state(book_id)?;
        Ok(state
            .audio_position_ms
            .or_else(|| parse_audio_locator(state.locator.as_deref())))
    }

    /// Record the listener's exact place without touching the reader's page.
    pub fn record_listening(
        &self,
        book_id: i64,
        position_ms: i64,
        duration_ms: i64,
    ) -> Result<ReadingStatus> {
        let position = position_ms.max(0);
        // Stop short of 98%: only the service's real `ended` earns the ribbon.
        let progress = if duration_ms > 0 {
            (position as f64 / duration_ms as f64).clamp(0.0, 0.97)
        } else {
            0.0
        };
        self.record_listening_progress(book_id, progress, position)
    }

    fn record_listening_progress(
        &self,
        book_id: i64,
        progress: f64,
        position_ms: i64,
    ) -> Result<ReadingStatus> {
        let progress = progress.clamp(0.0, 1.0);
        let current = self.reading_state(book_id)?;
        let next = next_status(&current, progress);
        let conn = self.connection()?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO reading_state
                 (book_id, status, status_source, progress, audio_position_ms,
                  last_opened_at, finished_at)
             VALUES (?1, ?2, 'auto', ?3, ?4, ?5,
                 CASE WHEN ?2 = 'finished' THEN ?5 ELSE NULL END)
             ON CONFLICT(book_id) DO UPDATE SET
                 status = excluded.status,
                 progress = excluded.progress,
                 audio_position_ms = excluded.audio_position_ms,
                 last_opened_at = excluded.last_opened_at,
                 finished_at = CASE
                     WHEN excluded.status = 'finished'
                     THEN COALESCE(reading_state.finished_at, excluded.finished_at)
                     ELSE reading_state.finished_at
                 END",
            params![book_id, next, progress, position_ms.max(0), now],
        )?;
        Ok(next)
    }

    /// The service reached the real end: that earns Finished, once.
    ///
    /// Written as a manual status so a later position tick cannot knock the
    /// ribbon back to Reading. The reader's page is left where it was.
    pub fn finish_listening(&self, book_id: i64, position_ms: i64) -> Result<()> {
        let conn = self.connection()?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO reading_state
                 (book_id, status, status_source, progress, audio_position_ms,
                  last_opened_at, finished_at)
             VALUES (?1, 'finished', 'manual', 1.0, ?2, ?3, ?3)
             ON CONFLICT(book_id) DO UPDATE SET
                 status = 'finished',
                 status_source = 'manual',
                 progress = 1.0,
                 audio_position_ms = excluded.audio_position_ms,
                 last_opened_at = excluded.last_opened_at,
                 finished_at = COALESCE(reading_state.finished_at, excluded.finished_at)",
            params![book_id, position_ms.max(0), now],
        )?;
        Ok(())
    }

    /// Record reader progress; the last page or >=98% marks the book finished.
    ///
    /// Manual overrides still win. Reaching the end again does not clear
    /// finished, and a vanished file is handled by [`Service::scan`]. Only the
    /// reader's document is written; the narration's millisecond is untouched.
    pub fn record_progress(
        &self,
        book_id: i64,
        progress: f64,
        locator: Option<&str>,
    ) -> Result<ReadingStatus> {
        let progress = progress.clamp(0.0, 1.0);
        let current = self.reading_state(book_id)?;
        let next = next_status(&current, progress);
        let conn = self.connection()?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO reading_state
                 (book_id, status, status_source, progress, locator, last_opened_at, finished_at)
             VALUES (?1, ?2, 'auto', ?3, ?4, ?5,
                 CASE WHEN ?2 = 'finished' THEN ?5 ELSE NULL END)
             ON CONFLICT(book_id) DO UPDATE SET
                 status = excluded.status,
                 progress = excluded.progress,
                 locator = excluded.locator,
                 last_opened_at = excluded.last_opened_at,
                 finished_at = CASE
                     WHEN excluded.status = 'finished'
                     THEN COALESCE(reading_state.finished_at, excluded.finished_at)
                     ELSE reading_state.finished_at
                 END",
            params![book_id, next, progress, locator, now],
        )?;
        Ok(next)
    }

    /// The logical library-relative path of a book, for the reader shell.
    ///
    /// This never crosses the command wire: the shell uses it to read bytes and
    /// then returns only the bytes to the web UI.
    pub fn book_path(&self, book_id: i64) -> Result<String> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let path = conn.query_row("SELECT path FROM books WHERE id = ?1", [book_id], |row| {
            row.get(0)
        })?;
        Ok(path)
    }

    /// The logical library-relative path of a Book's narration, if it has one.
    ///
    /// Like [`Self::book_path`], this never crosses the command wire: the
    /// player shell resolves it to a SAF document and hands only that URI to
    /// the native service.
    pub fn narration_path(&self, book_id: i64) -> Result<Option<String>> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        Ok(conn
            .query_row(
                "SELECT path FROM narrations WHERE book_id = ?1",
                [book_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The narration's files in listening order, with their labels and global
    /// timings.
    ///
    /// A folder set contributes one entry per chapter file; a single container
    /// contributes one entry. An absent narration answers with an empty list.
    /// The paths are for the player shell only and never cross the command
    /// wire; `book_files` keeps the delete side in step.
    pub fn narration_files(&self, book_id: i64) -> Result<Vec<NarrationFile>> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let row: Option<(String, String, Option<i64>, String)> = conn
            .query_row(
                "SELECT shape, path, duration_ms, chapters
                 FROM narrations WHERE book_id = ?1",
                [book_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((shape, path, duration_ms, chapters_json)) = row else {
            return Ok(Vec::new());
        };

        if shape == NarrationShape::Mp3Set.as_str() {
            let chapters: Vec<StoredNarrationChapter> =
                serde_json::from_str(&chapters_json).unwrap_or_default();
            if !chapters.is_empty() {
                return Ok(chapters
                    .into_iter()
                    .map(|chapter| NarrationFile {
                        title: chapter.title,
                        path: chapter.path,
                        start_ms: chapter.start_ms,
                        duration_ms: chapter.duration_ms,
                    })
                    .collect());
            }
        }

        Ok(vec![NarrationFile {
            title: String::new(),
            path,
            start_ms: 0,
            duration_ms: duration_ms.unwrap_or(0),
        }])
    }

    pub fn list_bookmarks(&self, book_id: i64) -> Result<Vec<Bookmark>> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let mut statement = conn.prepare(
            "SELECT id, book_id, locator, created_at
             FROM annotations
             WHERE book_id = ?1 AND kind = 'bookmark'
             ORDER BY created_at, id",
        )?;
        let bookmarks = statement
            .query_map([book_id], |row| {
                Ok(Bookmark {
                    id: row.get(0)?,
                    book_id: row.get(1)?,
                    locator: row.get(2)?,
                    created_at: row.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(bookmarks)
    }

    /// Add a bookmark using the versioned locator JSON produced by the reader.
    pub fn add_bookmark(&self, book_id: i64, locator: &str) -> Result<Bookmark> {
        let locator = locator.trim();
        if locator.is_empty() {
            return Err(Error::InvalidReaderLocator);
        }
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO annotations
                 (book_id, kind, colour, note, locator, created_at, updated_at)
             VALUES (?1, 'bookmark', NULL, NULL, ?2, ?3, ?3)",
            params![book_id, locator, now],
        )?;
        Ok(Bookmark {
            id: conn.last_insert_rowid(),
            book_id,
            locator: locator.to_owned(),
            created_at: now,
        })
    }

    /// Delete one bookmark. Highlights and notes are untouched.
    pub fn delete_bookmark(&self, book_id: i64, bookmark_id: i64) -> Result<()> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let changed = conn.execute(
            "DELETE FROM annotations
             WHERE id = ?1 AND book_id = ?2 AND kind = 'bookmark'",
            params![bookmark_id, book_id],
        )?;
        if changed == 0 {
            return Err(Error::BookmarkNotFound { id: bookmark_id });
        }
        Ok(())
    }

    /// Every highlight and note for a book, oldest first.
    pub fn list_annotations(&self, book_id: i64) -> Result<Vec<Annotation>> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let mut statement = conn.prepare(
            "SELECT id, book_id, kind, colour, note, locator, created_at, updated_at
             FROM annotations
             WHERE book_id = ?1 AND kind IN ('highlight', 'note')
             ORDER BY created_at, id",
        )?;
        let annotations = statement
            .query_map([book_id], annotation_from_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(annotations)
    }

    /// Create a highlight or note. Bookmarks keep their separate route.
    pub fn create_annotation(
        &self,
        book_id: i64,
        kind: AnnotationKind,
        colour: Option<&str>,
        note: Option<&str>,
        locator: &str,
    ) -> Result<Annotation> {
        if kind == AnnotationKind::Bookmark {
            return Err(Error::InvalidAnnotationKind {
                kind: kind.as_str().to_owned(),
            });
        }
        let locator = locator.trim();
        if locator.is_empty() {
            return Err(Error::InvalidReaderLocator);
        }
        let note = note.map(str::trim).filter(|value| !value.is_empty());
        let colour = colour.map(str::trim).filter(|value| !value.is_empty());
        let kind = if note.is_some() {
            AnnotationKind::Note
        } else {
            kind
        };
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO annotations
                 (book_id, kind, colour, note, locator, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![book_id, kind, colour, note, locator, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(Annotation {
            id,
            book_id,
            kind,
            colour: colour.map(str::to_owned),
            note: note.map(str::to_owned),
            locator: locator.to_owned(),
            created_at: now,
            updated_at: now,
        })
    }

    /// Update a highlight or note.
    ///
    /// `None` keeps a field, an empty string clears it. Setting note text turns
    /// the annotation into a note; clearing it turns it back into a highlight.
    pub fn update_annotation(
        &self,
        book_id: i64,
        annotation_id: i64,
        colour: Option<&str>,
        note: Option<&str>,
        locator: Option<&str>,
    ) -> Result<Annotation> {
        let locator = match locator {
            Some(value) if value.trim().is_empty() => return Err(Error::InvalidReaderLocator),
            Some(value) => Some(value.trim().to_owned()),
            None => None,
        };
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let mut annotation = conn
            .query_row(
                "SELECT id, book_id, kind, colour, note, locator, created_at, updated_at
                 FROM annotations
                 WHERE id = ?1 AND book_id = ?2 AND kind IN ('highlight', 'note')",
                params![annotation_id, book_id],
                annotation_from_row,
            )
            .optional()?
            .ok_or(Error::AnnotationNotFound { id: annotation_id })?;

        if let Some(value) = colour {
            annotation.colour = Some(value.trim())
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
        }
        if let Some(value) = note {
            let trimmed = value.trim();
            annotation.note = Some(trimmed)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            annotation.kind = if annotation.note.is_some() {
                AnnotationKind::Note
            } else {
                AnnotationKind::Highlight
            };
        }
        if let Some(value) = locator {
            annotation.locator = value;
        }
        annotation.updated_at = unix_timestamp();
        conn.execute(
            "UPDATE annotations
             SET kind = ?1, colour = ?2, note = ?3, locator = ?4, updated_at = ?5
             WHERE id = ?6 AND book_id = ?7",
            params![
                annotation.kind,
                annotation.colour,
                annotation.note,
                annotation.locator,
                annotation.updated_at,
                annotation_id,
                book_id
            ],
        )?;
        Ok(annotation)
    }

    /// Delete one highlight or note. Bookmarks are untouched.
    pub fn delete_annotation(&self, book_id: i64, annotation_id: i64) -> Result<()> {
        let conn = self.connection()?;
        ensure_book(&conn, book_id)?;
        let changed = conn.execute(
            "DELETE FROM annotations
             WHERE id = ?1 AND book_id = ?2 AND kind IN ('highlight', 'note')",
            params![annotation_id, book_id],
        )?;
        if changed == 0 {
            return Err(Error::AnnotationNotFound { id: annotation_id });
        }
        Ok(())
    }
}

fn annotation_from_row(row: &Row<'_>) -> rusqlite::Result<Annotation> {
    Ok(Annotation {
        id: row.get(0)?,
        book_id: row.get(1)?,
        kind: row.get(2)?,
        colour: row.get(3)?,
        note: row.get(4)?,
        locator: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

/// The millisecond inside an `audio:<ms>` locator; reader locators are not one.
fn next_status(current: &ReadingState, progress: f64) -> ReadingStatus {
    if current.status_source == "manual" {
        current.status
    } else if progress >= 0.98 || current.status == ReadingStatus::Finished {
        ReadingStatus::Finished
    } else {
        ReadingStatus::Reading
    }
}

fn parse_audio_locator(locator: Option<&str>) -> Option<i64> {
    locator?
        .strip_prefix("audio:")
        .and_then(|value| value.parse::<i64>().ok())
        .map(|position| position.max(0))
}
