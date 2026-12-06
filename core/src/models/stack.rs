//! A stack of books lying flat.
//!
//! A stack is one row per band in `stack_member`. `position` is **bottom-first**
//! and is the stored truth: `0` is the book on the shelf and the highest
//! position is the top book whose cover faces the room. The pile takes the
//! row's width as one item, its footprint the union of its bands' extents.
//!
//! `stack_id` is the bottom book's id, so the wire reads a pile by the book the
//! reader put it on. The wire types live here rather than in `models.rs` so the
//! model module stays under its size budget; they are still camelCase.

use serde::{Deserialize, Serialize};

/// One band of a pile: a book lying flat, with its own turn and stagger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackBand {
    pub book_id: i64,
    /// Bottom-first: `0` rests on the shelf.
    pub position: i64,
    /// Turn in the shelf plane, signed degrees.
    pub yaw_deg: f64,
    /// Sideways slide inside the pile, CSS pixels.
    pub dx_px: f64,
    /// Toward or away from the room, CSS pixels.
    pub dz_px: f64,
}

/// A whole pile, as the wall draws it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfStack {
    /// The bottom book's id; the pile is addressed by it.
    pub stack_id: i64,
    pub shelf_id: i64,
    /// Bands in `position` order, bottom first.
    pub bands: Vec<StackBand>,
}

impl ShelfStack {
    /// The top band: the book whose cover faces the room.
    pub fn top(&self) -> Option<&StackBand> {
        self.bands.last()
    }

    /// Whether this pile holds `book_id`.
    pub fn holds(&self, book_id: i64) -> bool {
        self.bands.iter().any(|band| band.book_id == book_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(book_id: i64, position: i64) -> StackBand {
        StackBand {
            book_id,
            position,
            yaw_deg: 0.0,
            dx_px: 0.0,
            dz_px: 0.0,
        }
    }

    #[test]
    fn the_top_band_is_the_highest_position() {
        let stack = ShelfStack {
            stack_id: 4,
            shelf_id: 1,
            bands: vec![band(4, 0), band(9, 1)],
        };
        assert_eq!(stack.top().map(|band| band.book_id), Some(9));
        assert!(stack.holds(4) && stack.holds(9));
        assert!(!stack.holds(5));
    }
}
