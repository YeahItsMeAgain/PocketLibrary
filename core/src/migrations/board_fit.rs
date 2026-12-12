//! Schema 21: fit every shelf to the drawn board.
//!
//! Shelves created before the drawn board settled were stored at the
//! prototype's 640 px floor plan, and automatic placement packed them to
//! that width — roughly twice what the phone's case paints. The row's tail
//! then ran over the shelf's right edge: covered by the pilaster, clipped
//! by the cavity, and unreachable by touch. Automatic placement now caps
//! itself at the drawn board ([`crate::shelf_room::DEFAULT_SHELF_WIDTH_PX`]);
//! this migration repairs the shelves already packed past it.
//!
//! A shelf whose row spends more than the board is split where it stands:
//! the row is walked in order, in row items (a pile is one item, board
//! objects spend their width after their anchor), and each chunk that no
//! longer fits moves onto a new shelf inserted immediately after, so the
//! wall's book order is preserved exactly. A pile is never split across
//! shelves; objects anchored to a moved book follow it; a board object
//! follows its `after_book_id` anchor (unless its book-plus-objects unit
//! alone is wider than the board, where the split falls between them and
//! the stranded anchor is nulled). A shelf already fitting keeps its
//! books and has an overwide budget capped to the board.
//!
//! Re-running is a no-op: after one pass every row fits the board, so the
//! second pass only re-caps widths it already capped.
//!
//! This module lives apart from `migrations.rs` for the same reason the
//! object and stack batches do: that file is immovable history plus the
//! step function, and this is new logic with its own tests.

use std::collections::HashMap;

use rusqlite::{Connection, Transaction, params};

use crate::error::Result;
#[cfg(test)]
use crate::models::object_size_px;
use crate::models::{ShelfObjectKind, object_scaled_size_px};
use crate::shelf_room::{DEFAULT_SHELF_WIDTH_PX, SPINE_GAP_PX, used_px};
use crate::spine_width::{spine_identity_seed, spine_width_px};

/// One item of a shelf row, in the order the wall draws it, carrying the
/// width it spends (book ids and object ids are separate tables, so a
/// shared width map keyed by both would collide).
enum RowItem {
    /// A standing spine, or a whole pile at its base book's place. `anchor`
    /// is the book a board object names (`after_book_id`); `book_ids` are
    /// every book that must move together (a pile's members, base first).
    Books {
        anchor: i64,
        book_ids: Vec<i64>,
        width_px: i64,
    },
    /// A board object spending its declared width in the row.
    BoardObject { object_id: i64, width_px: i64 },
}

impl RowItem {
    fn width_px(&self) -> i64 {
        match self {
            RowItem::Books { width_px, .. } => *width_px,
            RowItem::BoardObject { width_px, .. } => *width_px,
        }
    }

    fn anchor(&self) -> Option<i64> {
        match self {
            RowItem::Books { anchor, .. } => Some(*anchor),
            RowItem::BoardObject { .. } => None,
        }
    }
}

