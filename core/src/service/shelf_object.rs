//! Shelf objects: the little things standing on a shelf board.
//!
//! An object is one row in `shelf_object`, shelf-scoped so it survives a
//! restart, a move and a backup. It stands at a depth: `behind` or `front` of
//! the one book it describes and spends no row width, or `board`, where it is
//! another item in the row and spends its own width like a spine.
//!
//! The room rule is the same one a book move uses ([`crate::shelf_room`]):
//! the shelf's `width_px` is a budget, and a `board` object that does not fit
//! is refused with the px that were short rather than silently moved in front.
//! One object per anchor per depth: attaching over an occupied depth bumps the
//! earlier object to the board, and that bump is refused when the board cannot
//! take it. `top` rests on a pile: it names the pile's base book and spends no
//! row width, because the pile beneath it already spends its footprint.

use rusqlite::{Connection, OptionalExtension, params};

use super::Service;
use super::placement::{items_on_shelf, used_px_of_shelf};
use crate::error::{Error, Result};
use crate::models::{ShelfObject, ShelfObjectDepth, ShelfObjectKind, object_size_px};
use crate::shelf_room::{free_px, needed_px};

impl Service {
    /// Every object on every shelf, in creation order.
    pub fn list_shelf_objects(&self) -> Result<Vec<ShelfObject>> {
        let conn = self.connection()?;
        let mut statement = conn.prepare(
            "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id
             FROM shelf_object ORDER BY id",
        )?;
        let objects = statement
            .query_map([], object_from_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(objects)
    }

    /// Stand a new object on a shelf at one depth.
    ///
    /// A `board` object spends its width from the shelf's budget. A `behind`
    /// or `front` object must name a book on that shelf and spends nothing;
    /// `x` is its left edge from that book's left edge, never negative.
    pub fn place_shelf_object(
        &self,
        shelf_id: i64,
        kind: ShelfObjectKind,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: i64,
    ) -> Result<ShelfObject> {
        self.place_shelf_object_after(shelf_id, kind, depth, book_id, x, None)
    }

    /// Stand a new object, optionally **after** a book when it is on the board.
    ///
    /// The board is a row: a board object may now be inserted between two
    /// books by naming the book it follows. `None` keeps the old meaning —
    /// after the whole row.
    pub fn place_shelf_object_after(
        &self,
        shelf_id: i64,
        kind: ShelfObjectKind,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: i64,
        after_book_id: Option<i64>,
    ) -> Result<ShelfObject> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let width_px = shelf_width(&tx, shelf_id)?;
        let anchor = checked_anchor(&tx, shelf_id, depth, book_id)?;
        let after = checked_board_after(&tx, shelf_id, depth, after_book_id)?;
        if anchor.is_none() {
            ensure_board_room(&tx, shelf_id, width_px, kind, None)?;
        }
        if let Some(anchor) = anchor
            && let Some(occupant) = anchored_occupant(&tx, shelf_id, anchor, depth)?
        {
            bump_to_board(&tx, shelf_id, width_px, &occupant)?;
        }
        let x = if anchor.is_some() { x.max(0) } else { 0 };
        tx.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, after_book_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                shelf_id,
                kind,
                depth,
                anchor,
                x,
                after,
                super::unix_timestamp()
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(ShelfObject {
            id,
            shelf_id,
            kind,
            depth,
            book_id: anchor,
            after_book_id: after,
            x,
        })
    }

    /// Move an object to another depth, or to another book at the same depth.
    ///
    /// The board's room is re-checked from scratch; the moving object is not
    /// counted against itself. A move onto an occupied anchored depth bumps
    /// that occupant to the board, exactly like placing over it.
    pub fn move_shelf_object(
        &self,
        object_id: i64,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
    ) -> Result<ShelfObject> {
        self.move_shelf_object_after(object_id, depth, book_id, x, None)
    }

