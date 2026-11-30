mod common;

use common::{FakeDir, database, database_at, epub_with};
use pocketlibrary_core::{BookFormat, NarrationShape, PairNarrationOutcome};

fn only_book(api: &pocketlibrary_core::Api) -> pocketlibrary_core::Book {
    let books = api.list_books().expect("list books");
    assert_eq!(books.len(), 1, "one shelf slot for one title: {books:?}");
    books[0].clone()
}

#[test]
fn a_narration_dropped_beside_its_epub_pairs_itself() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/reading.epub")
        .file("Shelf/voice.m4b");

    let report = api.scan(&source).expect("scan a folder with both files");
    let book = only_book(&api);

    assert_eq!(report.added, 1, "the recording does not take a second slot");
    assert_eq!(book.format, BookFormat::Epub, "the reading file wins");
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("the Book has its narration");
    assert_eq!(narration.shape, NarrationShape::M4b);
    assert!(!narration.missing);
}

#[test]
fn a_recording_first_is_merged_when_the_reading_file_arrives() {
    let (_dir, api) = database();
    let audio = FakeDir::new().dir("Shelf").file("Shelf/Hound.m4b");

    api.scan(&audio).expect("scan the recording alone");
    let first = only_book(&api);
    assert_eq!(first.format, BookFormat::Audio);

    let both = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/Hound.m4b", audio.bytes("Shelf/Hound.m4b"))
        .file("Shelf/Hound.epub");
    let report = api.scan(&both).expect("scan the reading file beside it");

    let book = only_book(&api);
    assert_eq!(report.added, 1, "only the EPUB is new");
    assert_eq!(report.removed, 0, "the merged audio row is not a removal");
    assert_eq!(book.format, BookFormat::Epub);
    assert!(
        api.narration(book.id).expect("read narration").is_some(),
        "the narration moved onto the reading file's Book"
    );

    // And doing it again changes nothing.
    let again = api.scan(&both).expect("rescan");
    assert_eq!(again.added, 0);
    assert_eq!(again.removed, 0);
    only_book(&api);
}

#[test]
fn a_reading_file_first_takes_the_narration_when_it_arrives() {
    let (_dir, api) = database();
    let text = FakeDir::new().dir("Shelf").file("Shelf/Hound.epub");
    api.scan(&text).expect("scan the reading file alone");

    let both = FakeDir::new()
        .dir("Shelf")
        .file_with("Shelf/Hound.epub", text.bytes("Shelf/Hound.epub"))
        .file("Shelf/Hound.m4b");
    let report = api.scan(&both).expect("scan the recording beside it");
    let book = only_book(&api);

    assert_eq!(report.added, 0, "the EPUB is already known");
    assert_eq!(book.format, BookFormat::Epub);
    assert!(api.narration(book.id).expect("read narration").is_some());
}

#[test]
fn a_paired_narration_keeps_its_identity_across_rescans() {
    let (_dir, path, api) = database_at();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/reading.epub")
        .file("Shelf/voice.m4b");
    api.scan(&source).expect("first scan");
    let first = only_book(&api);
    let first_hash = first.content_hash.clone();

    api.scan(&source).expect("second scan");
    api.scan(&source).expect("third scan");

    let book = only_book(&api);
    assert_eq!(book.id, first.id);
    assert_eq!(book.content_hash, first_hash, "the EPUB keeps the row");

    let conn = rusqlite::Connection::open(&path).expect("open catalog");
    let narrations: i64 = conn
        .query_row("SELECT COUNT(*) FROM narrations", [], |row| row.get(0))
        .expect("count narrations");
    let audio_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM books WHERE format = 'audio'",
            [],
            |row| row.get(0),
        )
        .expect("count audio books");
    assert_eq!(narrations, 1, "one narration, not one per scan");
    assert_eq!(audio_rows, 0, "no audio-only Book was recreated");
    let hash: String = conn
        .query_row("SELECT content_hash FROM narrations", [], |row| row.get(0))
        .expect("read narration hash");
    assert_ne!(hash, first_hash, "the narration keeps its own identity");
}

