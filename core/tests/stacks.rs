//! Stacks through the command API.
//!
//! A pile is a stored, bottom-first order of books lying flat. It spends the
//! row as one item, its footprint the union of its bands, and is refused with
//! numbers when that footprint does not fit. Lifting a band stands it back up;
//! deleting a band from the middle keeps the rest of the pile; deleting the
//! base lowers the pile instead of erasing it. A pile survives a reload and a
//! backup, and its position order is never re-derived from anything else.

mod common;

use common::{FakeDir, database, database_at};
use pocketlibrary_core::spine_width::spine_identity_seed;
use pocketlibrary_core::stack_pose::{
    BandShape, band_depth_px, band_length_px, pile_footprint_px,
};
use pocketlibrary_core::Api;

fn source(titles: &[&str]) -> FakeDir {
    let mut source = FakeDir::new();
    for title in titles {
        source = source.file(&format!("{title}.epub"));
    }
    source
}

fn book_id(api: &Api, title: &str) -> i64 {
    api.list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.title == title)
        .unwrap_or_else(|| panic!("book {title} exists"))
        .id
}

fn shelf_id(api: &Api, ordinal: i64) -> i64 {
    api.list_shelves()
        .expect("shelves")
        .into_iter()
        .find(|shelf| shelf.ordinal == ordinal)
        .unwrap_or_else(|| panic!("shelf {ordinal} exists"))
        .id
}

/// The pile's footprint, from the same pure rule the service uses.
fn pile_footprint(api: &Api, stack: &pocketlibrary_core::ShelfStack) -> i64 {
    let books = api.list_books().expect("books");
    let bands = stack
        .bands
        .iter()
        .map(|band| {
            let book = books
                .iter()
                .find(|book| book.id == band.book_id)
                .expect("band book");
            let seed = spine_identity_seed(&book.content_hash, &book.title, &book.authors);
            let length = band_length_px(seed);
            BandShape {
                length_px: length,
                depth_px: band_depth_px(length),
                yaw_deg: band.yaw_deg,
                dx_px: band.dx_px,
            }
        })
        .collect::<Vec<_>>();
    pile_footprint_px(&bands) as i64
}

#[test]
fn a_pile_stores_its_bottom_first_order_and_keeps_it() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");

    let stack = api.form_stack(&[alpha, beta, gamma]).expect("form a pile");
    assert_eq!(stack.stack_id, alpha, "the base is the bottom band");
    assert_eq!(
        stack
            .bands
            .iter()
            .map(|band| (band.book_id, band.position))
            .collect::<Vec<_>>(),
        vec![(alpha, 0), (beta, 1), (gamma, 2)],
        "position is bottom-first and complete"
    );
    assert_eq!(
        stack.bands[0].yaw_deg, 18.0,
        "the default pile uses the photo's row"
    );
    assert_eq!(stack.bands[1].yaw_deg, -9.0);

    // The pile spends one row item in the room arithmetic, even though every
    // band keeps its own `books` row (the CHECK ties shelf and slot together,
    // and a lifted band must land back where it stood).
    let shelf = shelf_id(&api, 0);
    let room = api.shelf_room(shelf).expect("room");
    let width = pile_footprint(&api, &stack);
    assert_eq!(room.used_px, width, "the pile spends its footprint once");

}

#[test]
fn the_pile_survives_a_reopened_database() {
    let (_dir, path, api) = database_at();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");
    api.form_stack(&[gamma, alpha, beta]).expect("form a pile");
    drop(api);

    let reopened = Api::open(&path).expect("reopen");
    let stacks = reopened.list_stacks().expect("stacks");
    assert_eq!(stacks.len(), 1);
    assert_eq!(
        stacks[0]
            .bands
            .iter()
            .map(|band| band.book_id)
            .collect::<Vec<_>>(),
        vec![gamma, alpha, beta],
        "the reader's order is what comes back, not the ids' order"
    );
}

#[test]
fn a_pile_spends_its_footprint_once_not_one_slot_per_band() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    api.set_shelf_width(shelf, 500).expect("widen");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");

    let before = api.shelf_room(shelf).expect("room").used_px;
    let stack = api.form_stack(&[alpha, beta]).expect("form a pile");
    let after = api.shelf_room(shelf).expect("room").used_px;
    assert!(
        after > before,
        "a pile is wider than the two thin spines it replaces"
    );

    // The pile spends its own footprint, taken from the bands' real lengths and
    // turns — not one slot per band, and not the first band's own box.
    assert_eq!(
        after,
        pile_footprint(&api, &stack),
        "the row spends exactly the pile's footprint"
    );
}

#[test]
fn a_pile_that_cannot_fit_refuses_with_numbers_and_changes_nothing() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma", "delta", "epsilon"]))
        .expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");

    // Make the shelf just wide enough for its spines, so a ~200 px pile cannot
    // fit even after the lifted spines stop spending their own widths.
    let used = api.shelf_room(shelf).expect("room").used_px;
    api.set_shelf_width(shelf, used).expect("tighten");

    let refused = api.form_stack(&[alpha, beta, gamma]).expect_err("refused");
    assert_eq!(refused.code, "shelf_full", "{refused:?}");
    let numbers = refused.message.clone();
    assert!(
        numbers.contains("px") && numbers.contains("free") && numbers.contains("needs"),
        "the refusal names both numbers: {numbers}"
    );
    assert!(
        api.list_stacks().expect("stacks").is_empty(),
        "a refused pile stores nothing"
    );
    assert!(
        api.list_books()
            .expect("books")
            .iter()
            .all(|book| book.slot_index.is_some()),
        "every book is still standing"
    );
}

