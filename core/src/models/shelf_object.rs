//! Shelf objects: the little things standing on a shelf board.
//!
//! An object has a kind (the five the wall draws) and a depth. `Behind` and
//! `Front` overlap the one book they are anchored to and spend no row width;
//! `Board` stands in the row and spends its own width, exactly like a spine;
//! `Top` rests on a pile's painted top face (ticket 03).
//!
//! The wire types live here rather than in `models.rs` so the model module
//! stays under its size budget; they are still the same camelCase contract the
//! UI reads.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

/// The little objects the reader may stand on a shelf.
///
/// The wire spelling is the art's own name; `docs/agents/shelf-object-art.md`
/// describes each drawing. Sizes live in [`object_size_px`], not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfObjectKind {
    Plant,
    Candle,
    Frame,
    Skull,
    Car,
}

impl ShelfObjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plant => "plant",
            Self::Candle => "candle",
            Self::Frame => "frame",
            Self::Skull => "skull",
            Self::Car => "car",
        }
    }

    /// The kind a stored string names, or `None` for anything the shelf does
    /// not draw. The database CHECK is the second gate; this one parses reads.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plant" => Some(Self::Plant),
            "candle" => Some(Self::Candle),
            "frame" => Some(Self::Frame),
            "skull" => Some(Self::Skull),
            "car" => Some(Self::Car),
            _ => None,
        }
    }
}

impl ToSql for ShelfObjectKind {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for ShelfObjectKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("unknown shelf object kind {text:?}").into())
        })
    }
}

/// Where an object stands.
///
/// `Behind` and `Front` overlap the one book they are anchored to and spend no
/// row width. `Board` stands in the row and spends its own width. `Top` rests
/// on the pile whose base book it names, on that pile's *painted* top face
/// rather than the base's declared box (ticket 03); it spends no row width
/// either, because the pile underneath already does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfObjectDepth {
    Behind,
    Board,
    Front,
    Top,
}

impl ShelfObjectDepth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Behind => "behind",
            Self::Board => "board",
            Self::Front => "front",
            Self::Top => "top",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "behind" => Some(Self::Behind),
            "board" => Some(Self::Board),
            "front" => Some(Self::Front),
            "top" => Some(Self::Top),
            _ => None,
        }
    }

    /// Whether this depth overlaps a book or a pile instead of taking row room.
    pub fn is_anchored(self) -> bool {
        !matches!(self, Self::Board)
    }

    /// Whether this depth rests on a stack.
    pub fn is_on_top(self) -> bool {
        matches!(self, Self::Top)
    }
}

impl ToSql for ShelfObjectDepth {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for ShelfObjectDepth {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("unknown shelf object depth {text:?}").into())
        })
    }
}

/// One object standing on a shelf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfObject {
    pub id: i64,
    pub shelf_id: i64,
    pub kind: ShelfObjectKind,
    pub depth: ShelfObjectDepth,
    /// The book this object describes; `None` only for a `board` object.
    pub book_id: Option<i64>,
    /// A `board` object's row position: it stands immediately after this
    /// book. `None` means after the whole row. Always `None` for an anchored
    /// depth (`behind`/`front`/`top`), whose `book_id` is the anchor.
    pub after_book_id: Option<i64>,
    /// Left edge from the anchor's left edge, in CSS pixels; `0` on the board.
    pub x: i64,
}

/// A shelf object's declared drawing box, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShelfObjectSize {
    pub width: i64,
    pub height: i64,
}

/// The box each kind is drawn in, bottom edge on the shelf floor.
///
/// These are the prototype's scene units, which are the app's CSS pixels: a
/// standing book is 228 scene px there and 198–238 css px here. The web's
/// `src/library/shelfObjectPlan.ts` carries the same table; change both.
pub fn object_size_px(kind: ShelfObjectKind) -> ShelfObjectSize {
    match kind {
        ShelfObjectKind::Plant => ShelfObjectSize {
            width: 72,
            height: 212,
        },
        ShelfObjectKind::Candle => ShelfObjectSize {
            // free.html's 46 x 143.75 scene box at its own fitCase scale
            // (358/586 = 0.6109 at the 390 phone) -> 28 x 88 css px. Mirrors
            // `OBJECT_SIZES.candle` in `src/library/shelfObjectPlan.ts`.
            width: 28,
            height: 88,
        },
        ShelfObjectKind::Frame => ShelfObjectSize {
            width: 70,
            height: 85,
        },
        ShelfObjectKind::Skull => ShelfObjectSize {
            width: 128,
            height: 128,
        },
        ShelfObjectKind::Car => ShelfObjectSize {
            width: 74,
            height: 36,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_its_wire_spelling() {
        for kind in [
            ShelfObjectKind::Plant,
            ShelfObjectKind::Candle,
            ShelfObjectKind::Frame,
            ShelfObjectKind::Skull,
            ShelfObjectKind::Car,
        ] {
            assert_eq!(ShelfObjectKind::parse(kind.as_str()), Some(kind));
            let size = object_size_px(kind);
            assert!(size.width > 0 && size.height > 0);
        }
        assert_eq!(ShelfObjectKind::parse("lamp"), None);
    }

    #[test]
    fn the_depths_are_exactly_the_four_the_wall_honours() {
        for depth in [
            ShelfObjectDepth::Behind,
            ShelfObjectDepth::Board,
            ShelfObjectDepth::Front,
            ShelfObjectDepth::Top,
        ] {
            assert_eq!(ShelfObjectDepth::parse(depth.as_str()), Some(depth));
        }
        assert_eq!(ShelfObjectDepth::parse("on-top"), None);
        assert!(ShelfObjectDepth::Behind.is_anchored());
        assert!(ShelfObjectDepth::Front.is_anchored());
        assert!(ShelfObjectDepth::Top.is_on_top());
        assert!(!ShelfObjectDepth::Board.is_anchored());
    }

    #[test]
    fn the_sizes_are_the_art_rules_measured_against_a_book() {
        // A skull is at least 55% of a 228 px standing book; a car below 12%
        // reads as a speck.
        assert!(object_size_px(ShelfObjectKind::Skull).height >= 125);
        assert!(object_size_px(ShelfObjectKind::Car).height >= 27);
    }
}
