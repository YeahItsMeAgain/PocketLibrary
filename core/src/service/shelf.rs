//! Shelves: the wall's furniture and how much room each board has.
//!
//! A shelf holds a width, not a slot count. This module owns the shelf rows —
//! listing, creating, resizing, and reporting room — while book placement and
//! the room arithmetic live in [`super::placement`] and [`crate::shelf_room`].

use rusqlite::{OptionalExtension, params};

use super::Service;
use super::placement::{next_ordinal, room_of, used_px_of_shelf};
use crate::error::{Error, Result};
use crate::models::{Room, Shelf};

impl Service {
    /// Every shelf in ordinal order.
    pub fn list_shelves(&self) -> Result<Vec<Shelf>> {
        let conn = self.connection()?;
        let mut statement =
            conn.prepare("SELECT id, ordinal, width_px FROM shelves ORDER BY ordinal")?;

        let shelves = statement
            .query_map([], |row| {
                Ok(Shelf {
                    id: row.get(0)?,
                    ordinal: row.get(1)?,
                    width_px: row.get(2)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(shelves)
    }

    /// How much of one shelf its books have spent.
    pub fn shelf_room(&self, shelf_id: i64) -> Result<Room> {
        let conn = self.connection()?;
        room_of(&conn, shelf_id)
    }

    /// Add a shelf at the end of the wall. Its ordinal is one past the last,
    /// because the wall is a finite ordered space (ADR 0003).
    pub fn create_shelf(&self, width_px: i64) -> Result<Shelf> {
        if width_px < 1 {
            return Err(Error::InvalidShelfWidth);
        }
        let conn = self.connection()?;
        let ordinal = next_ordinal(&conn)?;
        conn.execute(
            "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
            params![ordinal, width_px],
        )?;
        let id = conn.last_insert_rowid();
        Ok(Shelf {
            id,
            ordinal,
            width_px,
        })
    }

    /// Insert a shelf at one ordinal, shifting later shelves up one place.
    ///
    /// This is the exact inverse of [`Self::delete_shelf`] for Undo: the wall
    /// is ordered, so restoring a removed shelf means putting it back where it
    /// stood, not appending it. The later rows are parked above the wall before
    /// they are lowered into their new ordinals, so `UNIQUE(ordinal)` holds at
    /// every intermediate step and the whole change is one transaction.
    pub fn create_shelf_at(&self, width_px: i64, ordinal: i64) -> Result<Shelf> {
        if width_px < 1 {
            return Err(Error::InvalidShelfWidth);
        }
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;

        let count: i64 = tx.query_row("SELECT COUNT(*) FROM shelves", [], |row| row.get(0))?;
        if ordinal < 0 || ordinal > count {
            return Err(Error::InvalidShelfOrdinal { ordinal });
        }

        // Park every shelf at or after the seam above the wall, then lower the
        // parked rows by one less than the parking shift, leaving exactly one
        // free ordinal for the restored shelf.
        let max_ordinal: i64 = tx.query_row(
            "SELECT COALESCE(MAX(ordinal), -1) FROM shelves",
            [],
            |row| row.get(0),
        )?;
        let shift = max_ordinal + 1;
        if shift > 0 {
            tx.execute(
                "UPDATE shelves SET ordinal = ordinal + ?1 WHERE ordinal >= ?2",
                params![shift, ordinal],
            )?;
            tx.execute(
                "UPDATE shelves SET ordinal = ordinal - ?1 + 1 WHERE ordinal >= ?2",
                params![shift, ordinal + shift],
            )?;
        }

        tx.execute(
            "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
            params![ordinal, width_px],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Shelf {
            id,
            ordinal,
            width_px,
        })
    }

    /// Resize one shelf's board.
    ///
    /// A width narrower than what the shelf already holds is refused, naming
    /// how much is used and what was asked for. Nothing is evicted and no book
    /// is squeezed: a shelf changes size only when its contents fit.
    pub fn set_shelf_width(&self, shelf_id: i64, width_px: i64) -> Result<i64> {
        if width_px < 1 {
            return Err(Error::InvalidShelfWidth);
        }
        let conn = self.connection()?;
        let used = used_px_of_shelf(&conn, shelf_id)?;
        if width_px < used {
            return Err(Error::ShelfTooNarrow {
                id: shelf_id,
                used_px: used,
                requested_px: width_px,
            });
        }
        conn.execute(
            "UPDATE shelves SET width_px = ?1 WHERE id = ?2",
            params![width_px, shelf_id],
        )?;
        Ok(width_px)
    }

    /// Delete one empty shelf and close the gap it leaves in the wall.
    ///
    /// The last remaining shelf is never deleted: every library keeps a board
    /// to stand books on. A shelf with anything standing on it is refused with
    /// a [`Error::ShelfNotEmpty`] carrying the counts, because deleting the
    /// shelf would otherwise destroy books, piles or objects; nothing is
    /// evicted as a side effect.
    ///
    /// Later shelves move down one ordinal in the same transaction, so the
    /// deleted shelf's gap closes and ordinals remain unique. The later rows
    /// are parked above the wall before the decrement, so the intermediate
    /// state cannot collide with `UNIQUE(ordinal)`.
    pub fn delete_shelf(&self, shelf_id: i64) -> Result<()> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;

        let ordinal: i64 = tx
            .query_row(
                "SELECT ordinal FROM shelves WHERE id = ?1",
                [shelf_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::ShelfNotFound { id: shelf_id })?;

        let shelf_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM shelves", [], |row| row.get(0))?;
        if shelf_count <= 1 {
            return Err(Error::LastShelf);
        }

        let books: i64 = tx.query_row(
            "SELECT COUNT(*) FROM books WHERE shelf_id = ?1",
            [shelf_id],
            |row| row.get(0),
        )?;
        // A pile is books lying on this shelf; count the piles as well so the
        // refusal can say what is standing there, even though books alone
        // already make the shelf non-empty.
        let stacks: i64 = tx.query_row(
            "SELECT COUNT(DISTINCT m.stack_id)
             FROM stack_member m JOIN books b ON b.id = m.book_id
             WHERE b.shelf_id = ?1",
            [shelf_id],
            |row| row.get(0),
        )?;
        let objects: i64 = tx.query_row(
            "SELECT COUNT(*) FROM shelf_object WHERE shelf_id = ?1",
            [shelf_id],
            |row| row.get(0),
        )?;
        if books > 0 || stacks > 0 || objects > 0 {
            return Err(Error::ShelfNotEmpty {
                id: shelf_id,
                books,
                stacks,
                objects,
            });
        }

        tx.execute("DELETE FROM shelves WHERE id = ?1", [shelf_id])?;

        // Park every later shelf above the wall, then lower it by one. The two
        // passes keep every intermediate ordinal above the live range, so
        // UNIQUE(ordinal) holds no matter which row SQLite writes first.
        let max_ordinal: i64 =
            tx.query_row("SELECT COALESCE(MAX(ordinal), 0) FROM shelves", [], |row| {
                row.get(0)
            })?;
        let shift = max_ordinal + 1;
        tx.execute(
            "UPDATE shelves SET ordinal = ordinal + ?1 WHERE ordinal > ?2",
            params![shift, ordinal],
        )?;
        tx.execute(
            "UPDATE shelves SET ordinal = ordinal - ?1 - 1 WHERE ordinal > ?2",
            params![shift, max_ordinal],
        )?;

        tx.commit()?;
        Ok(())
    }
}
