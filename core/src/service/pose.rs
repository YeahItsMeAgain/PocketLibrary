//! The two poses a reader can set on one book: its lean and its foot offset.
//!
//! Both live in `book_pose`, a side table keyed by `book_id`, so they ride
//! with the binding and never on the rebuilt `books` table. Absence means `0`:
//! an unposed library stores nothing and needs no backfill. The signs match the
//! shipped row: positive lean tips right, positive foot offset slides right.

use rusqlite::{OptionalExtension, params};

use super::{Service, unix_timestamp};
use crate::error::{Error, Result};
use crate::models::{MAX_BOOK_LEAN_DEGREES, MAX_FOOT_OFFSET_PX};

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

    /// The reader-set foot offset for one book, in scene px.
    ///
    /// A flush book reads `0`, and like the lean this never creates a row.
    pub fn book_foot_offset(&self, book_id: i64) -> Result<f64> {
        let conn = self.connection()?;
        let offset = conn
            .query_row(
                "SELECT foot_offset FROM book_pose WHERE book_id = ?1",
                [book_id],
                |row| row.get::<_, f64>(0),
            )
            .optional()?;
        Ok(offset.unwrap_or(0.0))
    }

    /// Persist a reader-set lean, or clear it with `0`.
    ///
    /// An angle beyond [`MAX_BOOK_LEAN_DEGREES`] is refused rather than
    /// clamped: a stored angle the row cannot render honestly would spring
    /// back between visits. Clearing one pose leaves the other in place, and a
    /// row with both values at `0` is deleted, so an unposed book stores
    /// nothing.
    pub fn set_book_lean(&self, book_id: i64, lean_deg: f64) -> Result<()> {
        if !lean_deg.is_finite() || lean_deg.abs() > MAX_BOOK_LEAN_DEGREES {
            return Err(Error::InvalidLean {
                lean_deg,
                max: MAX_BOOK_LEAN_DEGREES,
            });
        }
        ensure_book_exists(self, book_id)?;
        write_pose(self, book_id, PoseWrite::Lean(lean_deg))
    }

    /// Persist a reader-set foot offset, or clear it with `0`.
    ///
    /// The bound mirrors the lean: a corrupt write beyond
    /// [`MAX_FOOT_OFFSET_PX`] is refused, never silently shrunk, because the
    /// shelf would otherwise show a smaller offset than the reader left.
    pub fn set_book_foot_offset(&self, book_id: i64, foot_offset: f64) -> Result<()> {
        if !foot_offset.is_finite() || foot_offset.abs() > MAX_FOOT_OFFSET_PX {
            return Err(Error::InvalidFootOffset {
                foot_offset,
                max: MAX_FOOT_OFFSET_PX,
            });
        }
        ensure_book_exists(self, book_id)?;
        write_pose(self, book_id, PoseWrite::Foot(foot_offset))
    }
}

/// Which half of a pose row one write touches.
enum PoseWrite {
    Lean(f64),
    Foot(f64),
}

fn ensure_book_exists(service: &Service, book_id: i64) -> Result<()> {
    let conn = service.connection()?;
    let exists: Option<i64> = conn
        .query_row("SELECT id FROM books WHERE id = ?1", [book_id], |row| {
            row.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(Error::BookNotFound { id: book_id });
    }
    Ok(())
}

/// Write one pose value, keeping the other and deleting a row that is all
/// zeroes.
///
/// The upsert supplies the column this write does not name, so a first lean on
/// an unposed book and a first foot on a leaning book both leave one row with
/// both values intact.
fn write_pose(service: &Service, book_id: i64, write: PoseWrite) -> Result<()> {
    let conn = service.connection()?;
    match write {
        PoseWrite::Lean(lean_deg) => {
            if lean_deg == 0.0 {
                conn.execute(
                    "UPDATE book_pose SET lean_deg = 0, updated_at = ?2 WHERE book_id = ?1",
                    params![book_id, unix_timestamp()],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO book_pose (book_id, lean_deg, foot_offset, updated_at)
                     VALUES (?1, ?2, 0, ?3)
                     ON CONFLICT(book_id) DO UPDATE SET
                         lean_deg = excluded.lean_deg,
                         updated_at = excluded.updated_at",
                    params![book_id, lean_deg, unix_timestamp()],
                )?;
            }
        }
        PoseWrite::Foot(foot_offset) => {
            if foot_offset == 0.0 {
                conn.execute(
                    "UPDATE book_pose SET foot_offset = 0, updated_at = ?2 WHERE book_id = ?1",
                    params![book_id, unix_timestamp()],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO book_pose (book_id, lean_deg, foot_offset, updated_at)
                     VALUES (?1, 0, ?2, ?3)
                     ON CONFLICT(book_id) DO UPDATE SET
                         foot_offset = excluded.foot_offset,
                         updated_at = excluded.updated_at",
                    params![book_id, foot_offset, unix_timestamp()],
                )?;
            }
        }
    }
    conn.execute(
        "DELETE FROM book_pose WHERE book_id = ?1 AND lean_deg = 0 AND foot_offset = 0",
        [book_id],
    )?;
    Ok(())
}
