//! Shelf slot allocation and the insert shared by scans and downloads.
//!
//! Slots are always kept contiguous per shelf; the helpers park books on a
//! far-away index before writing final positions so unique constraints hold
//! mid-transaction.
//!
//! Whether a shelf can take another book is a **room** question: the sum of the
//! spine widths it already holds, plus the new spine and its gap, must fit the
//! board's `width_px`. See [`crate::shelf_room`].

use std::collections::HashSet;
use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{Error, Result};
use crate::metadata;
use crate::models::{CoverSource, Room, ShelfObjectKind, object_scaled_size_px};
use crate::shelf_room::{DEFAULT_SHELF_WIDTH_PX, fits, free_px, needed_px, used_px};
use crate::source::ScannedBook;
use crate::spine_width::{spine_identity_seed, spine_width_px};

pub(super) struct ShelfSlots {
    id: i64,
    ordinal: i64,
    width_px: i64,
    used: HashSet<i64>,
    /// What the books already on this shelf spend, gaps included.
    used_px: i64,
    books: i64,
}

impl ShelfSlots {
    /// Whether a spine of `width_px` fits, counting the gap it would need.
    ///
    /// Automatic placement measures against the drawn board, not the stored
    /// floor plan: a legacy shelf stored at the prototype's 640 px would
    /// otherwise be packed twice as full as the case it paints into, and the
    /// row's tail would run over the shelf's edge (clipped by the cavity,
    /// unreachable). The stored width still governs deliberate moves, which
    /// the wall already clamps to the measured board.
    fn has_room_for(&self, width_px: i64) -> bool {
        let board = self.width_px.min(DEFAULT_SHELF_WIDTH_PX);
        fits(board, self.books, self.used_px, width_px)
    }

    fn take(&mut self, slot: i64, width_px: i64) {
        self.used.insert(slot);
        self.used_px += needed_px(self.books, width_px);
        self.books += 1;
    }
}

