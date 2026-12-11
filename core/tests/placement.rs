mod common;

use common::{FakeDir, database, database_at};
use pocketlibrary_core::{Api, Shelf};

fn source(count: usize) -> FakeDir {
    let mut source = FakeDir::new();
    for index in 0..count {
        source = source.file(&format!("book-{index}.epub"));
    }
    source
}

/// The width fixture books are created from: each `book-N.epub` has its own
/// content hash, so these widths are whatever the wall would draw.
fn room_of(api: &Api, shelf: &Shelf) -> i64 {
    api.shelf_room(shelf.id).expect("room").used_px
}

#[test]
fn a_new_shelf_can_be_created_at_the_end_of_the_wall() {
    let (_dir, api) = database();
    let before = api.list_shelves().expect("shelves");

    let added = api.create_shelf(640).expect("create shelf");
    assert_eq!(added.width_px, 640);
    assert_eq!(added.ordinal, before.last().expect("a shelf").ordinal + 1);

    let shelves = api.list_shelves().expect("shelves");
    assert_eq!(shelves.len(), before.len() + 1);
    assert_eq!(shelves.last().expect("the new shelf"), &added);
    assert_eq!(api.shelf_room(added.id).expect("room").free_px, 640);
}

#[test]
fn a_zero_width_shelf_is_rejected() {
    let (_dir, api) = database();
    let error = api.create_shelf(0).expect_err("zero is invalid");
    assert_eq!(error.code, "invalid_shelf_width");
    assert_eq!(api.list_shelves().expect("unchanged").len(), 1);
}

#[test]
fn room_is_room_not_a_count() {
    // A narrow shelf takes book after book until its width is spent, then
    // refuses with numbers. The set is driven by measured widths, never a slot
    // count, so the same shelf takes more thin books than wide ones.
    let (_dir, api) = database();
    let filler = source(40);
    api.scan(&filler).expect("fill the wall");
    // Create the shelf after the scan, so it starts empty and every book on it
    // arrived through `move_book`; a count here can only be a width.
    let shelf = api.create_shelf(240).expect("shelf");

    let mut moved = 0i64;
    for book in api.list_books().expect("books") {
        if book.shelf_id == Some(shelf.id) {
            continue;
        }
        let room = api.shelf_room(shelf.id).expect("room");
        match api.move_book(book.id, shelf.id, moved) {
            Ok(()) => moved += 1,
            Err(error) => {
                assert_eq!(error.code, "shelf_full");
                assert!(
                    room.free_px < 28,
                    "a refusal means no room for even the narrowest spine, had {}",
                    room.free_px
                );
                break;
            }
        }
    }
    assert!(moved > 3, "the shelf took more than a handful of books");
    assert!(
        api.shelf_room(shelf.id).expect("room").free_px < 28,
        "a refused shelf has less free room than the narrowest spine"
    );
    assert_eq!(
        api.list_books()
            .expect("books")
            .iter()
            .filter(|book| book.shelf_id == Some(shelf.id))
            .count() as i64,
        moved
    );
}

#[test]
fn a_refusal_names_the_room_it_needs_and_what_is_free() {
    let (_dir, api) = database();
    // One 640 px shelf holding a single book, then a shelf exactly wide enough
    // for nothing.
    let tight = api.create_shelf(1).expect("create a one-pixel shelf");
    let source = source(2);
    api.scan(&source).expect("scan");
    let book = api.list_books().expect("books")[0].clone();
    let error = api
        .move_book(book.id, tight.id, 0)
        .expect_err("a one-pixel shelf cannot take a spine");
    assert_eq!(error.code, "shelf_full");
    assert!(
        error.message.contains("px"),
        "the refusal carries numbers: {}",
        error.message
    );
    let room = api.shelf_room(tight.id).expect("room");
    assert_eq!(room.free_px, 1);
    assert_eq!(room.used_px, 0);
}

