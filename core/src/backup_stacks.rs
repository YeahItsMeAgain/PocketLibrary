//! Stacks in the backup archive.
//!
//! A pile is exported by shelf ordinal and by the content hash of each band, so
//! an archive restores into a different catalogue. Bands are written
//! bottom-first, and `position` travels with them: order is a stored fact in
//! the archive too, never re-derived from array order on import. A child of
//! `backup.rs` so it can reuse the manifest's types and keep the archive module
//! under its size budget.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, Transaction, params};

use crate::error::Result;

/// One band, as the archive carries it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestStackBand {
    /// The book's content hash, never a row id.
    pub(crate) book: String,
    pub(crate) position: i64,
    #[serde(default)]
    pub(crate) yaw_deg: f64,
    #[serde(default)]
    pub(crate) dx_px: f64,
    #[serde(default)]
    pub(crate) dz_px: f64,
}

/// One pile, bottom-first.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestStack {
    pub(crate) shelf_ordinal: i64,
    /// The base band's content hash: the pile's identity in the archive.
    pub(crate) base: String,
    /// Every band, `position` 0 first.
    pub(crate) bands: Vec<ManifestStackBand>,
}

/// The archive's stacks, in base-book order.
pub(super) fn build(conn: &Connection) -> Result<Vec<ManifestStack>> {
    let mut stacks: Vec<ManifestStack> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT m.stack_id, s.ordinal, b.content_hash, m.position, m.yaw_deg, m.dx_px, m.dz_px
         FROM stack_member m
         JOIN books b ON b.id = m.book_id
         JOIN books base ON base.id = m.stack_id
         JOIN shelves s ON s.id = base.shelf_id
         ORDER BY m.stack_id, m.position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
            ManifestStackBand {
                book: row.get(2)?,
                position: row.get(3)?,
                yaw_deg: row.get(4)?,
                dx_px: row.get(5)?,
                dz_px: row.get(6)?,
            },
        ))
    })?;
    for row in rows {
        let (stack_id, shelf_ordinal, base, band) = row?;
        if let Some(at) = index.get(&stack_id).copied() {
            stacks[at].bands.push(band);
        } else {
            index.insert(stack_id, stacks.len());
            stacks.push(ManifestStack {
                shelf_ordinal,
                base: base.clone(),
                bands: vec![band],
            });
        }
    }
    Ok(stacks)
}

/// Refuse an archive whose piles name missing shelves or books, or whose
/// bottom-first order is not a contiguous run from zero.
pub(super) fn validate(
    stacks: &[ManifestStack],
    ordinals: &HashSet<i64>,
    hashes: &HashSet<String>,
) -> Result<()> {
    let mut claimed: HashSet<String> = HashSet::new();
    for stack in stacks {
        if !ordinals.contains(&stack.shelf_ordinal) {
            return Err(corrupt("a stack points at a missing shelf"));
        }
        if !hashes.contains(&stack.base) {
            return Err(corrupt(
                "a stack names a base book the archive does not carry",
            ));
        }
        if stack.bands.len() < 2 {
            return Err(corrupt("a stack needs at least two bands"));
        }
        for (position, band) in stack.bands.iter().enumerate() {
            if !hashes.contains(&band.book) {
                return Err(corrupt("a stack band points at a missing book"));
            }
            if band.position != position as i64 {
                return Err(corrupt("a stack's bands are not bottom-first from zero"));
            }
            if !claimed.insert(band.book.clone()) {
                return Err(corrupt("a book is in two stacks at once"));
            }
        }
        if stack.bands[0].book != stack.base {
            return Err(corrupt("a stack's base is not its bottom band"));
        }
    }
    Ok(())
}

/// Restore the archive's stacks.
///
/// A band whose book or shelf is missing skips the whole pile: half a stack is
/// not a stack. In merge mode the bands keep their shelf and slot; replace mode
/// has already cleared the catalogue, so every band is seated fresh.
pub(super) fn install(
    tx: &Transaction<'_>,
    stacks: &[ManifestStack],
    keep_existing: bool,
) -> Result<()> {
    if stacks.is_empty() {
        return Ok(());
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
    for stack in stacks {
        let Some(base) = books.get(&stack.base).copied() else {
            continue;
        };
        let ids: Vec<i64> = stack
            .bands
            .iter()
            .filter_map(|band| books.get(&band.book).copied())
            .collect();
        if ids.len() != stack.bands.len() {
            continue;
        }
        if keep_existing {
            let mut occupied = false;
            for id in &ids {
                if is_stacked(tx, *id)? {
                    occupied = true;
                    break;
                }
            }
            if occupied {
                continue;
            }
        }
        for (band, id) in stack.bands.iter().zip(&ids) {
            tx.execute(
                "INSERT OR REPLACE INTO stack_member
                     (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    base,
                    band.position,
                    band.yaw_deg,
                    band.dx_px,
                    band.dz_px
                ],
            )?;
        }
    }
    Ok(())
}

fn is_stacked(tx: &Transaction<'_>, book_id: i64) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM stack_member WHERE book_id = ?1)",
        [book_id],
        |row| row.get(0),
    )?)
}

fn corrupt(message: &str) -> crate::error::Error {
    crate::error::Error::ArchiveCorrupt {
        message: message.to_owned(),
    }
}
