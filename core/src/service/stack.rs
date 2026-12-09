//! Stacks: forming a pile, moving a band, and taking one out again.
//!
//! A pile is a row `stack_member` per band, `position` bottom-first. Forming
//! one takes the books the reader lifted and lays them flat in that order: the
//! book that was lifted first (the one whose top it lands on) becomes the base.
//! Every member's `stack_id` points at the base book, so a pile is addressed by
//! the book the reader put on the shelf.
//!
//! Room: a pile spends its **footprint** as one row item, not one spine per
//! band. Its footprint is the union of its bands' turned x-extents
//! ([`crate::stack_pose::pile_footprint_px`]), so forming a pile on a nearly
//! full shelf is refused with the numbers rather than overflowing — the point
//! that broke the prototype's planner. A pile is never squeezed.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};

use super::Service;
use crate::error::{Error, Result};
use crate::models::{ShelfStack, StackBand};
use crate::shelf_room::{free_px, needed_px};
use crate::spine_width::spine_identity_seed;
use crate::stack_pose::{
    BandShape, MAX_BAND_DX_PX, MAX_BAND_DZ_PX, MAX_BAND_YAW_DEG, STACK_MAX_HEIGHT_PX,
    band_depth_px, band_length_px, band_thickness_px, default_dx_px, default_dz_px,
    default_yaw_deg, pile_fits_height, pile_footprint_px, pile_height_px,
};

impl Service {
    /// Every pile on every shelf, bands bottom-first.
    pub fn list_stacks(&self) -> Result<Vec<ShelfStack>> {
        let conn = self.connection()?;
        load_stacks(&conn, None)
    }

    /// Form a pile from `book_ids`, bottom-first.
    ///
    /// All the books must already stand on the same shelf and none may already
    /// belong to another pile. The shelf must have room for the pile's
    /// footprint once the lifted spines stop spending their own widths. The
    /// refusal is [`Error::ShelfFull`] with the px the pile needs and what is
    /// free, exactly like a book move, so the reader is never invited to a
    /// pile that would overflow the row.
    pub fn form_stack(&self, book_ids: &[i64]) -> Result<ShelfStack> {
        if book_ids.len() < 2 {
            return Err(Error::StackTooShort);
        }
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;

        let shelf_id = shelf_of_books(&tx, book_ids)?;
        ensure_not_stacked(&tx, book_ids)?;
        let width_px = shelf_width(&tx, shelf_id)?;
        ensure_stack_room(&tx, shelf_id, width_px, book_ids)?;

        // The base becomes `stack_id`; every lifted book stops being a row
        // item of its own, so give the pile the base's slot and retire the rest
        // (their `slot_index` is NULL while they are lying flat).
        let base = book_ids[0];
        let shapes = shapes_of(&tx, book_ids)?;
        // Every band keeps its `books` row exactly as it was: the CHECK ties
        // `shelf_id` to `slot_index`, and keeping the slot is also what puts a
        // lifted band back where it stood. The pile is one row item only in the
        // room arithmetic (`row_item_widths`), which counts its footprint once.
        for (position, book_id) in book_ids.iter().enumerate() {
            let shape = &shapes[position];
            insert_member(&tx, *book_id, base, position as i64, shape)?;
        }

        tx.commit()?;
        load_stacks(&conn, Some(base))?
            .into_iter()
            .next()
            .ok_or(Error::StackNotFound { id: base })
    }