    /// Move an object, optionally naming the book a board object follows.
    pub fn move_shelf_object_after(
        &self,
        object_id: i64,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
        after_book_id: Option<i64>,
    ) -> Result<ShelfObject> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let current = object_row(&tx, object_id)?;
        let width_px = shelf_width(&tx, current.shelf_id)?;
        let anchor = checked_anchor(&tx, current.shelf_id, depth, book_id)?;
        let after = checked_board_after(&tx, current.shelf_id, depth, after_book_id)?;
        if anchor.is_none() {
            ensure_board_room(
                &tx,
                current.shelf_id,
                width_px,
                current.kind,
                Some(object_id),
            )?;
        }
        if let Some(anchor) = anchor
            && let Some(occupant) = anchored_occupant(&tx, current.shelf_id, anchor, depth)?
            && occupant.id != object_id
        {
            bump_to_board(&tx, current.shelf_id, width_px, &occupant)?;
        }
        let x = if anchor.is_some() {
            x.unwrap_or(current.x).max(0)
        } else {
            0
        };
        tx.execute(
            "UPDATE shelf_object
             SET depth = ?1, book_id = ?2, x = ?3, after_book_id = ?4
             WHERE id = ?5",
            params![depth, anchor, x, after, object_id],
        )?;
        tx.commit()?;
        Ok(ShelfObject {
            id: object_id,
            shelf_id: current.shelf_id,
            kind: current.kind,
            depth,
            book_id: anchor,
            after_book_id: after,
            x,
        })
    }

    /// Take one object off the shelf. Removing one that is already gone is an
    /// error, so a double tap cannot silently pretend to succeed.
    pub fn remove_shelf_object(&self, object_id: i64) -> Result<()> {
        let conn = self.connection()?;
        let removed = conn.execute("DELETE FROM shelf_object WHERE id = ?1", [object_id])?;
        if removed == 0 {
            return Err(Error::ShelfObjectNotFound { id: object_id });
        }
        Ok(())
    }
}

fn object_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ShelfObject> {
    Ok(ShelfObject {
        id: row.get(0)?,
        shelf_id: row.get(1)?,
        kind: row.get(2)?,
        depth: row.get(3)?,
        book_id: row.get(4)?,
        x: row.get(5)?,
        after_book_id: row.get(6)?,
    })
}

fn object_row(conn: &Connection, object_id: i64) -> Result<ShelfObject> {
    conn.query_row(
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id
         FROM shelf_object WHERE id = ?1",
        [object_id],
        object_from_row,
    )
    .optional()?
    .ok_or(Error::ShelfObjectNotFound { id: object_id })
}

