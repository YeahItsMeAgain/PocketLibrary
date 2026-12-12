//! Shelf objects in the backup archive.
//!
//! An object is exported by shelf ordinal and by the content hash of the book
//! it overlaps, never by a row id, so an archive restores into a different
//! catalogue. This module is a child of `backup.rs` so it can reuse the
//! manifest types and keeps the archive module under its size budget.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::error::Result;
use crate::models::{ShelfObjectDepth, ShelfObjectKind, ShelfPhotoFinish, ShelfPrintVariant};

fn default_mat() -> bool {
    true
}

fn default_crop() -> i64 {
    100
}

fn default_pan() -> i64 {
    50
}

fn default_scale() -> i64 {
    100
}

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
    /// The cat print / framed-photo dressing (schema 20). Archives written
    /// before it restore with the defaults an upgraded row would take.
    #[serde(default)]
    pub(crate) print_variant: ShelfPrintVariant,
    #[serde(default)]
    pub(crate) finish: ShelfPhotoFinish,
    #[serde(default = "default_mat")]
    pub(crate) mat: bool,
    #[serde(default = "default_crop")]
    pub(crate) crop_zoom: i64,
    #[serde(default = "default_pan")]
    pub(crate) pan_x: i64,
    #[serde(default = "default_pan")]
    pub(crate) pan_y: i64,
    #[serde(default)]
    pub(crate) image_data_url: Option<String>,
    /// The reader-set scale percent (schema 22). Archives written before
    /// it restore at the default 100.
    #[serde(default = "default_scale")]
    pub(crate) scale_pct: i64,
}

/// The archive's objects, in creation order.
pub(super) fn build(conn: &Connection) -> Result<Vec<ManifestShelfObject>> {
    let mut objects = Vec::new();
    let mut statement = conn.prepare(
        "SELECT s.ordinal, o.kind, o.depth, b.content_hash, o.x, a.content_hash,
                o.print_variant, o.finish, o.mat, o.crop_zoom, o.pan_x, o.pan_y,
                o.image_data_url, o.scale_pct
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
            print_variant: row.get(6)?,
            finish: row.get(7)?,
            mat: row.get::<_, i64>(8)? != 0,
            crop_zoom: row.get(9)?,
            pan_x: row.get(10)?,
            pan_y: row.get(11)?,
            image_data_url: row.get(12)?,
            scale_pct: row.get(13)?,
        })
    })?;
    for row in rows {
        objects.push(row?);
    }
    Ok(objects)
}

/// Refuse an object that points at nothing the archive carries, or two objects
/// claiming the same book and depth — except `top`, where a pile may carry
/// many objects on one anchor and every one of them travels.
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
        if object.kind == ShelfObjectKind::Photo
            && !object
                .image_data_url
                .as_deref()
                .is_some_and(|url| !url.is_empty() && url.len() <= 600_000)
        {
            return Err(corrupt("a framed photo in the archive carries no picture"));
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
                if object.depth != ShelfObjectDepth::Top
                    && !anchors.insert((object.shelf_ordinal, hash.clone(), object.depth))
                {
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
/// (`keep_existing`), because the local arrangement wins — except `top`,
/// where a pile carries many objects on one anchor, so only an identical
/// top (same kind, seat and scale) is left alone. A missing shelf or book
/// skips the object: the shelf is still correct without it.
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
            // A repeated merge must not duplicate a top object the pile
            // already carries identically; distinct tops all land.
            let exists: Option<i64> = if object.depth == ShelfObjectDepth::Top {
                tx.query_row(
                    "SELECT id FROM shelf_object
                     WHERE shelf_id = ?1 AND book_id IS ?2 AND depth = ?3
                       AND kind = ?4 AND x = ?5 AND scale_pct = ?6",
                    params![
                        shelf_id,
                        book_id,
                        object.depth,
                        object.kind,
                        object.x.max(0),
                        object.scale_pct.clamp(40, 200)
                    ],
                    |row| row.get(0),
                )
                .optional()?
            } else {
                tx.query_row(
                    "SELECT id FROM shelf_object
                     WHERE shelf_id = ?1 AND book_id IS ?2 AND depth = ?3",
                    params![shelf_id, book_id, object.depth],
                    |row| row.get(0),
                )
                .optional()?
            };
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
                (shelf_id, kind, depth, book_id, x, after_book_id, created_at,
                 print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url, scale_pct)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                shelf_id,
                object.kind,
                object.depth,
                book_id,
                object.x.max(0),
                after_book_id,
                unix_timestamp(),
                object.print_variant,
                object.finish,
                i64::from(object.mat),
                object.crop_zoom.clamp(100, 220),
                object.pan_x.clamp(0, 100),
                object.pan_y.clamp(0, 100),
                object.image_data_url,
                object.scale_pct.clamp(40, 200)
            ],
        )?;
    }
    Ok(())
}