pub(super) fn load_shelf_slots(conn: &Connection) -> Result<Vec<ShelfSlots>> {
    let mut shelves = Vec::new();
    {
        let mut statement =
            conn.prepare("SELECT id, ordinal, width_px FROM shelves ORDER BY ordinal")?;
        let rows = statement.query_map([], |row| {
            Ok(ShelfSlots {
                id: row.get(0)?,
                ordinal: row.get(1)?,
                width_px: row.get(2)?,
                used: HashSet::new(),
                used_px: 0,
                books: 0,
            })
        })?;
        for row in rows {
            shelves.push(row?);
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
        let (shelf_id, slot_index, hash, title, authors) = row?;
        let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
        let width_px = spine_width_px(&hash, &title, &authors);
        if let Some(shelf) = shelves.iter_mut().find(|shelf| shelf.id == shelf_id) {
            shelf.take(slot_index, width_px);
        }
    }
    Ok(shelves)
}

pub(super) fn ordered_book_ids(conn: &Connection, shelf_id: i64) -> Result<Vec<i64>> {
    let mut statement = conn.prepare(
        "SELECT id FROM books WHERE shelf_id = ?1 ORDER BY slot_index, title COLLATE NOCASE, id",
    )?;
    let ids = statement
        .query_map([shelf_id], |row| row.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(ids)
}

pub(super) fn reassign_slots(conn: &Connection, ids: &[i64], shelf_id: i64) -> Result<()> {
    // The table has UNIQUE(shelf_id, slot_index) and a slot >= 0 check. Park
    // every affected book on a unique far-away slot before writing the final
    // contiguous order, so a forward move cannot transiently collide with the
    // slot it is passing.
    for id in ids {
        conn.execute(
            "UPDATE books SET shelf_id = ?1, slot_index = ?2 WHERE id = ?3",
            params![shelf_id, 1_000_000_000 + id, id],
        )?;
    }
    for (slot, id) in ids.iter().enumerate() {
        conn.execute(
            "UPDATE books SET shelf_id = ?1, slot_index = ?2 WHERE id = ?3",
            params![shelf_id, slot as i64, id],
        )?;
    }
    Ok(())
}

/// The ordinal a new shelf appends at: the wall is an ordered, finite space.
pub(super) fn next_ordinal(conn: &Connection) -> Result<i64> {
    conn.query_row(
        "SELECT COALESCE(MAX(ordinal), -1) + 1 FROM shelves",
        [],
        |row| row.get(0),
    )
    .map_err(Error::from)
}

/// Place one new spine of `width_px` on the lowest shelf with room, appending
/// a shelf at the end of the wall when every shelf is full.
pub(super) fn allocate_slot(
    conn: &Connection,
    shelves: &mut Vec<ShelfSlots>,
    spine_width_px: i64,
) -> Result<(i64, i64, i64, bool)> {
    for shelf in shelves.iter_mut() {
        if shelf.has_room_for(spine_width_px) {
            let mut slot = 0;
            while shelf.used.contains(&slot) {
                slot += 1;
            }
            shelf.take(slot, spine_width_px);
            return Ok((shelf.id, slot, shelf.ordinal, false));
        }
    }

    // Every shelf is full: append one at the end of the wall and put the book
    // at its first slot. A new shelf is at least as wide as the book it must
    // hold, so a single oversized spine can never be placed on a board that
    // cannot take it.
    let ordinal = next_ordinal(conn)?;
    let width_px = DEFAULT_SHELF_WIDTH_PX.max(spine_width_px);
    conn.execute(
        "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
        params![ordinal, width_px],
    )?;
    let id = conn.last_insert_rowid();
    let mut appended = ShelfSlots {
        id,
        ordinal,
        width_px,
        used: HashSet::new(),
        used_px: 0,
        books: 0,
    };
    appended.take(0, spine_width_px);
    shelves.push(appended);
    Ok((id, 0, ordinal, true))
}

/// The width each item in a shelf's row spends, in row order, ignoring books
/// the caller is about to change.
///
/// A book that belongs to a pile is skipped for its own spine; the pile's base
/// book spends the pile's footprint instead
/// ([`crate::stack_pose::pile_footprint_px`]), so the whole pile costs the row
/// exactly what it costs the eye.
/// The row items a shelf's books form, as `(row item id, width)` in row
/// order: a lone book by its own id, a pile by its base book's id at the
/// pile's footprint. This is the addressable row the board seams name.
pub(super) fn row_book_items(conn: &Connection, shelf_id: i64) -> Result<Vec<(i64, i64)>> {
    let mut statement = conn.prepare(
        "SELECT id, content_hash, title, authors FROM books
         WHERE shelf_id = ?1 ORDER BY slot_index, title COLLATE NOCASE, id",
    )?;
    let rows = statement.query_map([shelf_id], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (book_id, hash, title, authors) = row?;
        let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
        let Some(stack_id) = stack_base_of(conn, book_id)? else {
            items.push((book_id, spine_width_px(&hash, &title, &authors)));
            continue;
        };
        if stack_id != book_id {
            // A band above the base spends nothing on its own.
            continue;
        }
        items.push((book_id, stack_footprint_px(conn, stack_id)?));
    }
    Ok(items)
}

pub(super) fn row_item_widths_excluding(
    conn: &Connection,
    shelf_id: i64,
    exclude: &[i64],
) -> Result<Vec<i64>> {
    let mut widths = Vec::new();
    for (book_id, width) in row_book_items(conn, shelf_id)? {
        if exclude.contains(&book_id) {
            continue;
        }
        widths.push(width);
    }
    Ok(widths)
}

/// The pile a book belongs to, if any: `Some(base_book_id)`.
fn stack_base_of(conn: &Connection, book_id: i64) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT stack_id FROM stack_member WHERE book_id = ?1",
        [book_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(Error::from)
}

/// The width a pile spends, from its bands' stored poses and real bindings.
pub(super) fn stack_footprint_px(conn: &Connection, stack_id: i64) -> Result<i64> {
    let mut bands = Vec::new();
    let mut statement = conn.prepare(
        "SELECT b.content_hash, b.title, b.authors, m.yaw_deg, m.dx_px, m.dz_px
         FROM stack_member m JOIN books b ON b.id = m.book_id
         WHERE m.stack_id = ?1 ORDER BY m.position",
    )?;
    let rows = statement.query_map([stack_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, f64>(3)?,
            row.get::<_, f64>(4)?,
            row.get::<_, f64>(5)?,
        ))
    })?;
    for row in rows {
        let (hash, title, authors, yaw_deg, dx_px, dz_px) = row?;
        let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
        let seed = spine_identity_seed(&hash, &title, &authors);
        let length_px = crate::stack_pose::band_length_px(seed);
        bands.push(crate::stack_pose::BandShape {
            length_px,
            depth_px: crate::stack_pose::band_depth_px(length_px),
            thickness_px: crate::stack_pose::band_thickness_px(seed),
            yaw_deg,
            dx_px,
            dz_px,
        });
    }
    Ok(crate::stack_pose::pile_footprint_px(&bands) as i64)
}

/// The widths of every item in a shelf's row, spines, piles and board objects.
///
/// A pile is one item spending its footprint (see [`row_item_widths_for_books`]);
/// a `front`/`behind`/`top` object spends nothing and is not here. This is the
/// one place the row's items are counted, so `used`, `items` and the refusal
/// numbers can never disagree about what a pile costs.
pub(super) fn row_widths(conn: &Connection, shelf_id: i64) -> Result<Vec<i64>> {
    row_widths_excluding(conn, shelf_id, &[])
}

