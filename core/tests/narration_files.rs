//! The player shell reads a narration's files in listening order from one
//! method, so a folder set and a single container arrive through the same
//! shape. The paths stay on this side of the command wire.

mod common;

use common::{FakeDir, database, minimal_epub, minimal_mp3, mp3_duration_ms};

fn only_book_id(api: &pocketlibrary_core::Api) -> i64 {
    let books = api.list_books().expect("books");
    assert_eq!(books.len(), 1, "one Book");
    books[0].id
}

#[test]
fn a_folder_set_lists_each_file_in_playing_order() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Dune")
        .file_with("Dune/10.mp3", minimal_mp3("ten", 5))
        .file_with("Dune/2.mp3", minimal_mp3("two", 3))
        .file_with("Dune/1.mp3", minimal_mp3("one", 2));

    api.scan(&source).expect("scan the set");
    let files = api
        .narration_files(only_book_id(&api))
        .expect("read the files");

    assert_eq!(
        files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        vec!["Dune/1.mp3", "Dune/2.mp3", "Dune/10.mp3"],
        "natural order, one entry per chapter file"
    );
    assert_eq!(
        files
            .iter()
            .map(|file| file.title.as_str())
            .collect::<Vec<_>>(),
        vec!["1", "2", "10"],
        "the label is the file name without its extension"
    );
    assert_eq!(
        files
            .iter()
            .map(|file| (file.start_ms, file.duration_ms, file.end_ms()))
            .collect::<Vec<_>>(),
        vec![
            (0, mp3_duration_ms(2), mp3_duration_ms(2)),
            (mp3_duration_ms(2), mp3_duration_ms(3), mp3_duration_ms(5)),
            (mp3_duration_ms(5), mp3_duration_ms(5), mp3_duration_ms(10)),
        ],
        "starts are relative to the whole narration and stay contiguous"
    );
}

#[test]
fn a_single_container_lists_one_file_with_the_container_duration() {
    let (_dir, api) = database();
    let source = FakeDir::new().dir("Shelf").file("Shelf/Hound.m4b");

    api.scan(&source).expect("scan one recording");
    let files = api
        .narration_files(only_book_id(&api))
        .expect("read the files");

    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "Shelf/Hound.m4b");
    assert_eq!(files[0].title, "", "a container uses the Book title");
    assert_eq!(files[0].start_ms, 0);
    assert_eq!(files[0].duration_ms, 5_400_000);
}

#[test]
fn a_book_without_a_narration_has_no_files() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/Story.epub", minimal_epub("Story"));

    api.scan(&source).expect("scan a reading file");
    assert!(
        api.narration_files(only_book_id(&api))
            .expect("read the files")
            .is_empty()
    );
}
