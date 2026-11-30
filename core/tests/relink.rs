//! Re-linking a paired narration after its files move inside the library.

mod common;

use common::{FakeDir, database, epub_with, minimal_m4b, minimal_mp3};
use pocketlibrary_core::{BookFormat, NarrationIssueReason};

fn text_book() -> Vec<u8> {
    epub_with(
        "relink-text",
        &[
            "<dc:title>The Dispossessed</dc:title>".to_owned(),
            "<dc:creator>Ursula K. Le Guin</dc:creator>".to_owned(),
        ],
        None,
    )
}

fn narration_path(api: &pocketlibrary_core::Api, book_id: i64) -> String {
    api.narration_path(book_id)
        .expect("narration path")
        .unwrap_or_default()
}

#[test]
fn a_set_moved_to_a_subfolder_relinks_by_its_file_names() {
    let (_dir, api) = database();
    let first = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .dir("Shelf/Old")
        .file_with("Shelf/Old/01.mp3", minimal_mp3("one", 2))
        .file_with("Shelf/Old/02.mp3", minimal_mp3("two", 3));
    api.scan(&first).expect("scan the paired set");
    let book = api.list_books().expect("books")[0].clone();
    assert_eq!(book.format, BookFormat::Epub);
    assert_eq!(narration_path(&api, book.id), "Shelf/Old");

    // The folder moved and one chapter's bytes changed, so neither the set
    // hash nor the old folder finds it. The exact file names do.
    let moved = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .dir("Shelf/Deep")
        .dir("Shelf/Deep/Moved")
        .file_with("Shelf/Deep/Moved/02.mp3", minimal_mp3("two", 3))
        .file_with("Shelf/Deep/Moved/01.mp3", minimal_mp3("one-changed", 2));
    let report = api.scan(&moved).expect("scan after the move");

    assert_eq!(report.relinked, 1, "the narration was re-linked");
    assert_eq!(report.added, 0, "the moved set is not a new Book");
    assert_eq!(report.removed, 0);
    assert!(report.narration_issues.is_empty());
    let books = api.list_books().expect("books after the move");
    assert_eq!(books.len(), 1, "one spine, one Book");
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("the pair survived");
    assert!(!narration.missing);
    assert_eq!(narration_path(&api, book.id), "Shelf/Deep/Moved");
    assert_eq!(
        narration
            .chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect::<Vec<_>>(),
        vec!["01", "02"],
        "the chapters follow the moved files"
    );
}

#[test]
fn two_equally_good_sets_are_reported_ambiguous_instead_of_guessed() {
    let (_dir, api) = database();
    let first = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .dir("Shelf/Old")
        .file_with("Shelf/Old/01.mp3", minimal_mp3("one", 2))
        .file_with("Shelf/Old/02.mp3", minimal_mp3("two", 3));
    api.scan(&first).expect("scan the paired set");
    let book = api.list_books().expect("books")[0].clone();

    let ambiguous = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .dir("Shelf/A")
        .file_with("Shelf/A/01.mp3", minimal_mp3("a-one", 2))
        .file_with("Shelf/A/02.mp3", minimal_mp3("a-two", 3))
        .dir("Shelf/B")
        .file_with("Shelf/B/01.mp3", minimal_mp3("b-one", 2))
        .file_with("Shelf/B/02.mp3", minimal_mp3("b-two", 3));
    let report = api.scan(&ambiguous).expect("scan the two copies");

    assert_eq!(report.relinked, 0, "nothing was guessed");
    let issue = report
        .narration_issues
        .iter()
        .find(|issue| issue.book_id == book.id)
        .expect("the paired Book is reported");
    assert_eq!(issue.reason, NarrationIssueReason::Ambiguous);
    assert_eq!(issue.files, vec!["01.mp3", "02.mp3"]);
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("the narration row stays");
    assert!(narration.missing);
    assert_eq!(narration.missing_files, vec!["01.mp3", "02.mp3"]);
    assert_eq!(
        narration_path(&api, book.id),
        "Shelf/Old",
        "the old stored path is untouched"
    );
}

#[test]
fn a_genuinely_missing_narration_names_the_files_it_expected() {
    let (_dir, api) = database();
    let complete = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .file_with("Shelf/Voice.m4b", minimal_m4b("voice", 5_400_000));
    api.scan(&complete).expect("scan the pair");
    let book = api.list_books().expect("books")[0].clone();

    let text_only = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book());
    let report = api.scan(&text_only).expect("scan without the recording");

    assert_eq!(report.removed, 0, "the reading Book is still here");
    let issue = report
        .narration_issues
        .iter()
        .find(|issue| issue.book_id == book.id)
        .expect("the missing narration is reported");
    assert_eq!(issue.reason, NarrationIssueReason::Missing);
    assert_eq!(issue.files, vec!["Voice.m4b"]);
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("the row stays");
    assert!(narration.missing);
    assert_eq!(narration.missing_files, vec!["Voice.m4b"]);
}

#[test]
fn a_renamed_container_relinks_by_its_single_matching_duration() {
    let (_dir, api) = database();
    let first = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .file_with("Shelf/Voice.m4b", minimal_m4b("voice-one", 5_400_000));
    api.scan(&first).expect("scan the pair");
    let book = api.list_books().expect("books")[0].clone();

    // A different name and different bytes: only the declared duration is
    // left, and it is unique, so the recording is found without guessing.
    let renamed = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .dir("Shelf/Elsewhere")
        .file_with(
            "Shelf/Elsewhere/renamed.m4b",
            minimal_m4b("voice-two", 5_400_000),
        );
    let report = api.scan(&renamed).expect("scan the renamed recording");

    assert_eq!(report.relinked, 1);
    assert_eq!(report.added, 0);
    assert!(report.narration_issues.is_empty());
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("the pair survived");
    assert!(!narration.missing);
    assert_eq!(narration_path(&api, book.id), "Shelf/Elsewhere/renamed.m4b");
}

#[test]
fn an_unrelated_text_scan_does_not_link_a_stranger() {
    let (_dir, api) = database();
    let first = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .file_with("Shelf/Voice.m4b", minimal_m4b("voice", 5_400_000));
    api.scan(&first).expect("scan the pair");
    let book = api.list_books().expect("books")[0].clone();

    // A different recording of another length must not be taken for this
    // narration just because it is the only audio file left.
    let stranger = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/reading.epub", text_book())
        .file_with("Shelf/Other.m4b", minimal_m4b("other", 7_200_000));
    let report = api.scan(&stranger).expect("scan a stranger");

    assert_eq!(report.relinked, 0);
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("the row stays");
    assert!(narration.missing);
    assert_eq!(narration.missing_files, vec!["Voice.m4b"]);
}
