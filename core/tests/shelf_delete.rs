//! Deleting a shelf through the command API.
//!
//! A shelf may be deleted only while it is empty and something else remains on
//! the wall. The last shelf is refused, and so is any shelf holding a book, a
//! pile or an object: the refusal carries the counts rather than evicting what
//! stands there. Later shelves close the ordinal gap in the same transaction,
//! so ordinal order stays the wall's order and no ordinal is duplicated.

mod common;

use std::collections::HashSet;

use common::{FakeDir, database, database_at};
use pocketlibrary_core::{Api, Shelf, ShelfObjectDepth, ShelfObjectKind};

fn source(titles: &[&str]) -> FakeDir {
    let mut source = FakeDir::new();
    for title in titles {
        source = source.file(&format!("{title}.epub"));
    }
    source
}

fn shelf_by_ordinal(api: &Api, ordinal: i64) -> Shelf {
    api.list_shelves()
        .expect("shelves")
        .into_iter()
        .find(|shelf| shelf.ordinal == ordinal)
        .unwrap_or_else(|| panic!("shelf {ordinal} exists"))
}

fn book_id(api: &Api, title: &str) -> i64 {
    api.list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.title == title)
        .unwrap_or_else(|| panic!("book {title} exists"))
        .id
}

fn ordinals(api: &Api) -> Vec<i64> {
    api.list_shelves()
        .expect("shelves")
        .into_iter()
        .map(|shelf| shelf.ordinal)
        .collect()
}

#[test]
fn deleting_an_empty_middle_shelf_closes_the_gap_and_keeps_order() {
    let (_dir, api) = database();
    let first = shelf_by_ordinal(&api, 0);
    let middle = api.create_shelf(500).expect("middle shelf");
    let last = api.create_shelf(600).expect("last shelf");

    api.delete_shelf(middle.id)
        .expect("delete the empty middle shelf");

    let shelves = api.list_shelves().expect("shelves");
    assert_eq!(
        shelves.iter().map(|shelf| shelf.id).collect::<Vec<_>>(),
        vec![first.id, last.id],
        "the remaining shelves keep their order"
    );
    assert_eq!(ordinals(&api), vec![0, 1], "the gap is closed");
    let unique = shelves
        .iter()
        .map(|shelf| shelf.ordinal)
        .collect::<HashSet<_>>();
    assert_eq!(unique.len(), shelves.len(), "no ordinal is duplicated");
    assert_eq!(shelves[1].width_px, 600, "a later shelf is unchanged");

    let appended = api.create_shelf(700).expect("append after the delete");
    assert_eq!(appended.ordinal, 2, "a new shelf still appends at the end");
    assert_eq!(ordinals(&api), vec![0, 1, 2]);
}

#[test]
fn deleting_the_first_shelf_lowers_every_later_ordinal() {
    let (_dir, api) = database();
    let first = shelf_by_ordinal(&api, 0);
    let middle = api.create_shelf(500).expect("middle shelf");
    let last = api.create_shelf(600).expect("last shelf");

    api.delete_shelf(first.id)
        .expect("delete the empty first shelf");

    let shelves = api.list_shelves().expect("shelves");
    assert_eq!(
        shelves.iter().map(|shelf| shelf.id).collect::<Vec<_>>(),
        vec![middle.id, last.id]
    );
    assert_eq!(ordinals(&api), vec![0, 1], "every later shelf moves down");
    assert_eq!(shelves[0].width_px, 500);
    assert_eq!(shelves[1].width_px, 600);
}

#[test]
fn the_last_remaining_shelf_cannot_be_deleted() {
    let (_dir, api) = database();
    let only = shelf_by_ordinal(&api, 0);

    let error = api.delete_shelf(only.id).expect_err("the last shelf stays");
    assert_eq!(error.code, "last_shelf");
    assert!(error.message.contains("last shelf"));
    assert_eq!(api.list_shelves().expect("unchanged"), vec![only.clone()]);

    // Deleting the other shelf still leaves the first one undeletable.
    let second = api.create_shelf(500).expect("second shelf");
    api.delete_shelf(second.id)
        .expect("the second shelf is empty");
    let error = api
        .delete_shelf(only.id)
        .expect_err("one shelf always remains");
    assert_eq!(error.code, "last_shelf");
}

#[test]
fn a_shelf_holding_a_book_is_refused_with_the_count() {
    let (_dir, api) = database();
    let shelf = api.create_shelf(800).expect("shelf");
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    api.move_book(alpha, shelf.id, 0).expect("place the book");

    let error = api
        .delete_shelf(shelf.id)
        .expect_err("a book is still standing there");
    assert_eq!(error.code, "shelf_not_empty");
    assert!(
        error.message.contains("1 book"),
        "the refusal names the book count: {}",
        error.message
    );
    assert!(
        api.list_shelves()
            .expect("shelves")
            .iter()
            .any(|candidate| candidate.id == shelf.id),
        "the shelf is still there"
    );
    assert_eq!(
        api.list_books()
            .expect("books")
            .into_iter()
            .find(|book| book.id == alpha)
            .expect("book still exists")
            .shelf_id,
        Some(shelf.id),
        "no book was evicted"
    );
}