#[test]
fn a_normalised_title_and_authors_pair_across_folders() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Texts")
        .file_with(
            "Texts/dispossessed.epub",
            epub_with(
                "dispossessed-text",
                &[
                    "<dc:title>The Dispossessed</dc:title>".to_owned(),
                    "<dc:creator>Ursula K. Le Guin</dc:creator>".to_owned(),
                ],
                None,
            ),
        )
        .dir("Audio")
        .file("Audio/Ursula K. Le Guin - The Dispossessed (1974).m4b");

    api.scan(&source).expect("scan split folders");
    let book = only_book(&api);
    assert_eq!(book.format, BookFormat::Epub);
    assert_eq!(book.title, "The Dispossessed");
    assert!(api.narration(book.id).expect("read narration").is_some());
}

#[test]
fn an_ambiguous_title_match_pairs_nothing() {
    let (_dir, api) = database();
    let metadata = [
        "<dc:title>The Dispossessed</dc:title>".to_owned(),
        "<dc:creator>Ursula K. Le Guin</dc:creator>".to_owned(),
    ];
    let source = FakeDir::new()
        .dir("One")
        .file_with("One/first.epub", epub_with("first", &metadata, None))
        .dir("Two")
        .file_with("Two/second.epub", epub_with("second", &metadata, None))
        .dir("Audio")
        .file("Audio/Ursula K. Le Guin - The Dispossessed.m4b");

    api.scan(&source).expect("scan an ambiguous library");
    let books = api.list_books().expect("list books");
    assert_eq!(books.len(), 3, "two readings and the audio-only Book");
    let audio = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("the narration stands alone");
    assert!(
        api.narration(audio.id).expect("read narration").is_some(),
        "an ambiguous match pairs nothing"
    );
    for book in books.iter().filter(|book| book.format == BookFormat::Epub) {
        assert!(
            api.narration(book.id).expect("read narration").is_none(),
            "no reading file silently took the narration"
        );
    }
}

#[test]
fn a_pdf_beside_a_narration_stays_a_separate_book() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/reading.pdf")
        .file("Shelf/voice.m4b");

    api.scan(&source).expect("scan a PDF and a recording");
    let books = api.list_books().expect("list books");
    assert_eq!(books.len(), 2, "a PDF has no reflowable text to follow");
    let audio = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("audio Book");
    assert!(api.narration(audio.id).expect("read narration").is_some());
}

#[test]
fn pairing_moves_the_narration_and_removes_the_emptied_audio_row() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/Text Book.epub")
        // A second unpaired text Book keeps the library ambiguous, so the scan
        // leaves the choice to the Flip; the single-candidate default would
        // otherwise pair the recording on its own.
        .file("Shelf/Other Book.epub")
        .dir("Elsewhere")
        .file("Elsewhere/Voice.m4b");
    api.scan(&source)
        .expect("scan rows that cannot pair themselves");

    let books = api.list_books().expect("list books");
    assert_eq!(books.len(), 3);
    let text = books
        .iter()
        .find(|book| book.title == "Text Book")
        .expect("reading file");
    let audio = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("audio file");
    let text_slot = text.slot_index;

    let keep = api.create_label("Keep", "#6e2630").expect("label");
    let lose = api.create_label("Lose", "#294735").expect("label");
    api.attach_label(text.id, keep.id)
        .expect("label the reading file");
    api.attach_label(audio.id, lose.id)
        .expect("label the audio row");

    let outcome = api
        .pair_narration(text.id, audio.id, false)
        .expect("pair without confirmation");
    assert_eq!(
        outcome,
        PairNarrationOutcome::NeedsConfirmation {
            narration_book_id: audio.id,
            labels: 1,
            has_position: false,
        }
    );
    assert_eq!(
        api.list_books().expect("list books").len(),
        3,
        "nothing merged before the reader confirms"
    );

    let outcome = api
        .pair_narration(text.id, audio.id, true)
        .expect("pair after confirmation");
    assert_eq!(outcome, PairNarrationOutcome::Paired { book_id: text.id });

    let remaining = api.list_books().expect("list books");
    assert_eq!(remaining.len(), 2, "the emptied audio row is gone");
    let book = remaining
        .into_iter()
        .find(|book| book.id == text.id)
        .expect("the reading Book stays");
    assert_eq!(book.id, text.id);
    assert_eq!(
        book.slot_index, text_slot,
        "the surviving reading Book keeps its slot"
    );
    assert_eq!(
        api.labels_for_book(book.id).expect("labels"),
        vec![keep],
        "the target keeps its labels and the source's are gone"
    );
    assert!(api.narration(book.id).expect("read narration").is_some());
    assert_eq!(
        api.narration_path(book.id).expect("narration path"),
        Some("Elsewhere/Voice.m4b".to_owned()),
        "the player resolves the recording, not the EPUB"
    );
}