#[test]
fn a_band_can_be_reordered_inside_its_pile_in_both_directions() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");
    api.form_stack(&[alpha, beta, gamma]).expect("pile");

    // Bottom-first both ways: up is a smaller position, down a larger one.
    let moved = api.move_stack_band(gamma, 0).expect("lift to the bottom");
    assert_eq!(
        moved.bands.iter().map(|band| band.book_id).collect::<Vec<_>>(),
        vec![gamma, alpha, beta]
    );
    let moved = api.move_stack_band(gamma, 2).expect("put it back on top");
    assert_eq!(
        moved.bands.iter().map(|band| band.book_id).collect::<Vec<_>>(),
        vec![alpha, beta, gamma]
    );
    let moved = api.move_stack_band(beta, 0).expect("swap the bottom two");
    assert_eq!(
        moved.bands.iter().map(|band| band.book_id).collect::<Vec<_>>(),
        vec![beta, alpha, gamma]
    );
    assert_eq!(
        moved.bands[0].position, 0,
        "positions stay contiguous from zero"
    );
}

#[test]
fn lifting_a_band_stands_it_up_and_a_lone_band_is_stood_up_too() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");
    api.form_stack(&[alpha, beta, gamma]).expect("pile");

    api.lift_stack_band(gamma).expect("lift the top band");
    let stack = api.list_stacks().expect("stacks").pop().expect("a pile");
    assert_eq!(
        stack.bands.iter().map(|band| band.book_id).collect::<Vec<_>>(),
        vec![alpha, beta],
        "the rest of the pile keeps its order"
    );
    let lifted = api
        .list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.id == gamma)
        .expect("gamma");
    assert_eq!(lifted.slot_index.is_some(), true, "it stands again");

    // Two bands left; lifting one dissolves the pile rather than leaving a
    // lone book lying flat.
    api.lift_stack_band(beta).expect("lift the second band");
    assert!(api.list_stacks().expect("stacks").is_empty());
    let standing = api
        .list_books()
        .expect("books")
        .into_iter()
        .filter(|book| book.shelf_id == Some(shelf))
        .filter(|book| book.slot_index.is_some())
        .count();
    assert_eq!(standing, 3, "all three books stand on the shelf again");
}

#[test]
fn deleting_the_base_book_lowers_the_pile_instead_of_erasing_it() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");
    api.form_stack(&[alpha, beta, gamma]).expect("pile");

    api.delete_book(alpha).expect("delete the base");
    let stacks = api.list_stacks().expect("stacks");
    assert_eq!(stacks.len(), 1, "the pile is still there");
    assert_eq!(stacks[0].stack_id, beta, "the next band is the new base");
    assert_eq!(
        stacks[0]
            .bands
            .iter()
            .map(|band| (band.book_id, band.position))
            .collect::<Vec<_>>(),
        vec![(beta, 0), (gamma, 1)],
        "positions close up from zero"
    );
}

#[test]
fn deleting_a_book_from_the_middle_drops_its_band_and_nothing_else() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");
    api.form_stack(&[alpha, beta, gamma]).expect("pile");

    api.delete_book(beta).expect("delete the middle band");
    let stacks = api.list_stacks().expect("stacks");
    assert_eq!(stacks.len(), 1, "the pile survives its middle");
    assert_eq!(
        stacks[0]
            .bands
            .iter()
            .map(|band| (band.book_id, band.position))
            .collect::<Vec<_>>(),
        vec![(alpha, 0), (gamma, 1)],
        "the band above closes the gap"
    );
}

#[test]
fn a_band_can_be_turned_and_shifted_within_the_camera_range() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    api.form_stack(&[alpha, beta]).expect("pile");

    let band = api.pose_stack_band(beta, -9.0, 6.0, -4.0).expect("pose");
    assert_eq!((band.yaw_deg, band.dx_px, band.dz_px), (-9.0, 6.0, -4.0));
    api.pose_stack_band(beta, 60.0, 0.0, 0.0)
        .expect_err("a turn beyond the camera is refused");
    api.pose_stack_band(beta, 0.0, 200.0, 0.0)
        .expect_err("a slide beyond the pile is refused");
    api.pose_stack_band(beta, 0.0, 0.0, -400.0)
        .expect_err("a depth shift beyond the room is refused");
}

#[test]
fn two_books_on_different_shelves_cannot_share_a_pile() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let second = api.create_shelf(400).expect("second shelf");
    api.move_book(beta, second.id, 0).expect("move beta over");

    let refused = api.form_stack(&[alpha, beta]).expect_err("refused");
    assert_eq!(refused.code, "stack_needs_one_shelf");
    assert!(api.list_stacks().expect("stacks").is_empty());
}

#[test]
fn a_book_cannot_be_in_two_piles() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");
    api.form_stack(&[alpha, beta]).expect("first pile");
    let refused = api.form_stack(&[beta, gamma]).expect_err("refused");
    assert_eq!(refused.code, "already_stacked");
}
