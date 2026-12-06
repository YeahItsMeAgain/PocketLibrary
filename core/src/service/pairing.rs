//! Pairing a narration with the Book that carries its text.
//!
//! A narration is a child of a Book, not a book of its own. When the scan can
//! be certain, the narration is attached during the scan; otherwise the reader
//! chooses a row in the Flip. Unpairing moves the narration back onto an
//! audio-only Book and keeps both files in the library.

use rusqlite::{Connection, OptionalExtension, params};

use super::placement::{allocate_slot, load_shelf_slots, ordered_book_ids, reassign_slots};
use super::{Service, unix_timestamp};
use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};
use crate::metadata;
use crate::models::{BookFormat, NarrationCandidate, PairNarrationOutcome, TextCandidate};

impl Service {
    /// Audio-only Books this Book may take as its narration.
    ///
    /// The scan pairs the obvious cases itself; this list is what the Flip
    /// offers when it could not be sure, including more than one candidate.
    pub fn narration_candidates(&self, book_id: i64) -> Result<Vec<NarrationCandidate>> {
        let conn = self.connection()?;
        let target_format: BookFormat = conn
            .query_row("SELECT format FROM books WHERE id = ?1", [book_id], |row| {
                row.get(0)
            })
            .optional()?
            .ok_or(Error::BookNotFound { id: book_id })?;
        if target_format != BookFormat::Epub {
            return Ok(Vec::new());
        }

        let mut statement = conn.prepare(
            "SELECT b.id, b.title, b.authors, n.duration_ms, n.missing,
                    (SELECT COUNT(*) FROM book_labels bl WHERE bl.book_id = b.id),
                    EXISTS(
                        SELECT 1 FROM reading_state r
                        WHERE r.book_id = b.id
                          AND (r.progress > 0 OR (r.locator IS NOT NULL AND trim(r.locator) <> ''))
                    )
             FROM books b
             JOIN narrations n ON n.book_id = b.id
             WHERE b.format = 'audio' AND b.id <> ?1
             ORDER BY b.title COLLATE NOCASE, b.id",
        )?;
        let candidates = statement
            .query_map([book_id], |row| {
                let authors_json: String = row.get(2)?;
                let authors = serde_json::from_str(&authors_json).unwrap_or_default();
                let labels: i64 = row.get(5)?;
                let has_position: bool = row.get(6)?;
                Ok(NarrationCandidate {
                    book_id: row.get(0)?,
                    title: row.get(1)?,
                    authors,
                    duration_ms: row.get(3)?,
                    missing: row.get::<_, i64>(4)? != 0,
                    needs_confirmation: labels > 0 || has_position,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    /// Text Books an audio-only Book may give its narration to.
    ///
    /// This is the missing direction: an audiobook can find the Book that
    /// carries its text without the reader opening the text Book first.
    pub fn text_candidates(&self, narration_book_id: i64) -> Result<Vec<TextCandidate>> {
        let conn = self.connection()?;
        let source_format: BookFormat = conn
            .query_row(
                "SELECT format FROM books WHERE id = ?1",
                [narration_book_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::BookNotFound {
                id: narration_book_id,
            })?;
        if source_format != BookFormat::Audio || !book_has_narration(&conn, narration_book_id)? {
            return Ok(Vec::new());
        }

        let mut statement = conn.prepare(
            "SELECT b.id, b.title, b.authors
             FROM books b
             WHERE b.format = 'epub'
               AND b.id <> ?1
               AND NOT EXISTS (SELECT 1 FROM narrations n WHERE n.book_id = b.id)
             ORDER BY b.title COLLATE NOCASE, b.id",
        )?;
        let candidates = statement
            .query_map([narration_book_id], |row| {
                let authors_json: String = row.get(2)?;
                Ok(TextCandidate {
                    book_id: row.get(0)?,
                    title: row.get(1)?,
                    authors: serde_json::from_str(&authors_json).unwrap_or_default(),
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    /// Move an audio-only Book's narration onto the chosen Book.
    ///
    /// The target keeps its slot, labels and reading status; the emptied audio
    /// row is deleted and its shelf compacted. If the audio row carries labels
    /// or a Position of its own, the first call answers `NeedsConfirmation` and
    /// changes nothing.
    pub fn pair_narration(
        &self,
        book_id: i64,
        narration_book_id: i64,
        confirm: bool,
    ) -> Result<PairNarrationOutcome> {
        if book_id == narration_book_id {
            return Err(Error::InvalidPairing {
                book_id,
                other_id: narration_book_id,
            });
        }
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;

        let target_format: BookFormat = tx
            .query_row("SELECT format FROM books WHERE id = ?1", [book_id], |row| {
                row.get(0)
            })
            .optional()?
            .ok_or(Error::BookNotFound { id: book_id })?;
        let source_format: BookFormat = tx
            .query_row(
                "SELECT format FROM books WHERE id = ?1",
                [narration_book_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::BookNotFound {
                id: narration_book_id,
            })?;
        // A PDF has fixed pages and no reflowable text, so it never pairs.
        if target_format != BookFormat::Epub || source_format != BookFormat::Audio {
            return Err(Error::InvalidPairing {
                book_id,
                other_id: narration_book_id,
            });
        }
        if !book_has_narration(&tx, narration_book_id)? {
            return Err(Error::NarrationMissing {
                book_id: narration_book_id,
            });
        }

        let (labels, has_position) = source_extras(&tx, narration_book_id)?;
        if (labels > 0 || has_position) && !confirm {
            return Ok(PairNarrationOutcome::NeedsConfirmation {
                narration_book_id,
                labels,
                has_position,
            });
        }

        // An explicit replacement keeps the old recording too: it leaves the
        // text Book as an audio-only Book, exactly as Unpair would, before the
        // new narration moves in.
        if book_has_narration(&tx, book_id)? {
            detach_narration(&tx, &self.cover_dir, book_id)?;
        }

        let cover = merge_narration(&tx, book_id, narration_book_id)?;
        tx.commit()?;
        if let Some(path) = cover {
            let _ = std::fs::remove_file(path);
        }
        Ok(PairNarrationOutcome::Paired { book_id })
    }

    /// Move a paired Book's narration back onto an audio-only Book.
    ///
    /// Both files stay where they are; the new audio Book is shelved like any
    /// other import. The narration remembers that the reader chose to separate
    /// the two, so the next scan does not join them again.
    pub fn unpair_narration(&self, book_id: i64) -> Result<i64> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let audio_book_id = detach_narration(&tx, &self.cover_dir, book_id)?;
        tx.commit()?;
        Ok(audio_book_id)
    }
}

/// Move a Book's narration back onto a fresh audio-only Book.
///
/// The caller owns the transaction. Both files stay where they are; the audio
/// row is shelved like an import and remembers that the reader separated the
/// two, so the next scan does not join them again.
fn detach_narration(conn: &Connection, cover_dir: &std::path::Path, book_id: i64) -> Result<i64> {
    let (format, title, authors_json): (BookFormat, String, String) = conn
        .query_row(
            "SELECT format, title, authors FROM books WHERE id = ?1",
            [book_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or(Error::BookNotFound { id: book_id })?;
    if format == BookFormat::Audio {
        return Err(Error::InvalidPairing {
            book_id,
            other_id: book_id,
        });
    }

    let (path, content_hash, quick_key, shape, duration_ms, source): (
        String,
        String,
        Option<String>,
        String,
        Option<i64>,
        String,
    ) = conn
        .query_row(
            "SELECT path, content_hash, quick_key, shape, duration_ms, source
             FROM narrations WHERE book_id = ?1",
            [book_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?
        .ok_or(Error::NarrationMissing { book_id })?;

    let already: Option<i64> = conn
        .query_row(
            "SELECT id FROM books WHERE content_hash = ?1",
            [&content_hash],
            |row| row.get(0),
        )
        .optional()?;
    if already.is_some() {
        return Err(Error::InvalidPairing {
            book_id,
            other_id: book_id,
        });
    }

    let authors: Vec<String> = serde_json::from_str(&authors_json).unwrap_or_default();
    let hints = metadata::filename_identity(&path);
    let title = hints.title.unwrap_or(title);
    let authors = hints
        .author
        .map(|author| vec![author])
        .filter(|authors| !authors.is_empty())
        .unwrap_or(authors);
    let authors_json = serde_json::to_string(&authors)
        .map_err(|error| Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error)))?;

    let mut shelves = load_shelf_slots(conn)?;
    let width_px = crate::spine_width::spine_width_px(
        &content_hash,
        title.as_deref().unwrap_or(""),
        &authors,
    );
    let (shelf_id, slot_index, _, _) = allocate_slot(conn, &mut shelves, width_px)?;
    let cover = crate::cover::ensure(
        cover_dir,
        &content_hash,
        None,
        crate::models::CoverSource::Generated,
    );
    let cover_path = cover
        .as_ref()
        .map(|(path, _)| path.to_string_lossy().into_owned());
    let cover_source = cover.as_ref().map(|(_, source)| *source);
    conn.execute(
        "INSERT INTO books (
             content_hash, quick_key, path, format, title, authors, added_at,
             shelf_id, slot_index, spine_style,
             cover_path, cover_source, file_cover_path, file_cover_source
         ) VALUES (?1, ?2, ?3, 'audio', ?4, ?5, ?6, ?7, ?8, 'art', ?9, ?10, ?9, ?10)",
        params![
            content_hash,
            quick_key,
            path,
            title,
            authors_json,
            unix_timestamp(),
            shelf_id,
            slot_index,
            cover_path,
            cover_source
        ],
    )?;
    let audio_book_id = conn.last_insert_rowid();
    conn.execute(
        "UPDATE narrations SET book_id = ?1, auto_pair = 0 WHERE book_id = ?2",
        params![audio_book_id, book_id],
    )?;
    conn.execute(
        "UPDATE narrations SET shape = ?1, duration_ms = ?2, source = ?3 WHERE book_id = ?4",
        params![shape, duration_ms, source, audio_book_id],
    )?;
    Ok(audio_book_id)
}

/// Whether a Book already carries a narration.
pub(super) fn book_has_narration(conn: &Connection, book_id: i64) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM narrations WHERE book_id = ?1",
        [book_id],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Labels and a reading Position on an audio-only row, which a merge would lose.
pub(super) fn source_extras(conn: &Connection, book_id: i64) -> Result<(usize, bool)> {
    let labels: i64 = conn.query_row(
        "SELECT COUNT(*) FROM book_labels WHERE book_id = ?1",
        [book_id],
        |row| row.get(0),
    )?;
    let has_position: bool = conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM reading_state
             WHERE book_id = ?1
               AND (progress > 0 OR (locator IS NOT NULL AND trim(locator) <> ''))
         )",
        [book_id],
        |row| row.get(0),
    )?;
    Ok((labels as usize, has_position))
}

/// Move the narration from `source` onto `target` and delete the emptied row.
///
/// Returns the source cover file, when it had one, so the caller can remove it
/// after committing. The caller owns the transaction.
pub(super) fn merge_narration(
    conn: &Connection,
    target: i64,
    source: i64,
) -> Result<Option<String>> {
    let (shelf_id, cover_path): (Option<i64>, Option<String>) = conn.query_row(
        "SELECT shelf_id, cover_path FROM books WHERE id = ?1",
        [source],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;

    conn.execute(
        "UPDATE narrations SET book_id = ?1, auto_pair = 1, missing = 0 WHERE book_id = ?2",
        params![target, source],
    )?;
    conn.execute("DELETE FROM books WHERE id = ?1", [source])?;
    if let Some(shelf_id) = shelf_id {
        let remaining = ordered_book_ids(conn, shelf_id)?;
        reassign_slots(conn, &remaining, shelf_id)?;
    }
    Ok(cover_path)
}

/// Lowercase, punctuation-free, whitespace-collapsed form used for title and
/// author comparison. Two spellings that differ only in case or punctuation
/// are the same string here; anything else is not.
pub(super) fn normalise(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Normalised author names in their original order.
pub(super) fn normalise_authors(authors: &[String]) -> Vec<String> {
    authors.iter().map(|author| normalise(author)).collect()
}

/// A file's folder, as the library-relative path spells it. Root-level files
/// share the empty folder.
pub(super) fn folder_of(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(folder, _)| folder)
        .unwrap_or("")
}

/// A reading Book a narration may be given to, as the scan and the landing
/// path both see it.
pub(super) struct PairCandidate {
    pub(super) book_id: i64,
    pub(super) path: String,
    pub(super) title: String,
    pub(super) authors: Vec<String>,
    /// Set while a scan walks its files, so a second narration in the same
    /// scan does not take a Book the first one just took.
    pub(super) has_narration: bool,
}

/// Every EPUB that does not carry a narration yet, for the landing path.
pub(super) fn unpaired_text_books(conn: &Connection) -> Result<Vec<PairCandidate>> {
    let mut statement = conn.prepare(
        "SELECT id, path, title, authors FROM books b
         WHERE b.format = 'epub'
           AND NOT EXISTS (SELECT 1 FROM narrations n WHERE n.book_id = b.id)
         ORDER BY b.id",
    )?;
    let rows = statement
        .query_map([], |row| {
            let authors_json: String = row.get(3)?;
            Ok(PairCandidate {
                book_id: row.get(0)?,
                path: row.get(1)?,
                title: row.get(2)?,
                authors: serde_json::from_str(&authors_json).unwrap_or_default(),
                has_narration: false,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The one reading Book a narration should join, if the rule allows it.
///
/// In order: a co-located Book when it is the only unpaired candidate; an
/// exact normalised title with an identical author list when exactly one
/// answers; and then the product default — the narration takes the only
/// unpaired text Book in the library even when the title or authors say
/// otherwise. Two or more unpaired Books always mean the Flip asks instead.
/// Labels and a Position on an audio row are the caller's guard, never this
/// function's, because only the caller knows which row would be merged away.
pub(super) fn pick_pair_target(
    audio_folder: &str,
    title: &str,
    authors: &[String],
    candidates: &[PairCandidate],
) -> Option<usize> {
    let unpaired = |candidate: &PairCandidate| !candidate.has_narration;

    let local: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| unpaired(candidate) && folder_of(&candidate.path) == audio_folder)
        .map(|(index, _)| index)
        .collect();
    if local.len() == 1 {
        return Some(local[0]);
    }

    let wanted_title = normalise(title);
    let wanted_authors = normalise_authors(authors);
    if !wanted_title.is_empty() {
        let matching: Vec<usize> = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                unpaired(candidate)
                    && normalise(&candidate.title) == wanted_title
                    && normalise_authors(&candidate.authors) == wanted_authors
            })
            .map(|(index, _)| index)
            .collect();
        if matching.len() == 1 {
            return Some(matching[0]);
        }
    }

    let only: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| unpaired(candidate))
        .map(|(index, _)| index)
        .collect();
    if let [index] = only.as_slice() {
        let candidate = &candidates[*index];
        log_event(
            Level::Info,
            "pairing.single",
            &format!(
                "the narration paired with the only unpaired text Book (id {}, {:?}) although the title or author list differs",
                candidate.book_id, candidate.title
            ),
        );
        return Some(*index);
    }
    None
}