/// The same row, ignoring books the caller is about to change.
pub(super) fn row_widths_excluding(
    conn: &Connection,
    shelf_id: i64,
    exclude: &[i64],
) -> Result<Vec<i64>> {
    let mut widths = row_item_widths_excluding(conn, shelf_id, exclude)?;
    let mut statement = conn.prepare(
        "SELECT kind, scale_pct FROM shelf_object
         WHERE shelf_id = ?1 AND depth = 'board' ORDER BY id",
    )?;
    let objects = statement
        .query_map([shelf_id], |row| {
            Ok((row.get::<_, ShelfObjectKind>(0)?, row.get::<_, i64>(1)?))
        })?
        .map(|row| row.map(|(kind, scale_pct)| object_scaled_size_px(kind, scale_pct).width))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    widths.extend(objects);
    Ok(widths)
}

/// What a shelf's row spends, gaps included.
pub(super) fn used_px_of_shelf(conn: &Connection, shelf_id: i64) -> Result<i64> {
    Ok(used_px(row_widths(conn, shelf_id)?))
}

/// How many items a shelf's row holds, spines, piles and board objects together.
pub(super) fn items_on_shelf(conn: &Connection, shelf_id: i64) -> Result<i64> {
    Ok(row_widths(conn, shelf_id)?.len() as i64)
}

/// Whether a row with `items` items and `used_px` spent can take one more of
/// `width_px`, its separating gap included.
pub(super) fn row_has_room(width_px: i64, items: i64, used_px: i64, item_px: i64) -> bool {
    used_px + needed_px(items, item_px) <= width_px
}

/// The width a book's spine occupies, read from the row it is stored in.
pub(super) fn book_spine_width(conn: &Connection, book_id: i64) -> Result<i64> {
    let (hash, title, authors): (String, String, String) = conn
        .query_row(
            "SELECT content_hash, title, authors FROM books WHERE id = ?1",
            [book_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or(Error::BookNotFound { id: book_id })?;
    let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
    Ok(spine_width_px(&hash, &title, &authors))
}

/// The board width and how much of it the books spend, as the wire sees it.
pub(super) fn room_of(conn: &Connection, shelf_id: i64) -> Result<Room> {
    let width_px: i64 = conn
        .query_row(
            "SELECT width_px FROM shelves WHERE id = ?1",
            [shelf_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(Error::ShelfNotFound { id: shelf_id })?;
    // Room includes board objects: they are part of the row the reader sees.
    let used = used_px_of_shelf(conn, shelf_id)?;
    Ok(Room {
        shelf_id,
        width_px,
        used_px: used,
        free_px: free_px(width_px, used),
    })
}

/// Everything needed to insert one newly discovered book.
pub(super) struct NewBook<'a> {
    pub(super) scanned: &'a ScannedBook,
    pub(super) content_hash: &'a str,
    pub(super) quick_key: &'a str,
    pub(super) metadata: &'a metadata::ParsedMetadata,
    pub(super) cover: Option<&'a (PathBuf, CoverSource)>,
    pub(super) shelf_id: i64,
    pub(super) slot_index: i64,
    pub(super) added_at: i64,
}

pub(super) fn insert_book(conn: &Connection, book: NewBook<'_>) -> Result<()> {
    let NewBook {
        scanned,
        content_hash,
        quick_key,
        metadata,
        cover,
        shelf_id,
        slot_index,
        added_at,
    } = book;
    let authors = serde_json::to_string(&metadata.authors)
        .map_err(|error| Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error)))?;
    let cover_path = cover.map(|(path, _)| path.to_string_lossy().into_owned());
    let cover_source = cover.map(|(_, source)| *source);
    // The final fallback must never show the extension on a shelf.
    let fallback_title = scanned
        .name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(&scanned.name);

    conn.execute(
        "INSERT INTO books (
             content_hash, quick_key, path, format, title, authors, series, language,
             description, publisher, published_date, identifier, page_count, cover_path,
             cover_source, added_at, shelf_id, slot_index,
             file_cover_path, file_cover_source, file_description, spine_style
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, 'art')",
        params![
            content_hash,
            quick_key,
            scanned.path,
            scanned.format,
            metadata.title.as_deref().unwrap_or(fallback_title),
            authors,
            metadata.series,
            metadata.language,
            metadata.description,
            metadata.publisher,
            metadata.published_date,
            metadata.identifier,
            metadata.page_count,
            cover_path,
            cover_source,
            added_at,
            shelf_id,
            slot_index,
            cover_path,
            cover_source,
            metadata.description,
        ],
    )?;
    Ok(())
}
