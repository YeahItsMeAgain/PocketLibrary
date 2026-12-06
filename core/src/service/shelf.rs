//! Shelves: the wall's furniture and how much room each board has.
//!
//! A shelf holds a width, not a slot count. This module owns the shelf rows —
//! listing, creating, resizing, and reporting room — while book placement and
//! the room arithmetic live in [`super::placement`] and [`crate::shelf_room`].

use rusqlite::params;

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
}