    /// Move one band to a new `position` in its pile.
    pub fn move_stack_band(&self, book_id: i64, position: i64) -> Result<ShelfStack> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let stack_id = stack_of_book(&tx, book_id)?;
        let len = member_count(&tx, stack_id)?;
        if position < 0 || position >= len {
            return Err(Error::InvalidTarget {
                book_id,
                shelf_id: 0,
                slot_index: position,
            });
        }
        let current: i64 = tx.query_row(
            "SELECT position FROM stack_member WHERE book_id = ?1",
            [book_id],
            |row| row.get(0),
        )?;
        if current == position {
            tx.commit()?;
            return load_stacks(&conn, Some(stack_id))?
                .into_iter()
                .next()
                .ok_or(Error::StackNotFound { id: stack_id });
        }
        // Reorder in one step: park every band of the pile far out of the way,
        // then write the final order. A row-by-row shift would collide with the
        // UNIQUE(stack_id, position) the table keeps.
        let mut order = ordered_band_ids(&tx, stack_id)?;
        if let Some(at) = order.iter().position(|id| *id == book_id) {
            order.remove(at);
        }
        order.insert(position as usize, book_id);
        for id in &order {
            tx.execute(
                "UPDATE stack_member SET position = position + 1000 WHERE book_id = ?1",
                [id],
            )?;
        }
        for (at, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE stack_member SET position = ?1 WHERE book_id = ?2",
                params![at as i64, id],
            )?;
        }
        tx.commit()?;
        load_stacks(&conn, Some(stack_id))?
            .into_iter()
            .next()
            .ok_or(Error::StackNotFound { id: stack_id })
    }

    /// Lay a standing book onto an existing pile at `position`.
    ///
    /// This is what a deliberate vertical lift that lands on a pile commits:
    /// the book becomes a band, the pile's *new* footprint is re-checked
    /// against the row, and a pile that would no longer fit is refused with the
    /// numbers. A sideways drag never reaches here.
    pub fn add_to_stack(&self, book_id: i64, stack_id: i64, position: i64) -> Result<ShelfStack> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let shelf_id: i64 = tx
            .query_row(
                "SELECT shelf_id FROM books WHERE id = ?1",
                [stack_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten()
            .ok_or(Error::StackNotFound { id: stack_id })?;
        let book_shelf: Option<i64> = tx
            .query_row(
                "SELECT shelf_id FROM books WHERE id = ?1",
                [book_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if book_shelf != Some(shelf_id) {
            return Err(Error::StackNeedsOneShelf);
        }
        let is_base: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM stack_member WHERE book_id = ?1 AND stack_id = ?1)",
            [stack_id],
            |row| row.get(0),
        )?;
        if !is_base {
            return Err(Error::StackNotFound { id: stack_id });
        }
        if stack_of_book_opt(&tx, book_id)?.is_some() {
            return Err(Error::AlreadyStacked { book_id });
        }
        let len = member_count(&tx, stack_id)?;
        if position < 0 || position > len {
            return Err(Error::InvalidTarget {
                book_id,
                shelf_id,
                slot_index: position,
            });
        }

        let mut grown = stack_shapes(&tx, stack_id)?;
        let shape = shape_of_book(&tx, book_id, position as usize)?;
        grown.insert(position as usize, shape);
        let width_px = shelf_width(&tx, shelf_id)?;
        ensure_pile_room(&tx, shelf_id, width_px, stack_id, &grown, &[book_id])?;

        // Park the existing bands out of the way, insert the new one parked as
        // well (a make-believe far position), then write the final order. Every
        // write is inside one transaction, so no reader sees a half order and
        // UNIQUE(stack_id, position) never collides.
        let mut order = ordered_band_ids(&tx, stack_id)?;
        order.insert(position as usize, book_id);
        for id in &order {
            tx.execute(
                "UPDATE stack_member SET position = position + 1000 WHERE book_id = ?1",
                [id],
            )
            .or_else(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => Ok(0),
                other => Err(other),
            })?;
        }
        tx.execute(
            "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
             VALUES (?1, ?2, 5000, ?3, ?4, ?5)",
            params![
                book_id,
                stack_id,
                default_yaw_deg(position as usize),
                default_dx_px(position as usize),
                default_dz_px(position as usize)
            ],
        )?;
        for (at, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE stack_member SET position = ?1 WHERE book_id = ?2",
                params![at as i64, id],
            )?;
        }
        tx.commit()?;
        load_stacks(&conn, Some(stack_id))?
            .into_iter()
            .next()
            .ok_or(Error::StackNotFound { id: stack_id })
    }

    /// Set one band's own turn and stagger. Values beyond the camera's range
    /// are refused rather than clamped, so a stored pose always draws honestly.
    pub fn pose_stack_band(
        &self,
        book_id: i64,
        yaw_deg: f64,
        dx_px: f64,
        dz_px: f64,
    ) -> Result<StackBand> {
        if !yaw_deg.is_finite() || yaw_deg.abs() > MAX_BAND_YAW_DEG {
            return Err(Error::InvalidBandPose);
        }
        if !dx_px.is_finite() || dx_px.abs() > MAX_BAND_DX_PX {
            return Err(Error::InvalidBandPose);
        }
        if !dz_px.is_finite() || dz_px.abs() > MAX_BAND_DZ_PX {
            return Err(Error::InvalidBandPose);
        }
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let stack_id = stack_of_book(&tx, book_id)?;
        // A turn or stagger widens the pile's footprint, so the row must still
        // take it. Refusing here keeps the room meter honest after a pose.
        let shelf_id: i64 = tx
            .query_row(
                "SELECT shelf_id FROM books WHERE id = ?1",
                [stack_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten()
            .ok_or(Error::StackNotFound { id: stack_id })?;
        let mut grown = stack_shapes(&tx, stack_id)?;
        let mut statement = tx.prepare("SELECT position FROM stack_member WHERE book_id = ?1")?;
        let position: i64 = statement.query_row([book_id], |row| row.get(0))?;
        drop(statement);
        if let Some(band) = grown.get_mut(position as usize) {
            band.yaw_deg = yaw_deg;
            band.dx_px = dx_px;
            band.dz_px = dz_px;
        }
        let width_px = shelf_width(&tx, shelf_id)?;
        ensure_pile_room(&tx, shelf_id, width_px, stack_id, &grown, &[])?;
        tx.execute(
            "UPDATE stack_member SET yaw_deg = ?1, dx_px = ?2, dz_px = ?3 WHERE book_id = ?4",
            params![yaw_deg, dx_px, dz_px, book_id],
        )?;
        tx.commit()?;
        conn.query_row(
            "SELECT book_id, position, yaw_deg, dx_px, dz_px FROM stack_member WHERE book_id = ?1",
            [book_id],
            band_from_row,
        )
        .map_err(Error::from)
    }

    /// Take one band out of its pile; it becomes a standing book again.
    ///
    /// The band kept its `books` row, so lifting it is only deleting its
    /// membership: it is already a spine in the row, in the slot it had. A pile
    /// left with one band is dissolved, because one book lying flat with
    /// nothing under it reads as a book fallen over, not a stack the reader
    /// made.
    pub fn lift_stack_band(&self, book_id: i64) -> Result<()> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let stack_id = stack_of_book(&tx, book_id)?;
        let position: i64 = tx.query_row(
            "SELECT position FROM stack_member WHERE book_id = ?1",
            [book_id],
            |row| row.get(0),
        )?;
        tx.execute("DELETE FROM stack_member WHERE book_id = ?1", [book_id])?;
        let left = member_count(&tx, stack_id)?;
        if left <= 1 {
            tx.execute("DELETE FROM stack_member WHERE stack_id = ?1", [stack_id])?;
        } else {
            // Close the gap the lifted band left; the pile stays bottom-first.
            tx.execute(
                "UPDATE stack_member SET position = position - 1
                 WHERE stack_id = ?1 AND position > ?2",
                params![stack_id, position],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// Keep a pile legal when one of its books is deleted.
///
/// The database would cascade the deleted band's row away, and a pile whose
/// base disappears would take every band with it (they all reference the base).
/// So: if the base is going, the band above it takes over as the base; in every
/// case the positions above the gap close up. A pile left with one band is
/// dissolved, and its book is simply a spine again because it kept its row.
pub(super) fn before_delete(conn: &Connection, book_id: i64) -> Result<()> {
    let Some(stack_id) = stack_of_book_opt(conn, book_id)? else {
        return Ok(());
    };
    let position: i64 = conn.query_row(
        "SELECT position FROM stack_member WHERE book_id = ?1",
        [book_id],
        |row| row.get(0),
    )?;
    if stack_id == book_id {
        let next: Option<i64> = conn
            .query_row(
                "SELECT book_id FROM stack_member WHERE stack_id = ?1 AND position > 0
                 ORDER BY position LIMIT 1",
                [stack_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(next) = next {
            conn.execute(
                "UPDATE stack_member SET stack_id = ?1 WHERE stack_id = ?2",
                params![next, stack_id],
            )?;
            conn.execute("DELETE FROM stack_member WHERE book_id = ?1", [book_id])?;
            conn.execute(
                "UPDATE stack_member SET position = position - 1 WHERE stack_id = ?1",
                [next],
            )?;
            ensure_not_lone(conn, next)?;
            return Ok(());
        }
    }
    conn.execute("DELETE FROM stack_member WHERE book_id = ?1", [book_id])?;
    conn.execute(
        "UPDATE stack_member SET position = position - 1
         WHERE stack_id = ?1 AND position > ?2",
        params![stack_id, position],
    )?;
    ensure_not_lone(conn, stack_id)?;
    Ok(())
}

/// A pile of one band is not a pile: dissolve it so its book stands again.
fn ensure_not_lone(conn: &Connection, stack_id: i64) -> Result<()> {
    if member_count(conn, stack_id)? <= 1 {
        conn.execute("DELETE FROM stack_member WHERE stack_id = ?1", [stack_id])?;
    }
    Ok(())
}

fn load_stacks(conn: &Connection, only: Option<i64>) -> Result<Vec<ShelfStack>> {
    let mut stacks: Vec<ShelfStack> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT m.stack_id, b.shelf_id, m.book_id, m.position, m.yaw_deg, m.dx_px, m.dz_px
         FROM stack_member m JOIN books b ON b.id = m.stack_id
         ORDER BY m.stack_id, m.position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Option<i64>>(1)?,
            StackBand {
                book_id: row.get(2)?,
                position: row.get(3)?,
                yaw_deg: row.get(4)?,
                dx_px: row.get(5)?,
                dz_px: row.get(6)?,
            },
        ))
    })?;
    for row in rows {
        let (stack_id, shelf_id, band) = row?;
        if let Some(only) = only
            && stack_id != only
        {
            continue;
        }
        let Some(shelf_id) = shelf_id else {
            continue;
        };
        if let Some(at) = index.get(&stack_id).copied() {
            stacks[at].bands.push(band);
        } else {
            index.insert(stack_id, stacks.len());
            stacks.push(ShelfStack {
                stack_id,
                shelf_id,
                bands: vec![band],
            });
        }
    }
    Ok(stacks)
}

fn shelf_of_books(conn: &Connection, book_ids: &[i64]) -> Result<i64> {
    let mut shelf: Option<i64> = None;
    for book_id in book_ids {
        let found: Option<i64> = conn
            .query_row(
                "SELECT shelf_id FROM books WHERE id = ?1",
                [book_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let Some(found) = found else {
            return Err(Error::BookNotFound { id: *book_id });
        };
        match shelf {
            Some(shelf) if shelf != found => return Err(Error::StackNeedsOneShelf),
            Some(_) => {}
            None => shelf = Some(found),
        }
    }
    shelf.ok_or(Error::StackTooShort)
}

fn ensure_not_stacked(conn: &Connection, book_ids: &[i64]) -> Result<()> {
    for book_id in book_ids {
        if stack_of_book_opt(conn, *book_id)?.is_some() {
            return Err(Error::AlreadyStacked { book_id: *book_id });
        }
    }
    Ok(())
}

/// Refuse a pile that would paint past the case's head.
///
/// This is the projection's own height (`pile_height_px`), not the sum of the
/// declared thicknesses: a turned band's near corner hangs lower, so a pile
/// that "adds up" to 250 px can still paint past the 264 px cavity. The guard
/// is one place so forming, adding and re-posing a band cannot disagree.
fn ensure_pile_height(bands: &[BandShape]) -> Result<()> {
    let height = pile_height_px(bands);
    if !pile_fits_height(height) {
        return Err(Error::StackTooTall {
            height_px: height.ceil() as i64,
            max_px: STACK_MAX_HEIGHT_PX as i64,
        });
    }
    Ok(())
}

/// Refuse a pile change that would no longer fit the row.
///
/// `grown` is the pile's new set of bands and `joining` the books that stop
/// spending a standing spine. The row is read with those spines taken out, the
/// pile's old footprint removed and its new one put in once, so the refusal and
/// the room meter cannot disagree about what the pile costs.
fn ensure_pile_room(
    conn: &Connection,
    shelf_id: i64,
    width_px: i64,
    stack_id: i64,
    grown: &[BandShape],
    joining: &[i64],
) -> Result<()> {
    ensure_pile_height(grown)?;
    let footprint = pile_footprint_px(grown) as i64;
    let old = super::placement::stack_footprint_px(conn, stack_id)?;
    let mut widths = super::placement::row_widths_excluding(conn, shelf_id, joining)?;
    if let Some(at) = widths.iter().position(|width| *width == old) {
        widths.remove(at);
    }
    let used_without = crate::shelf_room::used_px(widths.iter().copied());
    let needed = needed_px(widths.len() as i64, footprint);
    if used_without + needed > width_px {
        return Err(Error::ShelfFull {
            id: shelf_id,
            needs_px: needed,
            free_px: free_px(width_px, used_without),
        });
    }
    Ok(())
}

/// A pile's footprint must fit where its lifted spines were, counting it once.
///
/// `used` already spends every lifted book's standing spine and gap. Taking
/// those back out leaves the row the pile will join; the pile then spends its
/// footprint plus one gap, exactly as one board item.
fn ensure_stack_room(
    conn: &Connection,
    shelf_id: i64,
    width_px: i64,
    book_ids: &[i64],
) -> Result<()> {
    let shapes = shapes_of(conn, book_ids)?;
    let footprint = pile_footprint_px(&shapes);
    ensure_pile_height(&shapes)?;

    // The pile becomes one row item spending its footprint. Read the row with
    // the lifted spines taken out, so the refusal names what the pile needs and
    // what the rest of the row leaves free — the same arithmetic the room
    // report uses once the pile exists.
    let widths_without = super::placement::row_widths_excluding(conn, shelf_id, book_ids)?;
    let used_without = crate::shelf_room::used_px(widths_without.iter().copied());
    let needed = needed_px(widths_without.len() as i64, footprint as i64);
    if used_without + needed > width_px {
        return Err(Error::ShelfFull {
            id: shelf_id,
            needs_px: needed,
            free_px: free_px(width_px, used_without),
        });
    }
    Ok(())
}

/// The physical bands one pile's books make, bottom-first.
fn shapes_of(conn: &Connection, book_ids: &[i64]) -> Result<Vec<BandShape>> {
    book_ids
        .iter()
        .enumerate()
        .map(|(position, book_id)| {
            let (hash, title, authors): (String, String, String) = conn.query_row(
                "SELECT content_hash, title, authors FROM books WHERE id = ?1",
                [book_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
            let seed = spine_identity_seed(&hash, &title, &authors);
            let length_px = band_length_px(seed);
            Ok(BandShape {
                length_px,
                depth_px: band_depth_px(length_px),
                thickness_px: band_thickness_px(seed),
                yaw_deg: default_yaw_deg(position),
                dx_px: default_dx_px(position),
                dz_px: default_dz_px(position),
            })
        })
        .collect()
}

/// A pile's bands in physical terms, from its stored rows.
fn stack_shapes(conn: &Connection, stack_id: i64) -> Result<Vec<BandShape>> {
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
    let mut shapes = Vec::new();
    for row in rows {
        let (hash, title, authors, yaw_deg, dx_px, dz_px) = row?;
        let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
        let seed = spine_identity_seed(&hash, &title, &authors);
        let length_px = band_length_px(seed);
        shapes.push(BandShape {
            length_px,
            depth_px: band_depth_px(length_px),
            thickness_px: band_thickness_px(seed),
            yaw_deg,
            dx_px,
            dz_px,
        });
    }
    Ok(shapes)
}

/// One standing book as a band at `position`, before it is stored.
fn shape_of_book(conn: &Connection, book_id: i64, position: usize) -> Result<BandShape> {
    let (hash, title, authors): (String, String, String) = conn.query_row(
        "SELECT content_hash, title, authors FROM books WHERE id = ?1",
        [book_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
    let seed = spine_identity_seed(&hash, &title, &authors);
    let length_px = band_length_px(seed);
    Ok(BandShape {
        length_px,
        depth_px: band_depth_px(length_px),
        thickness_px: band_thickness_px(seed),
        yaw_deg: default_yaw_deg(position),
        dx_px: default_dx_px(position),
        dz_px: default_dz_px(position),
    })
}

fn insert_member(
    conn: &Connection,
    book_id: i64,
    stack_id: i64,
    position: i64,
    shape: &BandShape,
) -> Result<()> {
    conn.execute(
        "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            book_id,
            stack_id,
            position,
            shape.yaw_deg,
            shape.dx_px,
            shape.dz_px
        ],
    )?;
    Ok(())
}

/// A pile's books, bottom-first.
fn ordered_band_ids(conn: &Connection, stack_id: i64) -> Result<Vec<i64>> {
    let mut statement =
        conn.prepare("SELECT book_id FROM stack_member WHERE stack_id = ?1 ORDER BY position")?;
    let ids = statement
        .query_map([stack_id], |row| row.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(ids)
}

fn stack_of_book_opt(conn: &Connection, book_id: i64) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT stack_id FROM stack_member WHERE book_id = ?1",
        [book_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(Error::from)
}

fn stack_of_book(conn: &Connection, book_id: i64) -> Result<i64> {
    stack_of_book_opt(conn, book_id)?.ok_or(Error::StackNotFound { id: book_id })
}

fn member_count(conn: &Connection, stack_id: i64) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM stack_member WHERE stack_id = ?1",
        [stack_id],
        |row| row.get(0),
    )
    .map_err(Error::from)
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

fn band_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StackBand> {
    Ok(StackBand {
        book_id: row.get(0)?,
        position: row.get(1)?,
        yaw_deg: row.get(2)?,
        dx_px: row.get(3)?,
        dz_px: row.get(4)?,
    })
}