#[test]
fn a_shelf_holding_an_object_is_refused_with_the_count() {
    let (_dir, api) = database();
    let shelf = api.create_shelf(800).expect("shelf");
    api.place_shelf_object(
        shelf.id,
        ShelfObjectKind::Candle,
        ShelfObjectDepth::Board,
        None,
        0,
    )
    .expect("stand a candle on the empty shelf");

    let error = api
        .delete_shelf(shelf.id)
        .expect_err("the object is still standing there");
    assert_eq!(error.code, "shelf_not_empty");
    assert!(
        error.message.contains("1 object"),
        "the refusal names the object count: {}",
        error.message
    );
    assert!(
        api.list_shelves()
            .expect("shelves")
            .iter()
            .any(|candidate| candidate.id == shelf.id)
    );
    assert_eq!(
        api.list_shelf_objects().expect("objects").len(),
        1,
        "no object was removed"
    );
}

#[test]
fn a_shelf_holding_a_pile_is_refused_with_the_stack_and_book_counts() {
    let (_dir, api) = database();
    let shelf = api.create_shelf(1000).expect("shelf");
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    api.move_book(alpha, shelf.id, 0).expect("place alpha");
    api.move_book(beta, shelf.id, 1).expect("place beta");
    api.form_stack(&[alpha, beta]).expect("lay a pile");

    let error = api
        .delete_shelf(shelf.id)
        .expect_err("a pile is still standing there");
    assert_eq!(error.code, "shelf_not_empty");
    assert!(
        error.message.contains("2 books"),
        "the refusal names the book count: {}",
        error.message
    );
    assert!(
        error.message.contains("1 stack"),
        "the refusal names the pile count: {}",
        error.message
    );
    assert_eq!(api.list_stacks().expect("stacks").len(), 1);
}

#[test]
fn deleting_a_shelf_persists_across_reopen() {
    let (_dir, path, api) = database_at();
    let first = shelf_by_ordinal(&api, 0);
    let middle = api.create_shelf(500).expect("middle shelf");
    let last = api.create_shelf(600).expect("last shelf");
    api.delete_shelf(middle.id).expect("delete middle");
    drop(api);

    let reopened = Api::open(&path).expect("reopen catalog");
    let shelves = reopened.list_shelves().expect("shelves");
    assert_eq!(
        shelves.iter().map(|shelf| shelf.id).collect::<Vec<_>>(),
        vec![first.id, last.id]
    );
    assert_eq!(ordinals(&reopened), vec![0, 1]);
    let error = reopened
        .delete_shelf(middle.id)
        .expect_err("the deleted shelf is gone");
    assert_eq!(error.code, "shelf_not_found");
}

#[test]
fn a_missing_shelf_is_the_usual_not_found_error() {
    let (_dir, api) = database();
    let error = api.delete_shelf(9_999).expect_err("no such shelf");
    assert_eq!(error.code, "shelf_not_found");
}

#[test]
fn create_shelf_at_restores_a_deleted_middle_shelf_in_place() {
    let (_dir, api) = database();
    let first = shelf_by_ordinal(&api, 0);
    let middle = api.create_shelf(500).expect("middle shelf");
    let last = api.create_shelf(600).expect("last shelf");
    api.delete_shelf(middle.id)
        .expect("delete the middle shelf");
    assert_eq!(ordinals(&api), vec![0, 1]);

    let restored = api
        .create_shelf_at(middle.width_px, middle.ordinal)
        .expect("restore the shelf where it stood");

    let shelves = api.list_shelves().expect("shelves");
    assert_eq!(
        shelves.iter().map(|shelf| shelf.id).collect::<Vec<_>>(),
        vec![first.id, restored.id, last.id],
        "the restored shelf sits between its old neighbours"
    );
    assert_eq!(ordinals(&api), vec![0, 1, 2], "the wall stays contiguous");
    assert_eq!(restored.width_px, 500, "the restored width is exact");
    assert_eq!(shelves[2].width_px, 600, "the later shelf keeps its width");
    let unique = shelves
        .iter()
        .map(|shelf| shelf.ordinal)
        .collect::<HashSet<_>>();
    assert_eq!(unique.len(), shelves.len(), "no ordinal is duplicated");
}

#[test]
fn create_shelf_at_appends_at_the_end_when_asked() {
    let (_dir, api) = database();
    let first = shelf_by_ordinal(&api, 0);
    let second = api.create_shelf(500).expect("second shelf");

    let appended = api
        .create_shelf_at(700, 2)
        .expect("an ordinal at the wall's end appends");

    assert_eq!(appended.ordinal, 2);
    assert_eq!(ordinals(&api), vec![0, 1, 2]);
    assert_eq!(
        api.list_shelves()
            .expect("shelves")
            .iter()
            .map(|shelf| shelf.id)
            .collect::<Vec<_>>(),
        vec![first.id, second.id, appended.id]
    );
}

#[test]
fn create_shelf_at_refuses_an_ordinal_outside_the_wall() {
    let (_dir, api) = database();
    let only = shelf_by_ordinal(&api, 0);

    let beyond = api
        .create_shelf_at(500, 2)
        .expect_err("an ordinal past the end has no seam");
    assert_eq!(beyond.code, "invalid_shelf_ordinal");
    let negative = api
        .create_shelf_at(500, -1)
        .expect_err("a negative ordinal has no seam");
    assert_eq!(negative.code, "invalid_shelf_ordinal");
    assert_eq!(api.list_shelves().expect("unchanged"), vec![only]);
}
