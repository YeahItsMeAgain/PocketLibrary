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
//! One object per anchor per depth, except `top`: attaching over an occupied
//! `behind`/`front` depth bumps the earlier object to the board, and that bump
//! is refused when the board cannot take it. `top` rests on a pile: it names
//! the pile's base book and spends no row width, because the pile beneath it
//! already spends its footprint. A pile top may hold many objects side by
//! side, but they may not overlap each other or overhang the top book's
//! surface, and the newcomer is refused rather than the occupant bumped.

use rusqlite::{Connection, OptionalExtension, params};

use super::Service;
use super::placement::{items_on_shelf, row_book_items, used_px_of_shelf};
use crate::error::{Error, Result};
use crate::models::{
    OBJECT_SCALE_DEFAULT_PCT, OBJECT_SCALE_MAX_PCT, OBJECT_SCALE_MIN_PCT, ShelfObject,
    ShelfObjectDepth, ShelfObjectKind, ShelfObjectStyle, object_scaled_size_px,
};
use crate::shelf_room::{free_px, needed_px};
use crate::spine_width::spine_identity_seed;
use crate::stack_pose::{
    BandShape, PILE_REFERENCE_YAW_DEG, band_depth_px, band_half_extent_px, band_length_px,
    band_thickness_px, pile_anchor_left_px,
};

impl Service {
    /// Every object on every shelf, in creation order.
    pub fn list_shelf_objects(&self) -> Result<Vec<ShelfObject>> {
        let conn = self.connection()?;
        let mut statement = conn.prepare(
            "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                    print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url,
                    scale_pct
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
            // A new placement has no scale input: it stands at catalogue size.
            let candidate_width = object_scaled_size_px(kind, OBJECT_SCALE_DEFAULT_PCT).width;
            ensure_board_room(&tx, shelf_id, width_px, candidate_width, None)?;
            ensure_board_paint_clear(&tx, shelf_id, kind, candidate_width, x, after, None)?;
        }
        if depth == ShelfObjectDepth::Top {
            // Many objects may rest on one pile top, side by side. The
            // newcomer is refused when it would overlap a peer or overhang
            // the top book; no occupant is ever bumped off a top.
            let anchor_id = anchor.expect("a top depth is anchored");
            let candidate_width = object_scaled_size_px(kind, OBJECT_SCALE_DEFAULT_PCT).width;
            ensure_top_clear(&tx, shelf_id, anchor_id, kind, candidate_width, x, None)?;
        } else if let Some(anchor) = anchor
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
                 print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url, scale_pct)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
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
                style.image_data_url,
                OBJECT_SCALE_DEFAULT_PCT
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
            scale_pct: OBJECT_SCALE_DEFAULT_PCT,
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

    /// Set an object's uniform scale, percent of catalogue size.
    ///
    /// The scale is pose, not placement: the shelf, depth, anchor and
    /// offset do not move. A `board` object spends room at its scaled
    /// width, so a resize that outgrows the shelf's room — or whose
    /// painted box would settle over a neighbour — is refused with the
    /// same numbers a placement is refused with, and the stored scale
    /// is unchanged. `behind`/`front` spend no row width, so only the
    /// 40..=200 range is checked for them. A `top` object is checked at
    /// its new scaled width against its pile peers and the top book's
    /// surface, and refused the same way.
    pub fn resize_shelf_object(&self, object_id: i64, scale_pct: i64) -> Result<ShelfObject> {
        if !(OBJECT_SCALE_MIN_PCT..=OBJECT_SCALE_MAX_PCT).contains(&scale_pct) {
            return Err(Error::InvalidObjectScale);
        }
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let current = object_row(&tx, object_id)?;
        if current.depth == ShelfObjectDepth::Board {
            let width_px = shelf_width(&tx, current.shelf_id)?;
            let candidate_width = object_scaled_size_px(current.kind, scale_pct).width;
            ensure_board_room(
                &tx,
                current.shelf_id,
                width_px,
                candidate_width,
                Some(object_id),
            )?;
            ensure_board_paint_clear(
                &tx,
                current.shelf_id,
                current.kind,
                candidate_width,
                current.x,
                current.after_book_id,
                Some(object_id),
            )?;
        } else if current.depth == ShelfObjectDepth::Top
            && let Some(anchor_id) = current.book_id
        {
            let candidate_width = object_scaled_size_px(current.kind, scale_pct).width;
            ensure_top_clear(
                &tx,
                current.shelf_id,
                anchor_id,
                current.kind,
                candidate_width,
                current.x,
                Some(object_id),
            )?;
        }
        tx.execute(
            "UPDATE shelf_object SET scale_pct = ?1 WHERE id = ?2",
            params![scale_pct, object_id],
        )?;
        tx.commit()?;
        Ok(ShelfObject {
            scale_pct,
            ..current
        })
    }

