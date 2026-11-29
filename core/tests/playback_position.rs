//! The narration Position is one row per Book, tagged so a reader locator is
//! never mistaken for a listening one.

mod common;

use common::{FakeDir, database};
use pocketlibrary_core::ReadingStatus;

fn book_id(api: &pocketlibrary_core::Api, title_fragment: &str) -> i64 {
    api.list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.title.contains(title_fragment))
        .unwrap_or_else(|| panic!("a Book titled like {title_fragment}"))
        .id
}

#[test]
fn the_last_audio_position_names_the_book_and_the_millisecond() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/Hound.m4b")
        .file("Shelf/Tale.m4b");
    api.scan(&source).expect("scan two recordings");

    let hound = book_id(&api, "Hound");
    let tale = book_id(&api, "Tale");

    api.record_progress(hound, 0.25, Some("audio:12345"))
        .expect("write the first position");
    assert_eq!(api.audio_position(hound).expect("read it"), Some(12345));
    assert_eq!(
        api.last_audio_position().expect("last position"),
        Some((hound, 12345))
    );

    // A second Book becomes the last mover; each Book keeps its own Position.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    api.record_progress(tale, 0.4, Some("audio:9000"))
        .expect("write the second position");
    assert_eq!(api.audio_position(hound).expect("hound"), Some(12345));
    assert_eq!(
        api.last_audio_position().expect("last position"),
        Some((tale, 9000))
    );

    // A reader's locator is not a narration position.
    api.record_progress(hound, 0.5, Some("epubcfi(/6/2[chap1]!/4/2/2)"))
        .expect("write a reader position");
    assert_eq!(api.audio_position(hound).expect("hound now reads"), None);
    assert_eq!(
        api.last_audio_position().expect("last audio stays"),
        Some((tale, 9000))
    );
}

#[test]
fn reaching_the_end_is_the_same_finished_status_a_text_book_wears() {
    let (_dir, api) = database();
    let source = FakeDir::new().dir("Shelf").file("Shelf/Hound.m4b");
    api.scan(&source).expect("scan the recording");
    let hound = book_id(&api, "Hound");

    api.record_progress(hound, 0.5, Some("audio:1000"))
        .expect("halfway");
    assert_eq!(
        api.reading_state(hound).expect("state").status,
        ReadingStatus::Reading
    );

    api.set_reading_state(hound, ReadingStatus::Finished, 1.0, Some("audio:9000"))
        .expect("the end");
    let state = api.reading_state(hound).expect("state");
    assert_eq!(state.status, ReadingStatus::Finished);
    assert_eq!(api.audio_position(hound).expect("position"), Some(9000));
}