/// Split (or cap) every shelf so its row fits the drawn board. See the
/// module docs for the exact rules; the wall order never changes.
pub(crate) fn fit_shelves_to_drawn_board(tx: &Transaction<'_>) -> Result<()> {
    let shelves: Vec<(i64, i64)> = {
        let mut statement = tx.prepare("SELECT id, ordinal FROM shelves ORDER BY ordinal")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut shelves = Vec::new();
        for row in rows {
            shelves.push(row?);
        }
        shelves
    };

    // The wall order after the repair: each shelf, then the shelves its tail
    // split onto. Ordinals are renumbered from it at the end, through a
    // temporary range parked above every live ordinal (the dynamic max+1
    // parking the service uses), so neither phase can collide with a value
    // still in use.
    let mut wall_order: Vec<i64> = Vec::new();
    let mut temporary_ordinal: i64 = tx.query_row(
        "SELECT COALESCE(MAX(ordinal), -1) + 1 FROM shelves",
        [],
        |row| row.get(0),
    )?;

    for (shelf_id, _ordinal) in &shelves {
        let width_px: i64 = tx.query_row(
            "SELECT width_px FROM shelves WHERE id = ?1",
            [*shelf_id],
            |row| row.get(0),
        )?;
        let items = row_items(tx, *shelf_id)?;
        let chunks = chunk_items(&items);
        wall_order.push(*shelf_id);

        for (index, chunk) in chunks.iter().enumerate() {
            let chunk_used = used_px(chunk.iter().map(|item| item.width_px()));
            // Never narrower than the books it holds, never wider than the
            // drawn board unless a single item already is.
            let new_width = chunk_used.max(width_px.min(DEFAULT_SHELF_WIDTH_PX));
            if index == 0 {
                tx.execute(
                    "UPDATE shelves SET width_px = ?1 WHERE id = ?2",
                    params![new_width, shelf_id],
                )?;
            } else {
                temporary_ordinal += 1;
                tx.execute(
                    "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
                    params![temporary_ordinal, new_width],
                )?;
                let new_shelf = tx.last_insert_rowid();
                wall_order.push(new_shelf);
                move_chunk(tx, chunk, new_shelf)?;
            }
        }
    }

    // A board object separated from its anchor only by the oversize-unit
    // fallback (its book-plus-objects unit alone wider than the board)
    // keeps no honest anchor on its new shelf; null it, which the wall
    // reads as "after the whole row" — the same state a deleted anchor
    // leaves behind (`ON DELETE SET NULL`).
    tx.execute(
        "UPDATE shelf_object SET after_book_id = NULL
         WHERE depth = 'board' AND after_book_id IS NOT NULL
           AND EXISTS (
             SELECT 1 FROM books b
             WHERE b.id = shelf_object.after_book_id
               AND b.shelf_id != shelf_object.shelf_id
           )",
        [],
    )?;

    let park_base: i64 = tx.query_row(
        "SELECT COALESCE(MAX(ordinal), -1) + 1 FROM shelves",
        [],
        |row| row.get(0),
    )?;
    for (index, shelf_id) in wall_order.iter().enumerate() {
        tx.execute(
            "UPDATE shelves SET ordinal = ?1 WHERE id = ?2",
            params![park_base + index as i64, shelf_id],
        )?;
    }
    for (index, shelf_id) in wall_order.iter().enumerate() {
        tx.execute(
            "UPDATE shelves SET ordinal = ?1 WHERE id = ?2",
            params![index as i64, shelf_id],
        )?;
    }
    Ok(())
}

