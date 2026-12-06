//! A reader-set per-book lean.
//!
//! The lean lives in `book_pose`, a side table keyed by `book_id`, so it rides
//! with the binding and never on the rebuilt `books` table. Absence means `0`:
//! an unposed library stores nothing and needs no backfill. The signed value
//! matches the shipped planner — positive tips right.

use rusqlite::{OptionalExtension, params};

use super::{Service, unix_timestamp};
use crate::error::{Error, Result};
use crate::models::MAX_BOOK_LEAN_DEGREES;

impl Service {
    /// The reader-set lean for one book, in signed degrees.
    ///
    /// An unposed book reads `0`. The read is a plain lookup and never creates
    /// a row, so a library nobody has posed stays empty.
    pub fn book_lean(&self, book_id: i64) -> Result<f64> {
        let conn = self.connection()?;
        let lean = conn
            .query_row(
                "SELECT lean_deg FROM book_pose WHERE book_id = ?1",
                [book_id],
                |row| row.get::<_, f64>(0),
            )
            .optional()?;
        Ok(lean.unwrap_or(0.0))
    }

    /// Persist a reader-set lean, or clear it with `0`.
    ///
    /// An angle beyond [`MAX_BOOK_LEAN_DEGREES`] is refused rather than
    /// clamped: a stored angle the row cannot render honestly would spring
    /// back between visits. Setting `0` deletes the row, so clearing a pose
    /// leaves nothing behind.
    pub fn set_book_lean(&self, book_id: i64, lean_deg: f64) -> Result<()> {
        if !lean_deg.is_finite() || lean_deg.abs() > MAX_BOOK_LEAN_DEGREES {
            return Err(Error::InvalidLean {
                lean_deg,
                max: MAX_BOOK_LEAN_DEGREES,
            });
        }
        let conn = self.connection()?;
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM books WHERE id = ?1", [book_id], |row| {
                row.get(0)
            })
            .optional()?;
        if exists.is_none() {
            return Err(Error::BookNotFound { id: book_id });
        }
        if lean_deg == 0.0 {
            conn.execute("DELETE FROM book_pose WHERE book_id = ?1", [book_id])?;
            return Ok(());
        }
        conn.execute(
            "INSERT INTO book_pose (book_id, lean_deg, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(book_id) DO UPDATE SET
                 lean_deg = excluded.lean_deg,
                 updated_at = excluded.updated_at",
            params![book_id, lean_deg, unix_timestamp()],
        )?;
        Ok(())
    }
}
