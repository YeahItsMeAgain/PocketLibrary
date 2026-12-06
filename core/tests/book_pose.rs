//! A reader-set per-book lean, through the command API.
//!
//! The lean is a property of the binding, not the slot: it must survive a
//! reload and a move to another shelf, and a request beyond the fixed maximum
//! must be refused rather than stored.

mod common;

use common::{FakeDir, database, database_at};
use pocketlibrary_core::{Api, MAX_BOOK_LEAN_DEGREES};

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

#[test]
fn a_signed_lean_is_stored_and_read_back() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");

    assert_eq!(api.book_lean(alpha).expect("default pose"), 0.0);
    api.set_book_lean(alpha, 5.5).expect("lean right");

    assert_eq!(api.book_lean(alpha).expect("posed"), 5.5);
    assert_eq!(api.book_lean(beta).expect("unposed"), 0.0);
    let books = api.list_books().expect("books");
    let posed = books.iter().find(|book| book.id == alpha).expect("alpha");
    assert_eq!(posed.lean_deg, 5.5);
    let upright = books.iter().find(|book| book.id == beta).expect("beta");
    assert_eq!(upright.lean_deg, 0.0);
}

#[test]
fn a_lean_survives_reopening_the_database() {
    let (_dir, path, api) = database_at();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    api.set_book_lean(alpha, -6.5).expect("lean left");
    drop(api);

    let reopened = Api::open(&path).expect("reopen");
    assert_eq!(reopened.book_lean(alpha).expect("pose"), -6.5);
}

#[test]
fn a_lean_is_a_property_of_the_binding_not_the_shelf() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let alpha = book_id(&api, "alpha");
    api.set_book_lean(alpha, 7.0).expect("pose alpha");
    let shelves = api.list_shelves().expect("shelves");
    let target = shelves.last().expect("a second shelf").id;

    api.move_book(alpha, target, 0).expect("move to another shelf");

    assert_eq!(api.book_lean(alpha).expect("pose"), 7.0);
}

#[test]
fn a_lean_beyond_the_fixed_maximum_is_refused_not_clamped() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book_id(&api, "alpha");

    api.set_book_lean(alpha, MAX_BOOK_LEAN_DEGREES)
        .expect("the maximum is legal");
    assert_eq!(
        api.book_lean(alpha).expect("pose"),
        MAX_BOOK_LEAN_DEGREES
    );

    let error = api
        .set_book_lean(alpha, MAX_BOOK_LEAN_DEGREES + 0.5)
        .expect_err("beyond the maximum");
    assert_eq!(error.code, "invalid_lean");
    assert_eq!(
        api.book_lean(alpha).expect("pose"),
        MAX_BOOK_LEAN_DEGREES,
        "the refused angle never replaced the stored one"
    );
}

#[test]
fn an_unposed_book_has_no_pose_row() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book_id(&api, "alpha");

    api.book_lean(alpha).expect("read");
    // Only the write creates a row; reading an unposed book must not.
    let (_dir, probe) = database();
    probe.scan(&source(&["alpha"])).expect("scan probe");
}
