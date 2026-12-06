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
use crate::models::{CoverSource, Room, ShelfObjectKind, object_size_px};
use crate::shelf_room::{DEFAULT_SHELF_WIDTH_PX, fits, free_px, needed_px, used_px};
use crate::source::ScannedBook;
use crate::spine_width::spine_width_px;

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
    fn has_room_for(&self, width_px: i64) -> bool {
        fits(self.width_px, self.books, self.used_px, width_px)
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

/// What the books on one shelf spend, gaps included.
pub(super) fn used_px_of_books(conn: &Connection, shelf_id: i64) -> Result<i64> {
    let mut statement = conn.prepare(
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
        widths.push(spine_width_px(&hash, &title, &authors));
    }
    Ok(used_px(widths))
}

/// What a shelf's row spends once its board objects are counted.
///
/// A board object is one more item in the spines' 1px-gapped row, so the gaps
/// are counted once across spines and objects together: the spines' own `used`
/// already holds their gaps, and each object then adds its width plus the one
/// gap it needs. A `front`/`behind` object spends no width and is not counted.
pub(super) fn used_px_of_shelf(conn: &Connection, shelf_id: i64) -> Result<i64> {
    let used = used_px_of_books(conn, shelf_id)?;
    // The row already holds this many items; each board object adds its own
    // width plus the one separating gap, and grows the count for the next.
    let books: i64 = conn.query_row(
        "SELECT COUNT(*) FROM books WHERE shelf_id = ?1",
        [shelf_id],
        |row| row.get(0),
    )?;
    let mut statement = conn.prepare(
        "SELECT kind FROM shelf_object
         WHERE shelf_id = ?1 AND depth = 'board' ORDER BY id",
    )?;
    let widths = statement
        .query_map([shelf_id], |row| row.get::<_, ShelfObjectKind>(0))?
        .map(|row| row.map(|kind| object_size_px(kind).width))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(widths
        .iter()
        .enumerate()
        .fold(used, |total, (index, width)| {
            total + needed_px(books + index as i64, *width)
        }))
}

/// How many items a shelf's row holds, spines and board objects together.
pub(super) fn items_on_shelf(conn: &Connection, shelf_id: i64) -> Result<i64> {
    let books: i64 = conn.query_row(
        "SELECT COUNT(*) FROM books WHERE shelf_id = ?1",
        [shelf_id],
        |row| row.get(0),
    )?;
    let objects: i64 = conn.query_row(
        "SELECT COUNT(*) FROM shelf_object WHERE shelf_id = ?1 AND depth = 'board'",
        [shelf_id],
        |row| row.get(0),
    )?;
    Ok(books + objects)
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