    /// Move an object to another depth, or to another book at the same depth.
    ///
    /// The board's room is re-checked from scratch; the moving object is not
    /// counted against itself. A move onto an occupied `behind`/`front` depth
    /// bumps that occupant to the board, exactly like placing over it; a move
    /// onto a pile `top` never bumps — it is refused when it would overlap a
    /// top peer or overhang the top book.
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
        let candidate_width = object_scaled_size_px(current.kind, current.scale_pct).width;
        if anchor.is_none() {
            ensure_board_room(
                &tx,
                target_shelf_id,
                width_px,
                candidate_width,
                Some(object_id),
            )?;
        }
        if depth != ShelfObjectDepth::Top
            && let Some(anchor) = anchor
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
        if depth == ShelfObjectDepth::Top {
            let anchor_id = anchor.expect("a top depth is anchored");
            ensure_top_clear(
                &tx,
                target_shelf_id,
                anchor_id,
                current.kind,
                candidate_width,
                x,
                Some(object_id),
            )?;
        }
        if depth == ShelfObjectDepth::Board {
            ensure_board_paint_clear(
                &tx,
                target_shelf_id,
                current.kind,
                candidate_width,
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
            scale_pct: current.scale_pct,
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
        scale_pct: row.get(14)?,
    })
}

fn object_row(conn: &Connection, object_id: i64) -> Result<ShelfObject> {
    conn.query_row(
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url, scale_pct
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
                print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url, scale_pct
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
    let occupant_width = object_scaled_size_px(occupant.kind, occupant.scale_pct).width;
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

/// Whether a board object of the candidate's **scaled** width fits, counting
/// the room it would spend and the gap before it. `ignore_id` is the moving
/// (or resizing) object itself, whose own width must not be counted against
/// it while it is still on the board.
fn ensure_board_room(
    conn: &Connection,
    shelf_id: i64,
    width_px: i64,
    candidate_width: i64,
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
            used -= object_scaled_size_px(existing.kind, existing.scale_pct).width
                + crate::shelf_room::SPINE_GAP_PX;
            items -= 1;
        }
    }
    let needed = needed_px(items, candidate_width);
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
    candidate_width: i64,
    x: i64,
    after_book_id: Option<i64>,
    ignore_id: Option<i64>,
) -> Result<()> {
    let items = row_book_items(conn, shelf_id)?;
    let mut statement = conn.prepare(
        "SELECT id, shelf_id, kind, depth, book_id, x, after_book_id,
                print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url, scale_pct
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
                let width = object_scaled_size_px(peer.kind, peer.scale_pct).width;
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
                overlap_px: intersection,
            });
        }
    }
    Ok(())
}

