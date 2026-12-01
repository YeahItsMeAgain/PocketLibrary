//! The narration half of an alignment job.
//!
//! The aligner needs the narration's content identity (for the cache key) and
//! the library-relative path of each chapter (for decoding). Neither crosses
//! the command wire; the shell asks the catalog for it before a worker start.

use super::Service;
use crate::align::{AlignmentChapterSource, AlignmentSource};
use crate::error::Result;
use crate::models::{BookFormat, StoredNarrationChapter};

impl Service {
    /// The alignment source for a paired Book, when it has a narration.
    ///
    /// Only a text Book can be aligned: an audio-only Book has no text to
    /// match against, and reading its own recording as the text is how a
    /// 1.2 GB audiobook ended up refused with "too large to read" instead of
    /// simply not being a job at all.
    pub fn alignment_source(&self, book_id: i64) -> Result<Option<AlignmentSource>> {
        let conn = self.connection()?;
        let format: Option<BookFormat> = conn
            .query_row("SELECT format FROM books WHERE id = ?1", [book_id], |row| {
                row.get(0)
            })
            .ok();
        if format != Some(BookFormat::Epub) {
            return Ok(None);
        }
        let row: Option<(String, String, Option<i64>, String)> = conn
            .query_row(
                "SELECT path, content_hash, duration_ms, chapters
                 FROM narrations WHERE book_id = ?1",
                [book_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .ok();
        let Some((path, identity, duration_ms, chapters_json)) = row else {
            return Ok(None);
        };
        let shape: String = conn
            .query_row(
                "SELECT shape FROM narrations WHERE book_id = ?1",
                [book_id],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| "m4b".to_owned());
        let stored: Vec<StoredNarrationChapter> =
            serde_json::from_str(&chapters_json).unwrap_or_default();
        let chapters = stored
            .into_iter()
            .enumerate()
            .map(|(index, chapter)| AlignmentChapterSource {
                index,
                title: chapter.title,
                path: chapter.path,
                start_ms: chapter.start_ms,
                duration_ms: chapter.duration_ms,
            })
            .collect();
        Ok(Some(AlignmentSource {
            book_id,
            identity,
            shape,
            path,
            duration_ms,
            chapters,
        }))
    }
}