fn shelf_width(conn: &Connection, shelf_id: i64) -> Result<i64> {
    conn.query_row(
        "SELECT width_px FROM shelves WHERE id = ?1",
        [shelf_id],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(Error::ShelfNotFound { id: shelf_id })
}

/// The book a board object may stand after.
///
/// Only a board object has one. The book must be on this shelf, and a book
/// lying in a pile is addressed by the pile's base, because the row item is
/// the pile. `None` means the end of the row.
fn checked_board_after(
    conn: &Connection,
    shelf_id: i64,
    depth: ShelfObjectDepth,
    after_book_id: Option<i64>,
) -> Result<Option<i64>> {
    if depth != ShelfObjectDepth::Board {
        if let Some(book_id) = after_book_id {
            return Err(Error::ObjectAnchor { book_id, shelf_id });
        }
        return Ok(None);
    }
    let Some(book_id) = after_book_id else {
        return Ok(None);
    };
    let on_shelf: Option<i64> = conn
        .query_row(
            "SELECT shelf_id FROM books WHERE id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    if on_shelf != Some(shelf_id) {
        return Err(Error::ObjectAnchor { book_id, shelf_id });
    }
    let stack_base: Option<i64> = conn
        .query_row(
            "SELECT stack_id FROM stack_member WHERE book_id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Some(stack_base.unwrap_or(book_id)))
}

/// The anchor a depth is allowed to store.
///
/// A `board` object has no anchor, so a book id sent with it is a contradiction
/// rather than something to ignore. A `behind`/`front` object must name a book
/// that is standing on this very shelf. A `top` object must name the base book
/// of a pile on this shelf, so an object can never rest on empty air.
fn checked_anchor(
    conn: &Connection,
    shelf_id: i64,
    depth: ShelfObjectDepth,
    book_id: Option<i64>,
) -> Result<Option<i64>> {
    if !depth.is_anchored() {
        if let Some(book_id) = book_id {
            return Err(Error::ObjectAnchor { book_id, shelf_id });
        }
        return Ok(None);
    }
    let book_id = book_id.ok_or(Error::ObjectAnchor {
        book_id: 0,
        shelf_id,
    })?;
    let on_shelf: Option<i64> = conn
        .query_row(
            "SELECT shelf_id FROM books WHERE id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    if on_shelf != Some(shelf_id) {
        return Err(Error::ObjectAnchor { book_id, shelf_id });
    }
    if depth.is_on_top() {
        // The anchor must be a pile's base, not the top band or a lone book.
        let is_base: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM stack_member WHERE book_id = ?1 AND stack_id = ?1)",
            [book_id],
            |row| row.get(0),
        )?;
        if !is_base {
            return Err(Error::StackNotFound { id: book_id });
        }
    }
    Ok(Some(book_id))
}

fn anchored_occupant(
    conn: &Connection,
    shelf_id: i64,
    book_id: i64,
    depth: ShelfObjectDepth,
) -> Result<Option<ShelfObject>> {
    conn.query_row(
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id
         FROM shelf_object WHERE shelf_id = ?1 AND book_id = ?2 AND depth = ?3",
        params![shelf_id, book_id, depth],
        object_from_row,
    )
    .optional()
    .map_err(Error::from)
}

/// Push an occupant onto the board, or refuse and say by how much.
fn bump_to_board(
    conn: &Connection,
    shelf_id: i64,
    width_px: i64,
    occupant: &ShelfObject,
) -> Result<()> {
    let used = used_px_of_shelf(conn, shelf_id)?;
    let items = items_on_shelf(conn, shelf_id)?;
    let occupant_width = object_size_px(occupant.kind).width;
    let needed = needed_px(items, occupant_width);
    if used + needed > width_px {
        return Err(Error::ShelfFull {
            id: shelf_id,
            needs_px: needed,
            free_px: free_px(width_px, used),
        });
    }
    conn.execute(
        "UPDATE shelf_object
         SET depth = 'board', book_id = NULL, after_book_id = NULL, x = 0
         WHERE id = ?1",
        [occupant.id],
    )?;
    Ok(())
}

/// Whether a board object of `kind` fits, counting the room it would spend and
/// the gap before it. `ignore_id` is the moving object itself, whose own width
/// must not be counted against it while it is still on the board.
fn ensure_board_room(
    conn: &Connection,
    shelf_id: i64,
    width_px: i64,
    kind: ShelfObjectKind,
    ignore_id: Option<i64>,
) -> Result<()> {
    let mut used = used_px_of_shelf(conn, shelf_id)?;
    let mut items = items_on_shelf(conn, shelf_id)?;
    if let Some(id) = ignore_id {
        let existing = object_row(conn, id)?;
        if existing.depth == ShelfObjectDepth::Board {
            // Take its width and gap back out, leaving the row it would join.
            used -= object_size_px(existing.kind).width + crate::shelf_room::SPINE_GAP_PX;
            items -= 1;
        }
    }
    let needed = needed_px(items, object_size_px(kind).width);
    if used + needed > width_px {
        return Err(Error::ShelfFull {
            id: shelf_id,
            needs_px: needed,
            free_px: free_px(width_px, used),
        });
    }
    Ok(())
}