/// Whether a candidate on a pile top sits beside every peer already there
/// and inside the top book's surface.
///
/// A top holds many objects, so there is no occupant to bump: the newcomer
/// (or the mover, at its new seat; or a resizer, at its new scaled width) is
/// refused instead. Stored `x` is the left edge at the pile's reference yaw,
/// so the candidate box `[x, x + width]` and every peer box are compared in
/// that stored-x space. The surface is the top band's extent at the same
/// reference yaw: its centre is `top.dx - pile_anchor_left(all bands)` and
/// its half-extent is [`band_half_extent_px`] at [`PILE_REFERENCE_YAW_DEG`].
/// Overlap is checked before extent, so a candidate that would paint over a
/// peer names that peer even when it also overhangs. Both rules carry the
/// board paint's 2 px tolerance. `ignore_id` is the moving/resizing object
/// itself, whose own box must not be counted against it.
fn ensure_top_clear(
    conn: &Connection,
    shelf_id: i64,
    stack_id: i64,
    candidate_kind: ShelfObjectKind,
    candidate_width: i64,
    candidate_x: i64,
    ignore_id: Option<i64>,
) -> Result<()> {
    let bands = pile_bands(conn, stack_id)?;
    let Some(top) = bands.last().copied() else {
        return Err(Error::StackNotFound { id: stack_id });
    };
    let centre_x = top.dx_px - pile_anchor_left_px(&bands);
    // The base stands on the mid-depth line: the band's length
    // foreshortened, not its painted bounding box (depth 0 here).
    let half_ref = band_half_extent_px(top.length_px, 0.0, PILE_REFERENCE_YAW_DEG);
    // Stored x is measured from the near-edge datum at the reference yaw,
    // so the painted extent in stored space shifts right by it.
    let datum =
        (top.depth_px / 2.0) * (PILE_REFERENCE_YAW_DEG * std::f64::consts::PI / 180.0).sin();
    let extent_left = centre_x - half_ref + datum;
    let extent_right = centre_x + half_ref + datum;

    let mut statement = conn.prepare(
        "SELECT id, kind, x, scale_pct FROM shelf_object
         WHERE shelf_id = ?1 AND book_id = ?2 AND depth = 'top' ORDER BY id",
    )?;
    let rows = statement.query_map(params![shelf_id, stack_id], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, ShelfObjectKind>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })?;
    let mut peers: Vec<(ShelfObjectKind, i64, i64)> = Vec::new();
    for row in rows {
        let (id, kind, x, scale_pct) = row?;
        if Some(id) == ignore_id {
            continue;
        }
        let width = object_scaled_size_px(kind, scale_pct).width;
        peers.push((kind, x, x + width));
    }

    let candidate_left = candidate_x;
    let candidate_right = candidate_x + candidate_width;
    for (kind, peer_left, peer_right) in &peers {
        let intersection =
            (candidate_right.min(*peer_right) - candidate_left.max(*peer_left)).max(0);
        if intersection > 2 {
            return Err(Error::ObjectTopOverlap {
                kind: candidate_kind.as_str().to_owned(),
                other: kind.as_str().to_owned(),
                overlap_px: intersection,
            });
        }
    }

    if (candidate_left as f64) < extent_left - 2.0 || (candidate_right as f64) > extent_right + 2.0
    {
        // The largest stretch of surface still free once every peer box is
        // subtracted from the extent, clipped to it. Floored to whole px so
        // the refusal never promises room the surface does not have.
        let mut intervals: Vec<(f64, f64)> = peers
            .iter()
            .filter_map(|(_, left, right)| {
                let left = (*left as f64).max(extent_left);
                let right = (*right as f64).min(extent_right);
                (right > left).then_some((left, right))
            })
            .collect();
        intervals.sort_by(|left, right| left.0.total_cmp(&right.0));
        let mut cursor = extent_left;
        let mut largest = 0.0_f64;
        for (left, right) in intervals {
            largest = largest.max((left - cursor).max(0.0));
            cursor = cursor.max(right);
        }
        largest = largest.max((extent_right - cursor).max(0.0));
        return Err(Error::ObjectTopFull {
            kind: candidate_kind.as_str().to_owned(),
            needs_px: candidate_width,
            free_px: largest.floor().max(0.0) as i64,
        });
    }
    Ok(())
}

/// A pile's bands in physical terms, from its stored rows: each book's
/// spine identity gives its length, depth and thickness exactly as the
/// stack service builds them, and the stored yaw/dx/dz carry its pose.
fn pile_bands(conn: &Connection, stack_id: i64) -> Result<Vec<BandShape>> {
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
    let mut bands = Vec::new();
    for row in rows {
        let (hash, title, authors, yaw_deg, dx_px, dz_px) = row?;
        let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
        let seed = spine_identity_seed(&hash, &title, &authors);
        let length_px = band_length_px(seed);
        bands.push(BandShape {
            length_px,
            depth_px: band_depth_px(length_px),
            thickness_px: band_thickness_px(seed),
            yaw_deg,
            dx_px,
            dz_px,
        });
    }
    Ok(bands)
}
