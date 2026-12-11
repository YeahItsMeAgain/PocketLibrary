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
use super::placement::{items_on_shelf, row_book_items, used_px_of_shelf};
use crate::error::{Error, Result};
use crate::models::{
    ShelfObject, ShelfObjectDepth, ShelfObjectKind, ShelfObjectStyle, object_size_px,
};
use crate::shelf_room::{free_px, needed_px};

impl Service {
    /// Every object on every shelf, in creation order.
    pub fn list_shelf_objects(&self) -> Result<Vec<ShelfObject>> {
        let conn = self.connection()?;
        let mut statement = conn.prepare(
            "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                    print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url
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
    /// `x` is its left edge from that book's left edge. It may go negative:
    /// a free drag anchors at commit to the book under the object's centre,
    /// and an object wider than that book starts left of its edge.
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
        self.place_shelf_object_styled(
            shelf_id,
            kind,
            depth,
            book_id,
            x,
            after_book_id,
            ShelfObjectStyle::default(),
        )
    }

    /// Stand a new styled object: a cat `frame` with its chosen print, or a
    /// `photo` with its picture and dressing from the Edit picture page.
    #[allow(clippy::too_many_arguments)]
    pub fn place_shelf_object_styled(
        &self,
        shelf_id: i64,
        kind: ShelfObjectKind,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: i64,
        after_book_id: Option<i64>,
        style: ShelfObjectStyle,
    ) -> Result<ShelfObject> {
        checked_style(kind, &style)?;
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let width_px = shelf_width(&tx, shelf_id)?;
        let anchor = checked_anchor(&tx, shelf_id, depth, book_id)?;
        let after = checked_board_after(&tx, shelf_id, depth, after_book_id)?;
        if anchor.is_none() {
            ensure_board_room(&tx, shelf_id, width_px, kind, None)?;
            ensure_board_paint_clear(&tx, shelf_id, kind, x, after, None)?;
        }
        if let Some(anchor) = anchor
            && let Some(occupant) = anchored_occupant(&tx, shelf_id, anchor, depth)?
        {
            bump_to_board(&tx, shelf_id, width_px, &occupant)?;
        }
        // A board object's `x` is its free offset from its seam seat (the
        // flex slot it spends width at): the wall paints seat + x, clamped
        // to the drawn interior, so a board drag follows the finger exactly
        // like a front one and lands where it was previewed. `0` is the
        // seat itself, which is what every older row stores.
        tx.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, after_book_id, created_at,
                 print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                shelf_id,
                kind,
                depth,
                anchor,
                x,
                after,
                super::unix_timestamp(),
                style.print_variant,
                style.finish,
                i64::from(style.mat),
                style.crop_zoom,
                style.pan_x,
                style.pan_y,
                style.image_data_url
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
            print_variant: style.print_variant,
            finish: style.finish,
            mat: style.mat,
            crop_zoom: style.crop_zoom,
            pan_x: style.pan_x,
            pan_y: style.pan_y,
            image_data_url: style.image_data_url,
        })
    }

    /// Re-dress a `photo` object from the Edit picture page: its picture,
    /// finish, mat and crop. The shelf, depth and anchor do not move.
    pub fn update_shelf_object_picture(
        &self,
        object_id: i64,
        style: ShelfObjectStyle,
    ) -> Result<ShelfObject> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let current = object_row(&tx, object_id)?;
        if current.kind != ShelfObjectKind::Photo {
            return Err(Error::InvalidObjectPicture);
        }
        checked_style(current.kind, &style)?;
        tx.execute(
            "UPDATE shelf_object
             SET finish = ?1, mat = ?2, crop_zoom = ?3, pan_x = ?4, pan_y = ?5,
                 image_data_url = ?6
             WHERE id = ?7",
            params![
                style.finish,
                i64::from(style.mat),
                style.crop_zoom,
                style.pan_x,
                style.pan_y,
                style.image_data_url,
                object_id
            ],
        )?;
        tx.commit()?;
        Ok(ShelfObject {
            finish: style.finish,
            mat: style.mat,
            crop_zoom: style.crop_zoom,
            pan_x: style.pan_x,
            pan_y: style.pan_y,
            image_data_url: style.image_data_url,
            ..current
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
        self.move_shelf_object_on_shelf(object_id, None, depth, book_id, x, after_book_id)
    }

    /// Move an object to another shelf (or stay), at a depth named against
    /// the **target** shelf: its room, its anchor book and its board peers
    /// are all the target's. The shelf change and the new seat commit in one
    /// transaction, so a refusal — the target board is full, the painted box
    /// would settle over a neighbour, the anchor book stands elsewhere —
    /// leaves the object exactly where it stood. `None` keeps its shelf.
    #[allow(clippy::too_many_arguments)]
    pub fn move_shelf_object_to_shelf(
        &self,
        object_id: i64,
        shelf_id: Option<i64>,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
        after_book_id: Option<i64>,
    ) -> Result<ShelfObject> {
        self.move_shelf_object_on_shelf(object_id, shelf_id, depth, book_id, x, after_book_id)
    }

    #[allow(clippy::too_many_arguments)]
    fn move_shelf_object_on_shelf(
        &self,
        object_id: i64,
        target_shelf_id: Option<i64>,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
        after_book_id: Option<i64>,
    ) -> Result<ShelfObject> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let current = object_row(&tx, object_id)?;
        let target_shelf_id = target_shelf_id.unwrap_or(current.shelf_id);
        let width_px = shelf_width(&tx, target_shelf_id)?;
        let anchor = checked_anchor(&tx, target_shelf_id, depth, book_id)?;
        let after = checked_board_after(&tx, target_shelf_id, depth, after_book_id)?;
        if anchor.is_none() {
            ensure_board_room(
                &tx,
                target_shelf_id,
                width_px,
                current.kind,
                Some(object_id),
            )?;
        }
        if let Some(anchor) = anchor
            && let Some(occupant) = anchored_occupant(&tx, target_shelf_id, anchor, depth)?
            && occupant.id != object_id
        {
            bump_to_board(&tx, target_shelf_id, width_px, &occupant)?;
        }
        // Anchored: the offset from the anchor book. Board: the free offset
        // from the seam seat; a caller that names no offset keeps the one it
        // stands at (or the seat itself when joining the board), so older
        // callers that pass `None` still land exactly on the seat.
        let keep_current = anchor.is_some() || current.depth == ShelfObjectDepth::Board;
        let x = x.unwrap_or(if keep_current { current.x } else { 0 });
        if depth == ShelfObjectDepth::Board {
            ensure_board_paint_clear(
                &tx,
                target_shelf_id,
                current.kind,
                x,
                after,
                Some(object_id),
            )?;
        }
        tx.execute(
            "UPDATE shelf_object
             SET shelf_id = ?1, depth = ?2, book_id = ?3, x = ?4, after_book_id = ?5
             WHERE id = ?6",
            params![target_shelf_id, depth, anchor, x, after, object_id],
        )?;
        tx.commit()?;
        Ok(ShelfObject {
            id: object_id,
            shelf_id: target_shelf_id,
            kind: current.kind,
            depth,
            book_id: anchor,
            after_book_id: after,
            x,
            print_variant: current.print_variant,
            finish: current.finish,
            mat: current.mat,
            crop_zoom: current.crop_zoom,
            pan_x: current.pan_x,
            pan_y: current.pan_y,
            image_data_url: current.image_data_url,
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

/// What a styled kind may carry. The crop and pan ranges mirror the DB CHECKs;
/// a `photo` must arrive with a bounded data-URL picture, never an empty frame.
fn checked_style(kind: ShelfObjectKind, style: &ShelfObjectStyle) -> Result<()> {
    if !(100..=220).contains(&style.crop_zoom)
        || !(0..=100).contains(&style.pan_x)
        || !(0..=100).contains(&style.pan_y)
    {
        return Err(Error::InvalidObjectPicture);
    }
    if let Some(url) = &style.image_data_url
        && (url.len() > 600_000 || !url.starts_with("data:image/"))
    {
        return Err(Error::InvalidObjectPicture);
    }
    if kind == ShelfObjectKind::Photo
        && !style
            .image_data_url
            .as_deref()
            .is_some_and(|url| !url.is_empty())
    {
        return Err(Error::InvalidObjectPicture);
    }
    Ok(())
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
        print_variant: row.get(7)?,
        finish: row.get(8)?,
        mat: row.get::<_, i64>(9)? != 0,
        crop_zoom: row.get(10)?,
        pan_x: row.get(11)?,
        pan_y: row.get(12)?,
        image_data_url: row.get(13)?,
    })
}

fn object_row(conn: &Connection, object_id: i64) -> Result<ShelfObject> {
    conn.query_row(
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url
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
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url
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
        return Err(Error::ObjectBumpFull {
            id: shelf_id,
            kind: occupant.kind.as_str().to_owned(),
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
        // Only a slot on this very shelf is given back: a cross-shelf move
        // spends its width on the target without freeing anything there.
        if existing.depth == ShelfObjectDepth::Board && existing.shelf_id == shelf_id {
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

/// Whether a board piece painted at its seam seat plus the free offset
/// `x` would settle beside every neighbour — the painted-box rule.
///
/// The row is walked in its post-commit order (books and piles, each
/// board piece after the book it names or at the row's end, the
/// candidate inserted among its seam peers by id): seats accumulate
/// width plus gap, a peer paints at its seat plus its stored `x`, and
/// the candidate at its seat plus `x`. Refused when the candidate's
/// painted box intersects a book's box or another board piece's painted
/// box by more than the 2 px tolerance the wall paints with. This is
/// the check the free board offset (ea01979) never had: the seat spend
/// was refused for room, but the painted box could settle squarely over
/// the clock beside it, or over the seam book itself. Front/behind/top
/// keep their freedom and never come here.
fn ensure_board_paint_clear(
    conn: &Connection,
    shelf_id: i64,
    kind: ShelfObjectKind,
    x: i64,
    after_book_id: Option<i64>,
    ignore_id: Option<i64>,
) -> Result<()> {
    let items = row_book_items(conn, shelf_id)?;
    let mut statement = conn.prepare(
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url
         FROM shelf_object
         WHERE shelf_id = ?1 AND depth = 'board' ORDER BY id",
    )?;
    let peers: Vec<ShelfObject> = statement
        .query_map([shelf_id], object_from_row)?
        .filter_map(|row| match row {
            Ok(object) if Some(object.id) != ignore_id => Some(Ok(object)),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;

    // The seam group an `after` names in row order: the item it follows,
    // or the row's end when it names none (or one no longer an item).
    let group_of = |after: Option<i64>| -> Option<i64> {
        after.filter(|book_id| items.iter().any(|(id, _)| id == book_id))
    };
    let candidate_group = group_of(after_book_id);
    // A placement appends after every existing peer (its future id is
    // the greatest); a move keeps its own place among its seam peers.
    let candidate_order = ignore_id.unwrap_or(i64::MAX);
    let candidate_width = object_size_px(kind).width;

    enum Entry {
        Book(i64),
        Peer(ShelfObject),
        Candidate,
    }
    let mut sequence: Vec<Entry> = Vec::new();
    let group_entries = |group: Option<i64>, sequence: &mut Vec<Entry>| {
        let mut here: Vec<(i64, Entry)> = peers
            .iter()
            .filter(|peer| group_of(peer.after_book_id) == group)
            .map(|peer| (peer.id, Entry::Peer(peer.clone())))
            .collect();
        if candidate_group == group {
            here.push((candidate_order, Entry::Candidate));
        }
        here.sort_by_key(|(order, _)| *order);
        sequence.extend(here.into_iter().map(|(_, entry)| entry));
    };
    for (book_id, width) in &items {
        sequence.push(Entry::Book(*width));
        group_entries(Some(*book_id), &mut sequence);
    }
    group_entries(None, &mut sequence);

    let mut left: i64 = 0;
    let mut candidate_box: Option<(i64, i64)> = None;
    let mut obstacles: Vec<(i64, i64, String)> = Vec::new();
    for entry in &sequence {
        let (width, painted, other): (i64, i64, Option<String>) = match entry {
            Entry::Book(width) => (*width, left, Some("a book".to_owned())),
            Entry::Peer(peer) => {
                let width = object_size_px(peer.kind).width;
                (
                    width,
                    left + peer.x,
                    Some(format!("the {}", peer.kind.as_str())),
                )
            }
            Entry::Candidate => {
                candidate_box = Some((left + x, left + x + candidate_width));
                left += candidate_width + crate::shelf_room::SPINE_GAP_PX;
                continue;
            }
        };
        if let Some(other) = other {
            obstacles.push((painted, painted + width, other));
        }
        left += width + crate::shelf_room::SPINE_GAP_PX;
    }
    let Some((candidate_left, candidate_right)) = candidate_box else {
        return Ok(());
    };
    for (obstacle_left, obstacle_right, other) in &obstacles {
        let intersection =
            (candidate_right.min(*obstacle_right) - candidate_left.max(*obstacle_left)).max(0);
        if intersection > 2 {
            return Err(Error::ObjectOverlap {
                kind: kind.as_str().to_owned(),
                other: other.clone(),
            });
        }
    }
    Ok(())
}
