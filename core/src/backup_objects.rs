//! Shelf objects in the backup archive.
//!
//! An object is exported by shelf ordinal and by the content hash of the book
//! it overlaps, never by a row id, so an archive restores into a different
//! catalogue. This module is a child of `backup.rs` so it can reuse the
//! manifest types and keeps the archive module under its size budget.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::error::Result;
use crate::models::{ShelfObjectDepth, ShelfObjectKind};

/// One object standing on a shelf, as the archive carries it.
///
/// `book` is the content hash of the book it overlaps, never a row id, so an
/// archive restores into a different catalogue. A `board` object has no book.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestShelfObject {
    pub(crate) shelf_ordinal: i64,
    pub(crate) kind: ShelfObjectKind,
    pub(crate) depth: ShelfObjectDepth,
    #[serde(default)]
    pub(crate) book: Option<String>,
    /// The book a **board** object stands after, by content hash.
    #[serde(default)]
    pub(crate) after: Option<String>,
    #[serde(default)]
    pub(crate) x: i64,
}

/// The archive's objects, in creation order.
pub(super) fn build(conn: &Connection) -> Result<Vec<ManifestShelfObject>> {
    let mut objects = Vec::new();
    let mut statement = conn.prepare(
        "SELECT s.ordinal, o.kind, o.depth, b.content_hash, o.x, a.content_hash
         FROM shelf_object o
         JOIN shelves s ON s.id = o.shelf_id
         LEFT JOIN books b ON b.id = o.book_id
         LEFT JOIN books a ON a.id = o.after_book_id
         ORDER BY o.id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(ManifestShelfObject {
            shelf_ordinal: row.get(0)?,
            kind: row.get(1)?,
            depth: row.get(2)?,
            book: row.get(3)?,
            x: row.get(4)?,
            after: row.get(5)?,
        })
    })?;
    for row in rows {
        objects.push(row?);
    }
    Ok(objects)
}

/// Refuse an object that points at nothing the archive carries, or two objects
/// claiming the same book and depth.
pub(super) fn validate(
    objects: &[ManifestShelfObject],
    ordinals: &std::collections::HashSet<i64>,
    hashes: &std::collections::HashSet<String>,
) -> Result<()> {
    let mut anchors = std::collections::HashSet::new();
    for object in objects {
        if !ordinals.contains(&object.shelf_ordinal) {
            return Err(corrupt("a shelf object points at a missing shelf"));
        }
        match (object.depth.is_anchored(), &object.book) {
            (false, None) => {
                if object
                    .after
                    .as_ref()
                    .is_some_and(|hash| !hashes.contains(hash))
                {
                    return Err(corrupt(
                        "a board object stands after a book the archive lacks",
                    ));
                }
            }
            (true, Some(hash)) if hashes.contains(hash) => {
                if object.after.is_some() {
                    return Err(corrupt(
                        "an anchored object cannot stand after another book",
                    ));
                }
                if !anchors.insert((object.shelf_ordinal, hash.clone(), object.depth)) {
                    return Err(corrupt("two objects share one book and depth"));
                }
            }
            _ => {
                return Err(corrupt("a shelf object has the wrong anchor for its depth"));
            }
        }
    }
    Ok(())
}

fn corrupt(message: &str) -> crate::error::Error {
    crate::error::Error::ArchiveCorrupt {
        message: message.to_owned(),
    }
}

/// The unix timestamp the archive stamps on a restored row.
fn unix_timestamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Restore the archive's shelf objects.
///
/// An object is placed by shelf ordinal and book content hash, so it lands on
/// the shelf and book it describes in this catalogue. In merge mode an object
/// already standing at the same shelf, book and depth is left alone
/// (`keep_existing`), because the local arrangement wins. A missing shelf or
/// book skips the object: the shelf is still correct without it.
pub(super) fn install(
    tx: &Transaction<'_>,
    objects: &[ManifestShelfObject],
    keep_existing: bool,
) -> Result<()> {
    let mut shelves: HashMap<i64, i64> = HashMap::new();
    for row in tx
        .prepare("SELECT ordinal, id FROM shelves")?
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?
    {
        let (ordinal, id) = row?;
        shelves.insert(ordinal, id);
    }
    let mut books: HashMap<String, i64> = HashMap::new();
    for row in tx
        .prepare("SELECT content_hash, id FROM books")?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?
    {
        let (hash, id) = row?;
        books.insert(hash, id);
    }
    for object in objects {
        let Some(shelf_id) = shelves.get(&object.shelf_ordinal).copied() else {
            continue;
        };
        let book_id = match &object.book {
            Some(hash) => match books.get(hash).copied() {
                Some(id) => Some(id),
                None => continue,
            },
            None => None,
        };
        if keep_existing {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT id FROM shelf_object
                     WHERE shelf_id = ?1 AND book_id IS ?2 AND depth = ?3",
                    params![shelf_id, book_id, object.depth],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                continue;
            }
        }
        let after_book_id = match &object.after {
            Some(hash) => match books.get(hash).copied() {
                Some(id) => Some(id),
                None => continue,
            },
            None => None,
        };
        tx.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, after_book_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                shelf_id,
                object.kind,
                object.depth,
                book_id,
                object.x.max(0),
                after_book_id,
                unix_timestamp()
            ],
        )?;
    }
    Ok(())
}