/// The row of one shelf in draw order, each item carrying its spent width.
fn row_items(conn: &Connection, shelf_id: i64) -> Result<Vec<RowItem>> {
    let books: Vec<(i64, String, String, Vec<String>)> = {
        let mut statement = conn.prepare(
            "SELECT id, content_hash, title, authors FROM books
             WHERE shelf_id = ?1 ORDER BY slot_index, title COLLATE NOCASE, id",
        )?;
        let rows = statement.query_map([shelf_id], |row| {
            let authors: String = row.get(3)?;
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                serde_json::from_str(&authors).unwrap_or_default(),
            ))
        })?;
        let mut books = Vec::new();
        for row in rows {
            books.push(row?);
        }
        books
    };

    let base_of: HashMap<i64, i64> = {
        let mut statement = conn.prepare(
            "SELECT m.book_id, m.stack_id FROM stack_member m
             JOIN books b ON b.id = m.book_id WHERE b.shelf_id = ?1",
        )?;
        let rows = statement.query_map([shelf_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (book_id, stack_id) = row?;
            map.insert(book_id, stack_id);
        }
        map
    };

    let mut items: Vec<RowItem> = Vec::new();
    for (book_id, hash, title, authors) in &books {
        match base_of.get(book_id) {
            // A band above the base rides with the pile item below.
            Some(stack_id) if *stack_id != *book_id => continue,
            Some(stack_id) => {
                let (member_ids, footprint) = pile_item(conn, *stack_id)?;
                items.push(RowItem::Books {
                    anchor: *book_id,
                    book_ids: member_ids,
                    width_px: footprint,
                });
            }
            None => {
                items.push(RowItem::Books {
                    anchor: *book_id,
                    book_ids: vec![*book_id],
                    width_px: spine_width_px(hash, title, authors),
                });
            }
        }
    }

    // Board objects spend their width after their anchor (or at the row's
    // end when they name none, the pre-19 meaning). Same-anchor objects
    // keep creation order behind the books they follow.
    let board_objects: Vec<(i64, ShelfObjectKind, Option<i64>, i64)> = {
        let mut statement = conn.prepare(
            "SELECT id, kind, after_book_id, scale_pct FROM shelf_object
             WHERE shelf_id = ?1 AND depth = 'board' ORDER BY id",
        )?;
        let rows = statement.query_map([shelf_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, ShelfObjectKind>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        let mut objects = Vec::new();
        for row in rows {
            objects.push(row?);
        }
        objects
    };
    let mut inserted_after: HashMap<i64, usize> = HashMap::new();
    for (object_id, kind, after_book_id, scale_pct) in board_objects {
        let item = RowItem::BoardObject {
            object_id,
            width_px: object_scaled_size_px(kind, scale_pct).width,
        };
        match after_book_id.and_then(|anchor| {
            items
                .iter()
                .rposition(|existing| existing.anchor() == Some(anchor))
        }) {
            Some(position) => {
                let extra = inserted_after
                    .entry(after_book_id.unwrap_or_default())
                    .or_insert(0);
                let at = position + 1 + *extra;
                *extra += 1;
                items.insert(at, item);
            }
            None => items.push(item),
        }
    }

    Ok(items)
}

/// One pile as the row spends it: its member book ids (bottom first, base
/// included) and its footprint width, by the same arithmetic the service
/// uses (`stack_footprint_px` in `service/placement.rs`).
fn pile_item(conn: &Connection, stack_id: i64) -> Result<(Vec<i64>, i64)> {
    let mut statement = conn.prepare(
        "SELECT m.book_id, b.content_hash, b.title, b.authors, m.yaw_deg, m.dx_px, m.dz_px
         FROM stack_member m JOIN books b ON b.id = m.book_id
         WHERE m.stack_id = ?1 ORDER BY m.position",
    )?;
    let rows = statement.query_map([stack_id], |row| {
        let authors: String = row.get(3)?;
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            serde_json::from_str::<Vec<String>>(&authors).unwrap_or_default(),
            row.get::<_, f64>(4)?,
            row.get::<_, f64>(5)?,
            row.get::<_, f64>(6)?,
        ))
    })?;
    let mut member_ids = Vec::new();
    let mut bands = Vec::new();
    for row in rows {
        let (book_id, hash, title, authors, yaw_deg, dx_px, dz_px) = row?;
        member_ids.push(book_id);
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
    let footprint = if bands.is_empty() {
        0
    } else {
        crate::stack_pose::pile_footprint_px(&bands) as i64
    };
    Ok((member_ids, footprint))
}

/// Greedily chunk the row into board-sized runs, preserving order. A book
/// and the board objects standing after it chunk together: splitting
/// between them would strand an object on a shelf whose row no longer
/// holds its anchor. A unit wider than the board falls back to splitting
/// between its items (there is nowhere else for it to go), so chunking
/// always terminates.
fn chunk_items(items: &[RowItem]) -> Vec<Vec<&RowItem>> {
    let mut units: Vec<Vec<&RowItem>> = Vec::new();
    for item in items {
        match item {
            RowItem::Books { .. } => units.push(vec![item]),
            RowItem::BoardObject { .. } => match units.last_mut() {
                Some(last) => last.push(item),
                None => units.push(vec![item]),
            },
        }
    }
    let mut packable: Vec<Vec<&RowItem>> = Vec::new();
    for unit in units {
        if used_px(unit.iter().map(|item| item.width_px())) > DEFAULT_SHELF_WIDTH_PX {
            packable.extend(unit.into_iter().map(|item| vec![item]));
        } else {
            packable.push(unit);
        }
    }

    let mut chunks: Vec<Vec<&RowItem>> = Vec::new();
    let mut current: Vec<&RowItem> = Vec::new();
    let mut current_used: i64 = 0;
    for unit in packable {
        let unit_used = used_px(unit.iter().map(|item| item.width_px()));
        let needed = if current.is_empty() {
            unit_used
        } else {
            current_used + SPINE_GAP_PX + unit_used
        };
        if !current.is_empty() && needed > DEFAULT_SHELF_WIDTH_PX {
            chunks.push(std::mem::take(&mut current));
            current_used = unit_used;
        } else {
            current_used = needed;
        }
        current.extend(unit);
    }
    if !current.is_empty() || chunks.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Move one chunk's books (piles whole) and objects onto `new_shelf`,
/// assigning contiguous slots in row order. A pile's bands take sequential
/// slots after their base here, unlike `form_stack`, which keeps each
/// band's original slot so a lifted band returns where it stood: this is a
/// one-time row rebuild, the pile renders at its base's slot either way,
/// and only uniqueness is owed.
fn move_chunk(tx: &Transaction<'_>, chunk: &[&RowItem], new_shelf: i64) -> Result<()> {
    let mut slot = 0i64;
    for item in chunk {
        match item {
            RowItem::Books { book_ids, .. } => {
                for book_id in book_ids {
                    tx.execute(
                        "UPDATE books SET shelf_id = ?1, slot_index = ?2 WHERE id = ?3",
                        params![new_shelf, slot, book_id],
                    )?;
                    slot += 1;
                    // An object anchored to a moved book describes it on its
                    // shelf; it follows the book, depth and all.
                    tx.execute(
                        "UPDATE shelf_object SET shelf_id = ?1
                         WHERE book_id = ?2 AND depth != 'board'",
                        params![new_shelf, book_id],
                    )?;
                }
            }
            RowItem::BoardObject { object_id, .. } => {
                tx.execute(
                    "UPDATE shelf_object SET shelf_id = ?1 WHERE id = ?2",
                    params![new_shelf, object_id],
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::migrate;
    use super::*;
    use rusqlite::Connection;

    fn add_shelf(conn: &Connection, ordinal: i64, width_px: i64) -> i64 {
        conn.execute(
            "INSERT INTO shelves (ordinal, width_px) VALUES (?1, ?2)",
            params![ordinal, width_px],
        )
        .expect("insert shelf");
        conn.last_insert_rowid()
    }

    fn add_book(conn: &Connection, hash: &str, shelf_id: i64, slot: i64) -> i64 {
        conn.execute(
            "INSERT INTO books (content_hash, path, format, title, authors, added_at, shelf_id, slot_index)
             VALUES (?1, ?2, 'epub', ?3, '[]', 1, ?4, ?5)",
            params![hash, format!("/books/{hash}.epub"), hash, shelf_id, slot],
        )
        .expect("insert book");
        conn.last_insert_rowid()
    }

    fn shelf_of(conn: &Connection, book_id: i64) -> i64 {
        conn.query_row(
            "SELECT shelf_id FROM books WHERE id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .expect("shelf of book")
    }

    fn books_on(conn: &Connection, shelf_id: i64) -> Vec<i64> {
        let mut statement = conn
            .prepare("SELECT id FROM books WHERE shelf_id = ?1 ORDER BY slot_index, id")
            .expect("prepare");
        let rows = statement
            .query_map([shelf_id], |row| row.get(0))
            .expect("query");
        rows.map(|row| row.expect("book id")).collect()
    }

    #[test]
    fn a_fresh_library_opens_with_a_board_width_shelf() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        migrate(&mut conn).expect("migrate to the current version");
        let width_px: i64 = conn
            .query_row(
                "SELECT width_px FROM shelves WHERE ordinal = 0",
                [],
                |row| row.get(0),
            )
            .expect("the one shelf");
        assert_eq!(width_px, DEFAULT_SHELF_WIDTH_PX);
    }

    #[test]
    fn an_overwide_shelf_splits_in_order_and_its_objects_follow() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        migrate(&mut conn).expect("migrate to the current version");

        // Shelf 1 starts overwide at the old floor plan with twelve books;
        // books 2 and 3 lie in one pile (base = book index 1).
        conn.execute("UPDATE shelves SET width_px = 640 WHERE ordinal = 0", [])
            .expect("widen the fresh shelf");
        let first_shelf: i64 = conn
            .query_row("SELECT id FROM shelves WHERE ordinal = 0", [], |row| {
                row.get(0)
            })
            .expect("first shelf id");
        let mut book_ids = Vec::new();
        for index in 0..12 {
            book_ids.push(add_book(
                &conn,
                &format!("board-fit-{index}"),
                first_shelf,
                index,
            ));
        }
        // The pile stands mid-row, where the first chunk fills up: six
        // spines plus a pile footprint cannot spend the board, so the pile
        // must land whole at the head of a later chunk, never straddling
        // the break.
        conn.execute(
            "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
             VALUES (?1, ?2, 0, 0, 0, 0), (?3, ?2, 1, 5, 2, 3)",
            params![book_ids[6], book_ids[6], book_ids[7]],
        )
        .expect("form the pile");
        // A board object mid-row, after book 4: it chunks with its anchor.
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, after_book_id, created_at)
             VALUES (?1, 'candle', 'board', NULL, 0, ?2, 1)",
            params![first_shelf, book_ids[3]],
        )
        .expect("mid-row board object");
        let mid_object: i64 = conn.last_insert_rowid();
        // A board object after the last book, and a front object on it: both
        // must follow that book to the shelf its tail lands on.
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, after_book_id, created_at)
             VALUES (?1, 'plant', 'board', NULL, 0, ?2, 1)",
            params![first_shelf, book_ids[11]],
        )
        .expect("board object");
        let board_object: i64 = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (?1, 'candle', 'front', ?2, 0, 1)",
            params![first_shelf, book_ids[11]],
        )
        .expect("front object");
        let front_object: i64 = conn.last_insert_rowid();

        // A second, modest shelf at the old width caps without moving, and
        // an empty third shelf caps too.
        let second_shelf = add_shelf(&conn, 1, 640);
        let second_book = add_book(&conn, "board-fit-second", second_shelf, 0);
        let third_shelf = add_shelf(&conn, 2, 640);

        let tx = conn.transaction().expect("begin");
        fit_shelves_to_drawn_board(&tx).expect("fit shelves");
        tx.commit().expect("commit");

        // The wall order survives: shelf 1's books, then the split shelf's,
        // then the untouched shelves', each shelf's books a prefix/suffix
        // run in the original order.
        let shelves: Vec<(i64, i64, i64)> = {
            let mut statement = conn
                .prepare("SELECT id, ordinal, width_px FROM shelves ORDER BY ordinal")
                .expect("prepare shelves");
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .expect("query shelves");
            rows.map(|row| row.expect("shelf row")).collect()
        };
        assert_eq!(
            shelves
                .iter()
                .map(|(_, ordinal, _)| *ordinal)
                .collect::<Vec<_>>(),
            (0..shelves.len() as i64).collect::<Vec<_>>(),
            "ordinals are contiguous after the split"
        );
        assert!(
            shelves.len() > 3,
            "the overwide shelf split onto at least one new shelf"
        );
        let split_shelf = shelf_of(&conn, book_ids[11]);
        assert_eq!(shelf_of(&conn, book_ids[0]), first_shelf);
        assert_ne!(split_shelf, first_shelf, "the tail moved off shelf one");
        // The pile was never split, and it did not straddle the first chunk
        // break: base and band share the shelf they landed on together.
        assert_eq!(shelf_of(&conn, book_ids[6]), shelf_of(&conn, book_ids[7]));
        assert_ne!(
            shelf_of(&conn, book_ids[6]),
            first_shelf,
            "the mid-row pile starts a later chunk whole"
        );
        // The mid-row board object stayed with the book it stands after.
        let mid_shelf: i64 = conn
            .query_row(
                "SELECT shelf_id FROM shelf_object WHERE id = ?1",
                [mid_object],
                |row| row.get(0),
            )
            .expect("mid object shelf");
        assert_eq!(mid_shelf, shelf_of(&conn, book_ids[3]));
        // Every book is still shelved exactly once, in order.
        let mut wall_books = Vec::new();
        for (shelf_id, _, width_px) in &shelves {
            assert!(
                *width_px <= DEFAULT_SHELF_WIDTH_PX,
                "no shelf is stored wider than the drawn board"
            );
            wall_books.extend(books_on(&conn, *shelf_id));
        }
        assert_eq!(wall_books.len(), 13);
        assert_eq!(wall_books[12], second_book);
        // The whole wall order survives the split, book for book.
        let mut expected_order = book_ids.clone();
        expected_order.push(second_book);
        assert_eq!(wall_books, expected_order);
        // And no shelf's row spends past the drawn board, recomputed from
        // the stored rows by the same arithmetic the fit used.
        for (shelf_id, _, _) in &shelves {
            let items = row_items(&conn, *shelf_id).expect("row items after fit");
            let used = used_px(items.iter().map(|item| item.width_px()));
            assert!(
                used <= DEFAULT_SHELF_WIDTH_PX,
                "shelf {shelf_id} spends {used} px after the fit"
            );
        }
        // Objects followed the last book onto the split shelf.
        for object_id in [board_object, front_object] {
            let object_shelf: i64 = conn
                .query_row(
                    "SELECT shelf_id FROM shelf_object WHERE id = ?1",
                    [object_id],
                    |row| row.get(0),
                )
                .expect("object shelf");
            assert_eq!(object_shelf, split_shelf);
        }
        // The modest and empty shelves kept their books and stand after
        // everything the first shelf split onto.
        assert_eq!(shelf_of(&conn, second_book), second_shelf);
        assert!(books_on(&conn, third_shelf).is_empty());
        assert_eq!(shelves[shelves.len() - 2].0, second_shelf);
        assert_eq!(shelves[shelves.len() - 1].0, third_shelf);

        // Running the fit again changes nothing.
        let shelf_count = shelves.len();
        let tx = conn.transaction().expect("begin again");
        fit_shelves_to_drawn_board(&tx).expect("fit again");
        tx.commit().expect("commit again");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM shelves", [], |row| row.get(0))
            .expect("shelf count");
        assert_eq!(count as usize, shelf_count);
    }

    #[test]
    fn an_oversize_unit_nulls_the_stranded_board_anchor() {
        // A turned, staggered pile plus a skull is wider than the board
        // alone, so the book-plus-objects unit cannot chunk together: the
        // split falls between pile and skull, and the skull's anchor —
        // now on another shelf — is nulled rather than left pointing
        // across shelves.
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        migrate(&mut conn).expect("migrate to the current version");
        conn.execute("UPDATE shelves SET width_px = 640 WHERE ordinal = 0", [])
            .expect("widen the fresh shelf");
        let shelf: i64 = conn
            .query_row("SELECT id FROM shelves WHERE ordinal = 0", [], |row| {
                row.get(0)
            })
            .expect("first shelf id");

        // The three longest bands the fixture hashes can offer, so the
        // pile's footprint is as wide as this test can make it.
        let mut candidates: Vec<(String, f64)> = (0..60)
            .map(|index| {
                let hash = format!("board-fit-unit-{index}");
                let seed = spine_identity_seed(&hash, &hash, &[]);
                (hash, crate::stack_pose::band_length_px(seed))
            })
            .collect();
        candidates.sort_by(|left, right| right.1.total_cmp(&left.1));
        let mut book_ids = Vec::new();
        for (slot, (hash, _)) in candidates.iter().take(3).enumerate() {
            book_ids.push(add_book(&conn, hash, shelf, slot as i64));
        }
        for (position, book_id) in book_ids.iter().enumerate() {
            conn.execute(
                "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
                 VALUES (?1, ?2, ?3, 45, ?4, 0)",
                params![
                    book_id,
                    book_ids[0],
                    position as i64,
                    (position * 40) as i64
                ],
            )
            .expect("pile band");
        }
        let (_, footprint) = pile_item(&conn, book_ids[0]).expect("pile footprint");
        let skull_width = object_size_px(ShelfObjectKind::Skull).width;
        assert!(
            footprint + SPINE_GAP_PX + skull_width > DEFAULT_SHELF_WIDTH_PX,
            "precondition: pile ({footprint}) + skull ({skull_width}) unit exceeds the board"
        );
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, after_book_id, created_at)
             VALUES (?1, 'skull', 'board', NULL, 0, ?2, 1)",
            params![shelf, book_ids[0]],
        )
        .expect("skull after the pile base");
        let skull: i64 = conn.last_insert_rowid();

        let tx = conn.transaction().expect("begin");
        fit_shelves_to_drawn_board(&tx).expect("fit shelves");
        tx.commit().expect("commit");

        // The pile stayed together on the first shelf; the skull landed on
        // the next with its anchor nulled.
        for book_id in &book_ids {
            assert_eq!(shelf_of(&conn, *book_id), shelf);
        }
        let (skull_shelf, anchor): (i64, Option<i64>) = conn
            .query_row(
                "SELECT shelf_id, after_book_id FROM shelf_object WHERE id = ?1",
                [skull],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("skull row");
        assert_ne!(skull_shelf, shelf);
        assert_eq!(anchor, None, "a cross-shelf anchor is nulled, not stranded");
    }
}
