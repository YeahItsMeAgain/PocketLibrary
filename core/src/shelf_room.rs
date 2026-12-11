//! How much of a shelf a row of books spends, in CSS pixels.
//!
//! A shelf's `width_px` is a budget, not a slot count. The wall draws spines
//! packed left with an 11px gap between them (`src/styles/wall.css`, `.v4-books`),
//! so the room a shelf has spent is the sum of its spine widths plus one gap
//! between each pair. This module is deliberately pure: the service, the UI and
//! the tests all ask it the same question, without a browser.

/// The gap the wall leaves between two adjacent spines, in CSS pixels.
pub const SPINE_GAP_PX: i64 = 11;

/// The width a shelf gets when it is created without one, or when the schema
/// adds a shelf: the drawn phone board (a 390 px viewport minus the case's
/// frame), the same number the wall creates shelves at
/// (`NEW_SHELF_WIDTH_PX` in `src/library/window.ts`). It also caps automatic
/// placement: a stored shelf wider than the drawn case can never be packed
/// past what the case paints, or the row's tail runs over the shelf's edge.
pub const DEFAULT_SHELF_WIDTH_PX: i64 = 352;

/// The room a row of spines spends: their widths plus the gaps between them.
pub fn used_px(widths: impl IntoIterator<Item = i64>) -> i64 {
    let mut total = 0;
    let mut books = 0;
    for width in widths {
        total += width;
        books += 1;
    }
    total + gaps_for(books)
}

/// The gaps a row of `books` spines spends, zero for an empty or single row.
pub fn gaps_for(books: i64) -> i64 {
    if books <= 0 {
        0
    } else {
        (books - 1) * SPINE_GAP_PX
    }
}

/// What is left of a shelf's budget, never negative.
pub fn free_px(room_px: i64, used_px: i64) -> i64 {
    (room_px - used_px).max(0)
}

/// Whether a shelf of `room_px` holding `books` spines can take a new spine of
/// `width_px`, counting the gap the new spine would need.
pub fn fits(room_px: i64, books: i64, used_px: i64, width_px: i64) -> bool {
    let needed = width_px + if books > 0 { SPINE_GAP_PX } else { 0 };
    used_px + needed <= room_px
}

/// What adding one spine to this row would spend, including its gap.
pub fn needed_px(books: i64, width_px: i64) -> i64 {
    width_px + if books > 0 { SPINE_GAP_PX } else { 0 }
}

/// The room a shelf with `books` spines must have to hold them, never below 1.
pub fn required_room_px(widths: impl IntoIterator<Item = i64>) -> i64 {
    used_px(widths).max(1)
}

/// The room a shelf's row spends once its board objects are counted.
///
/// A board object is one more item in the same 11px-gapped row, so the gaps are
/// counted across spines and objects together — never separately, which would
/// charge a shelf one gap too few between the last spine and the first object.
pub fn items_used_px(items: impl IntoIterator<Item = i64>) -> i64 {
    used_px(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_row_spends_its_widths_and_its_gaps() {
        // The ticket's worked example: twelve spines totalling 358 px and
        // eleven 11 px gaps come back exactly full at 479 px.
        let mut widths = vec![30; 12];
        widths[0] = 30 - (12 * 30 - 358);
        assert_eq!(widths.iter().sum::<i64>(), 358);
        assert_eq!(used_px(widths), 479);
        assert_eq!(free_px(479, 479), 0);
    }

    #[test]
    fn an_empty_shelf_spends_nothing_and_has_no_gap() {
        assert_eq!(used_px(Vec::<i64>::new()), 0);
        assert_eq!(free_px(352, 0), 352);
        assert!(fits(352, 0, 0, 34));
    }

    #[test]
    fn the_second_book_needs_its_own_gap() {
        // One 31 px book leaves 321 px; a second 32 px book needs 43 px of it.
        assert_eq!(needed_px(0, 31), 31);
        assert_eq!(needed_px(1, 32), 43);
        assert!(fits(352, 1, 31, 32));
        assert!(!fits(73, 1, 31, 32), "32 px needs 43 px with the gap");
        assert!(fits(74, 1, 31, 32));
    }

    #[test]
    fn free_room_never_goes_negative() {
        assert_eq!(free_px(100, 369), 0);
    }

    #[test]
    fn a_row_that_already_overflows_cannot_take_another_book() {
        assert!(!fits(200, 8, 250, 27));
    }

    #[test]
    fn the_required_room_is_at_least_one_pixel() {
        assert_eq!(required_room_px(Vec::<i64>::new()), 1);
        assert_eq!(required_room_px([32, 28]), 71);
    }
}
