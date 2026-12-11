//! A reader-set per-book foot offset, through the command API.
//!
//! Foot offset is pose, like the lean: the reader slid the book's foot along
//! the board, so the choice must survive a reload, a metadata edit, a re-scan
//! and a move to another shelf. It lives beside the lean in `book_pose`; an
//! upgraded library reads every book as flush.

mod common;

use common::{FakeDir, database, database_at};
use pocketlibrary_core::{Api, BookEdit, MAX_FOOT_OFFSET_PX};
use rusqlite::Connection;

fn source(titles: &[&str]) -> FakeDir {
    let mut source = FakeDir::new();
    for title in titles {
        source = source.file(&format!("{title}.epub"));
    }
    source
}

fn book(api: &Api, title: &str) -> pocketlibrary_core::Book {
    api.list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.title == title)
        .unwrap_or_else(|| panic!("book {title} exists"))
}

#[test]
fn a_foot_offset_is_stored_and_read_back() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha").id;
    let beta = book(&api, "beta").id;

    assert_eq!(api.book_foot_offset(alpha).expect("flush"), 0.0);
    api.set_book_foot_offset(alpha, 12.5).expect("slide right");

    assert_eq!(api.book_foot_offset(alpha).expect("posed"), 12.5);
    assert_eq!(api.book_foot_offset(beta).expect("flush"), 0.0);
    assert_eq!(book(&api, "alpha").foot_offset, 12.5);
    assert_eq!(book(&api, "beta").foot_offset, 0.0);
}

#[test]
fn a_foot_offset_survives_reopening_the_database() {
    let (_dir, path, api) = database_at();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book(&api, "alpha").id;
    api.set_book_foot_offset(alpha, -9.0).expect("slide left");
    drop(api);

    let reopened = Api::open(&path).expect("reopen");
    assert_eq!(reopened.book_foot_offset(alpha).expect("pose"), -9.0);
}

#[test]
fn a_foot_offset_survives_a_metadata_refresh_and_a_rescan() {
    let (_dir, api) = database();
    let files = source(&["alpha", "beta"]);
    api.scan(&files).expect("scan");
    let alpha = book(&api, "alpha").id;
    api.set_book_foot_offset(alpha, 7.25)
        .expect("place the foot");

    api.update_book(
        alpha,
        BookEdit {
            title: Some("Alpha, revised".to_owned()),
            ..BookEdit::default()
        },
    )
    .expect("metadata refresh");

    api.scan(&files).expect("re-scan the same folder");

    assert_eq!(
        api.book_foot_offset(alpha).expect("pose"),
        7.25,
        "a refresh and a re-scan change placement, never pose"
    );
}

#[test]
fn a_foot_offset_is_a_property_of_the_binding_not_the_shelf() {
    let (_dir, api) = database();
    // A shelf only 70px wide holds one spine, so the scan appends a second
    // shelf and the move below crosses shelves.
    let first = api.list_shelves().expect("shelves")[0].id;
    api.set_shelf_width(first, 70).expect("narrow shelf");
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let alpha = book(&api, "alpha").id;
    api.set_book_foot_offset(alpha, 4.5).expect("pose alpha");
    let target = api
        .list_shelves()
        .expect("shelves")
        .last()
        .expect("a second shelf")
        .id;

    api.move_book(alpha, target, 0)
        .expect("move to another shelf");

    assert_eq!(api.book_foot_offset(alpha).expect("pose"), 4.5);
}

#[test]
fn a_foot_offset_and_a_lean_share_one_pose_row() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book(&api, "alpha").id;

    api.set_book_lean(alpha, 5.0).expect("lean");
    api.set_book_foot_offset(alpha, 6.0).expect("slide");
    api.set_book_lean(alpha, 0.0).expect("straighten");

    assert_eq!(api.book_lean(alpha).expect("lean"), 0.0);
    assert_eq!(
        api.book_foot_offset(alpha).expect("foot"),
        6.0,
        "clearing the lean must not drop the foot"
    );

    api.set_book_foot_offset(alpha, 0.0)
        .expect("flush the foot");
    assert_eq!(api.book_foot_offset(alpha).expect("foot"), 0.0);
}

#[test]
fn a_foot_offset_beyond_the_fixed_maximum_is_refused_not_clamped() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book(&api, "alpha").id;
    api.set_book_foot_offset(alpha, 20.0).expect("a real seam");

    let error = api
        .set_book_foot_offset(alpha, MAX_FOOT_OFFSET_PX + 1.0)
        .expect_err("beyond the maximum");
    assert_eq!(error.code, "invalid_foot_offset");
    assert_eq!(
        api.book_foot_offset(alpha).expect("pose"),
        20.0,
        "the refused offset never replaced the stored one"
    );
}

#[test]
fn an_upgraded_library_reads_every_book_flush() {
    // Build a library on the current schema, then take its pose table back to
    // the pre-foot shape: the reader's lean survives, every foot reads 0.
    // The rewind lands on 16 — the version before the foot column — not on the
    // pre-rebase 11, because the rebase put the narration migrations (audio
    // place, shelf objects, stacks) below the pose work, and rewinding past
    // those would re-run batches the schema already has.
    let (_dir, path, api) = database_at();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha").id;
    api.set_book_lean(alpha, -4.0).expect("lean");
    drop(api);

    {
        let conn = Connection::open(&path).expect("open raw database");
        conn.execute_batch(
            "ALTER TABLE book_pose DROP COLUMN foot_offset;
             PRAGMA user_version = 16;",
        )
        .expect("rewind to the pre-column schema");
    }

    let upgraded = Api::open(&path).expect("upgrade the library");
    for entry in upgraded.list_books().expect("books") {
        assert_eq!(
            entry.foot_offset, 0.0,
            "{} reads flush after the upgrade",
            entry.title
        );
    }
    assert_eq!(upgraded.book_lean(alpha).expect("lean"), -4.0);
    assert_eq!(upgraded.book_foot_offset(alpha).expect("foot"), 0.0);
}