#[test]
fn shrinking_a_shelf_below_its_books_is_refused_and_changes_nothing() {
    let (_dir, api) = database();
    let shelf = api.create_shelf(400).expect("shelf");
    let source = source(3);
    api.scan(&source).expect("scan");
    let books = api.list_books().expect("books");
    for (slot, book) in books.iter().take(3).enumerate() {
        api.move_book(book.id, shelf.id, slot as i64)
            .expect("move onto the wide shelf");
    }
    let used = api.shelf_room(shelf.id).expect("room").used_px;
    assert!(used > 0);

    let error = api
        .set_shelf_width(shelf.id, used - 1)
        .expect_err("the shelf holds more than that");
    assert_eq!(error.code, "shelf_too_narrow");
    assert!(error.message.contains(&used.to_string()));
    assert!(error.message.contains(&(used - 1).to_string()));
    assert_eq!(
        api.shelf_room(shelf.id).expect("room").width_px,
        400,
        "the failed resize changed nothing"
    );
    assert_eq!(
        api.list_books()
            .expect("books")
            .iter()
            .filter(|book| book.shelf_id == Some(shelf.id))
            .count(),
        3,
        "no book is evicted"
    );
}

#[test]
fn widening_and_tightening_to_exactly_the_contents_both_succeed() {
    let (_dir, api) = database();
    let shelf = api.create_shelf(900).expect("shelf");
    api.scan(&source(2)).expect("scan");
    let books = api.list_books().expect("books");
    api.move_book(books[0].id, shelf.id, 0).expect("move one");
    api.move_book(books[1].id, shelf.id, 1).expect("move two");

    let used = api.shelf_room(shelf.id).expect("room").used_px;
    assert_eq!(
        api.set_shelf_width(shelf.id, used).expect("fit exactly"),
        used
    );
    assert_eq!(api.shelf_room(shelf.id).expect("room").free_px, 0);
    assert!(api.set_shelf_width(shelf.id, used + 100).is_ok());
}

#[test]
fn a_full_shelf_appends_a_new_one_for_the_next_scan() {
    let (_dir, api) = database();
    // Make the one shelf too narrow for a second book by shrinking it to a
    // single book's width, then scan more.
    let first = source(1);
    api.scan(&first).expect("first book");
    let shelf = api.list_shelves().expect("shelves")[0].clone();
    let used = api.shelf_room(shelf.id).expect("room").used_px;
    api.set_shelf_width(shelf.id, used)
        .expect("tighten to full");

    let more = source(3);
    let report = api.scan(&more).expect("scan more");
    assert_eq!(report.added, 2);
    assert!(
        report
            .placements
            .iter()
            .any(|placement| placement.appended_shelf),
        "the first book that did not fit appended a shelf"
    );
    let shelves = api.list_shelves().expect("shelves");
    assert_eq!(shelves.len(), 2);
    assert!(
        api.shelf_room(shelves[1].id).expect("room").used_px > 0,
        "the appended shelf holds a book"
    );
}

#[test]
fn shelves_and_room_survive_a_service_reopen() {
    let (dir, path, api) = database_at();
    let added = api.create_shelf(500).expect("create shelf");
    let source = source(2);
    api.scan(&source).expect("scan");
    let before = api.list_shelves().expect("shelves before");
    let room = api.shelf_room(added.id).expect("room before");
    drop(api);

    let reopened = Api::open(&path).expect("reopen catalog");
    assert_eq!(reopened.list_shelves().expect("shelves after"), before);
    assert_eq!(reopened.shelf_room(added.id).expect("room after"), room);
    drop(dir);
}

#[test]
fn new_books_choose_the_lowest_shelf_with_room_not_the_last_shelf() {
    let (_dir, api) = database();
    // Two shelves, the first wider than the second. A book that fits the first
    // must not skip past it.
    let top = api.list_shelves().expect("shelves")[0].clone();
    api.set_shelf_width(top.id, 700).expect("wide top shelf");
    let lower = api.create_shelf(700).expect("wide lower shelf");
    let _ = lower;

    let report = api.scan(&source(1)).expect("place one book");
    let shelves = api.list_shelves().expect("shelves");
    let placed = api.list_books().expect("books")[0].clone();
    assert_eq!(
        placed.shelf_id,
        Some(shelves[0].id),
        "the book fills the lowest shelf with room, not the last shelf"
    );
    assert!(!report.placements[0].appended_shelf);
    assert!(room_of(&api, &shelves[0]) > 0);
}
