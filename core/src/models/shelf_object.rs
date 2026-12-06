//! Shelf objects: the little things standing on a shelf board.
//!
//! An object has a kind (the five the wall draws) and a depth. `Behind` and
//! `Front` overlap the one book they are anchored to and spend no row width;
//! `Board` stands in the row and spends its own width, exactly like a spine.
//! There is deliberately no `Top`: resting an object on a stack needs stacks
//! (ticket 03), so a depth the app cannot honour cannot be stored or drawn.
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
/// row width. `Board` stands in the row and spends its own width. There is
/// deliberately no `Top`: resting an object on a stack needs stacks (ticket
/// 03), so a depth the app cannot honour cannot be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfObjectDepth {
    Behind,
    Board,
    Front,
}

impl ShelfObjectDepth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Behind => "behind",
            Self::Board => "board",
            Self::Front => "front",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "behind" => Some(Self::Behind),
            "board" => Some(Self::Board),
            "front" => Some(Self::Front),
            _ => None,
        }
    }

    /// Whether this depth overlaps a book instead of taking row room.
    pub fn is_anchored(self) -> bool {
        !matches!(self, Self::Board)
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
            width: 50,
            height: 176,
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
    fn the_depths_are_exactly_the_three_the_wall_honours() {
        for depth in [
            ShelfObjectDepth::Behind,
            ShelfObjectDepth::Board,
            ShelfObjectDepth::Front,
        ] {
            assert_eq!(ShelfObjectDepth::parse(depth.as_str()), Some(depth));
        }
        assert_eq!(ShelfObjectDepth::parse("top"), None);
        assert!(ShelfObjectDepth::Behind.is_anchored());
        assert!(ShelfObjectDepth::Front.is_anchored());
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