#[test]
fn unpair_reverses_a_pairing_and_the_next_scan_leaves_it_alone() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/reading.epub")
        .file("Shelf/voice.m4b");
    api.scan(&source).expect("first scan");
    let paired = only_book(&api);

    let audio_id = api
        .unpair_narration(paired.id)
        .expect("unpair the narration");
    let books = api.list_books().expect("list books");
    assert_eq!(books.len(), 2, "both files remain, on two rows");

    let text = books
        .iter()
        .find(|book| book.id == paired.id)
        .expect("the reading Book stays");
    assert!(api.narration(text.id).expect("read narration").is_none());
    let audio = books
        .iter()
        .find(|book| book.id == audio_id)
        .expect("the narration has its own Book");
    assert_eq!(audio.format, BookFormat::Audio);
    assert!(api.narration(audio.id).expect("read narration").is_some());
    assert_eq!(
        api.narration_path(audio.id).expect("audio narration path"),
        Some("Shelf/voice.m4b".to_owned())
    );
    assert_eq!(
        api.book_path(audio.id).expect("audio path"),
        "Shelf/voice.m4b",
        "the file was never moved"
    );
    assert_eq!(
        api.book_path(text.id).expect("text path"),
        "Shelf/reading.epub"
    );

    let rescan = api.scan(&source).expect("rescan after unpair");
    assert_eq!(rescan.added, 0);
    assert_eq!(rescan.removed, 0);
    assert_eq!(
        api.list_books().expect("list books").len(),
        2,
        "an explicit unpair is not undone by the scan"
    );
    assert!(
        api.narration(audio.id).expect("read narration").is_some(),
        "the narration stays on the audio Book"
    );
}

#[test]
fn replacing_a_narration_keeps_the_old_recording_as_an_audio_book() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Shelf")
        .file("Shelf/reading.epub")
        .file("Shelf/First.m4b")
        .file("Shelf/Second.m4b");
    api.scan(&source)
        .expect("scan a text Book and two recordings");
    let books = api.list_books().expect("books");
    let text = books
        .iter()
        .find(|book| book.format == BookFormat::Epub)
        .expect("text Book");
    assert!(api.narration(text.id).expect("narration").is_some());
    let second = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("the unpairable second recording");

    let outcome = api
        .pair_narration(text.id, second.id, false)
        .expect("replace the narration");
    assert_eq!(outcome, PairNarrationOutcome::Paired { book_id: text.id });

    let remaining = api.list_books().expect("books after replacement");
    assert_eq!(
        remaining.len(),
        2,
        "the text Book and the detached old recording"
    );
    let narration = api
        .narration(text.id)
        .expect("text narration")
        .expect("the new narration is attached");
    assert!(!narration.missing);
    assert_eq!(
        api.narration_path(text.id).expect("narration path"),
        Some("Shelf/Second.m4b".to_owned())
    );
    let detached = remaining
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("the old recording still has a row");
    assert_eq!(
        api.narration_path(detached.id).expect("old narration path"),
        Some("Shelf/First.m4b".to_owned())
    );
}

#[test]
fn an_audio_book_can_find_the_unpaired_text_book() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Audio")
        .file("Audio/voice.m4b")
        .dir("Texts")
        .file("Texts/reading.epub")
        // A second text Book keeps the library ambiguous, so the scan leaves
        // the recording on its own audio-only Book.
        .file("Texts/other.epub");
    api.scan(&source).expect("scan the ambiguous rows");
    let books = api.list_books().expect("books");
    let audio = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("audio Book");

    let candidates = api.text_candidates(audio.id).expect("text candidates");
    assert_eq!(candidates.len(), 2, "both unpaired text Books are offered");
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.title == "reading"),
        "{candidates:?}"
    );
}
