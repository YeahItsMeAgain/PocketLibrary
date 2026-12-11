//! Placing restored books on shelves, and making each shelf fit what it holds.
//!
//! An archive is a portable document: books reference shelves by ordinal, not
//! by id, and a restored book may sit on a shelf this library arranged
//! differently. These helpers place each book and then grow any board too
//! narrow for it, so a restore never evicts or squeezes a book — the same rule
//! the v9 migration applies to an existing library.

use std::collections::HashSet;

use rusqlite::{Connection, Transaction, params};

use crate::error::Result;
use crate::shelf_room::DEFAULT_SHELF_WIDTH_PX;

pub(crate) struct ShelfSpace {
    id: i64,
    ordinal: i64,
    width_px: i64,
    used: HashSet<i64>,
    /// What the books already placed here spend, gaps included.
    used_px: i64,
    books: i64,
}

impl ShelfSpace {
    pub(crate) fn has_room_for(&self, width_px: i64) -> bool {
        // Placement measures against the drawn board, not an archive's stored
        // floor plan: a restored 640 px shelf must not be packed past what
        // the phone's case paints. Books that no longer fit spill to the
        // next shelf with room, exactly as a fresh placement would.
        let board = self.width_px.min(DEFAULT_SHELF_WIDTH_PX);
        crate::shelf_room::fits(board, self.books, self.used_px, width_px)
    }

    pub(crate) fn take(&mut self, slot: i64, width_px: i64) {
        self.used.insert(slot);
        self.used_px += crate::shelf_room::needed_px(self.books, width_px);
        self.books += 1;
    }
}

pub(crate) fn load_spaces(conn: &Connection) -> Result<Vec<ShelfSpace>> {
    let mut spaces = Vec::new();
    {
        let mut statement =
            conn.prepare("SELECT id, ordinal, width_px FROM shelves ORDER BY ordinal")?;
        let rows = statement.query_map([], |row| {
            Ok(ShelfSpace {
                id: row.get(0)?,
                ordinal: row.get(1)?,
                width_px: row.get(2)?,
                used: HashSet::new(),
                used_px: 0,
                books: 0,
            })
        })?;
        for row in rows {
            spaces.push(row?);
        }
    }
    let mut statement = conn.prepare(
        "SELECT shelf_id, slot_index, content_hash, title, authors
         FROM books WHERE shelf_id IS NOT NULL",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    for row in rows {
        let (shelf_id, slot, hash, title, authors) = row?;
        let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
        let width_px = crate::spine_width::spine_width_px(&hash, &title, &authors);
        if let Some(space) = spaces.iter_mut().find(|space| space.id == shelf_id) {
            space.take(slot, width_px);
        }
    }
    Ok(spaces)
}

/// Place a restored book, honouring the archive's own shelf and slot when that
/// shelf exists and has room. Otherwise the lowest shelf with room takes it,
/// and when every shelf is full a new one is appended at the wall's end.
pub(crate) fn place_book(
    conn: &Connection,
    spaces: &mut Vec<ShelfSpace>,
    preferred_ordinal: Option<i64>,
    preferred_slot: Option<i64>,
    content_hash: &str,
    title: &str,
    authors: &[String],
) -> Result<(i64, i64)> {
    let width_px = crate::spine_width::spine_width_px(content_hash, title, authors);

    if let (Some(ordinal), Some(slot)) = (preferred_ordinal, preferred_slot)
        && slot >= 0
        && let Some(space) = spaces.iter_mut().find(|space| space.ordinal == ordinal)
        && !space.used.contains(&slot)
        && space.has_room_for(width_px)
    {
        space.take(slot, width_px);
        return Ok((space.id, slot));
    }

    for space in spaces.iter_mut() {
        if space.has_room_for(width_px) {
            let mut slot = 0;
            while space.used.contains(&slot) {
                slot += 1;
            }
            space.take(slot, width_px);
            return Ok((space.id, slot));
        }
    }

    let ordinal: i64 = conn.query_row(
        "SELECT COALESCE(MAX(ordinal), -1) + 1 FROM shelves",
        [],
        |row| row.get(0),
    )?;
    let board_width = DEFAULT_SHELF_WIDTH_PX.max(width_px);
    conn.execute(
        "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
        params![ordinal, board_width],
    )?;
    let id = conn.last_insert_rowid();
    let mut space = ShelfSpace {
        id,
        ordinal,
        width_px: board_width,
        used: HashSet::new(),
        used_px: 0,
        books: 0,
    };
    space.take(0, width_px);
    spaces.push(space);
    Ok((id, 0))
}

/// After a restore, grow any shelf narrower than the books it now holds.
///
/// An archive written before v9 carries no widths, so its shelves restore at
/// the default; a library may also have been arranged differently. Growing the
/// board keeps every restored book and never evicts one, matching how the v9
/// migration leaves an existing shelf exactly full.
pub(crate) fn ensure_shelves_fit(tx: &Transaction<'_>) -> Result<()> {
    let shelves: Vec<i64> = {
        let mut statement = tx.prepare("SELECT id FROM shelves ORDER BY ordinal")?;
        statement
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?
    };
    for shelf_id in shelves {
        let mut statement = tx.prepare(
            "SELECT content_hash, title, authors FROM books
             WHERE shelf_id = ?1 ORDER BY slot_index, title COLLATE NOCASE, id",
        )?;
        let rows = statement.query_map([shelf_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut widths = Vec::new();
        for row in rows {
            let (hash, title, authors) = row?;
            let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
            widths.push(crate::spine_width::spine_width_px(&hash, &title, &authors));
        }
        let used = crate::shelf_room::used_px(widths);
        if used == 0 {
            continue;
        }
        tx.execute(
            "UPDATE shelves SET width_px = MAX(width_px, ?1) WHERE id = ?2",
            params![used, shelf_id],
        )?;
    }
    Ok(())
}
