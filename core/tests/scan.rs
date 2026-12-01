mod common;

use std::collections::HashSet;

use common::{FakeDir, database, database_at, drm_m4b, epub_with, minimal_mp3, mp3_duration_ms};
use pocketlibrary_core::{BookFormat, NarrationShape, ReadingStatus, ScanIssueReason};

#[test]
fn an_empty_folder_keeps_the_grant_and_shows_no_books() {
    let (_dir, api) = database();

    let report = api.scan(&FakeDir::new()).expect("scan empty folder");

    assert_eq!(report.total, 0);
    assert_eq!(report.added, 0);
    assert_eq!(report.removed, 0);
    assert!(api.list_books().expect("list books").is_empty());
    assert_eq!(api.list_shelves().expect("list shelves").len(), 1);
}

#[test]
fn a_nested_folder_finds_epub_and_pdf_and_ignores_hidden_and_other_files() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .file("sample.epub")
        .file("notes.txt")
        .file(".hidden.epub")
        .dir("Sub")
        .file("Sub/deep.pdf")
        .file("Sub/Novel.EPUB")
        .file("Sub/cover.jpg")
        .dir(".trash")
        .file(".trash/secret.pdf");

    let report = api.scan(&source).expect("scan nested folder");
    let books = api.list_books().expect("list books");

    assert_eq!(report.total, 3);
    assert_eq!(report.added, 3);
    assert_eq!(
        books
            .iter()
            .map(|book| (book.title.as_str(), book.format))
            .collect::<Vec<_>>(),
        vec![
            ("Novel", BookFormat::Epub),
            ("deep", BookFormat::Pdf),
            ("sample", BookFormat::Epub),
        ]
    );

    let shelves = api.list_shelves().expect("list shelves");
    assert_eq!(shelves.len(), 1);
    assert_eq!(
        books.iter().map(|book| book.slot_index).collect::<Vec<_>>(),
        vec![Some(0), Some(1), Some(2)]
    );
    assert!(
        books
            .iter()
            .all(|book| book.reading_status == ReadingStatus::Unread),
        "a fresh scan leaves books unread"
    );
}

#[test]
fn a_new_file_on_rescan_is_added_and_placed() {
    let (_dir, api) = database();

    api.scan(&FakeDir::new().file("first.epub"))
        .expect("first scan");

    let report = api
        .scan(&FakeDir::new().file("first.epub").file("second.pdf"))
        .expect("second scan");
    let books = api.list_books().expect("list books");

    assert_eq!(report.total, 2);
    assert_eq!(report.added, 1);
    assert_eq!(report.removed, 0);
    assert_eq!(books.len(), 2);
    assert_eq!(books[1].title, "second");
    assert_eq!(books[1].slot_index, Some(1));
    assert_eq!(books[1].shelf_id, books[0].shelf_id);
}

#[test]
fn a_removed_file_becomes_finished_and_its_record_is_kept() {
    let (_dir, api) = database();
    api.scan(&FakeDir::new().file("stays.epub").file("leaves.pdf"))
        .expect("first scan");
    let before = api.list_books().expect("list before");
    let leaving_id = before
        .iter()
        .find(|book| book.title == "leaves")
        .expect("leaving book")
        .id;

    let report = api
        .scan(&FakeDir::new().file("stays.epub"))
        .expect("second scan");
    let after = api.list_books().expect("list after");

    assert_eq!(report.removed, 1);
    assert_eq!(after.len(), 2, "the record is never deleted");
    let leaving = after
        .iter()
        .find(|book| book.id == leaving_id)
        .expect("finished book is still present");
    assert_eq!(leaving.reading_status, ReadingStatus::Finished);
    assert!(leaving.shelf_id.is_some(), "its spine is still placed");
    let staying = after
        .iter()
        .find(|book| book.title == "stays")
        .expect("staying book");
    assert_eq!(staying.reading_status, ReadingStatus::Unread);
}

#[test]
fn rescanning_twice_is_idempotent() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .file("one.epub")
        .dir("nested")
        .file("nested/two.pdf");

    let first = api.scan(&source).expect("first scan");
    let second = api.scan(&source).expect("second scan");

    assert_eq!(first.total, 2);
    assert_eq!(second.total, 2);
    assert_eq!(second.added, 0);
    assert_eq!(second.removed, 0);
    assert!(second.skipped.is_empty());
    assert_eq!(api.list_books().expect("list books").len(), 2);
    assert_eq!(api.list_shelves().expect("list shelves").len(), 1);
}

#[test]
fn a_missing_folder_reports_a_reconnect_worthy_error() {
    let (_dir, api) = database();

    let error = api
        .scan(&FakeDir::missing())
        .expect_err("missing folder must fail");

    assert_eq!(error.code, "library_unavailable");
    assert!(
        api.list_books().expect("catalog still opens").is_empty(),
        "the catalog is kept, not wiped"
    );
}

#[test]
fn a_failed_subfolder_aborts_without_touching_existing_books() {
    let (_dir, api) = database();
    api.scan(
        &FakeDir::new()
            .dir("Good")
            .file("Good/keep.epub")
            .dir("Broken")
            .file("Broken/lost.pdf"),
    )
    .expect("first scan");
    let before = api.list_books().expect("list before");

    let broken = FakeDir::new()
        .dir("Good")
        .file("Good/keep.epub")
        .failing_dir("Broken");
    let error = api
        .scan(&broken)
        .expect_err("a failed subtree must abort the scan");

    assert_eq!(error.code, "library_unavailable");
    assert!(
        !error.message.contains("Broken"),
        "the wire message must not carry a path fragment"
    );
    let after = api.list_books().expect("list after");
    assert_eq!(after.len(), before.len(), "no book is dropped");
    assert!(
        after
            .iter()
            .all(|book| book.reading_status == ReadingStatus::Unread),
        "a partial tree must not mark books finished"
    );
}

#[test]
fn an_overdeep_tree_aborts_instead_of_returning_a_partial_scan() {
    let (_dir, api) = database();
    let mut source = FakeDir::new();
    let mut path = String::new();
    for depth in 0..66 {
        let name = format!("level-{depth}");
        path = if path.is_empty() {
            name
        } else {
            format!("{path}/{name}")
        };
        source = source.dir(&path);
    }

    let error = api
        .scan(&source)
        .expect_err("depth limit must abort the scan");

    assert_eq!(error.code, "library_unavailable");
    assert!(api.list_books().expect("list books").is_empty());
}

#[test]
fn a_second_removal_scan_reports_nothing_and_keeps_progress() {
    let (_dir, _path, api) = database_at();
    api.scan(&FakeDir::new().file("keep.epub").file("leave.pdf"))
        .expect("first scan");
    let leaving_id = api
        .list_books()
        .expect("list before")
        .into_iter()
        .find(|book| book.title == "leave")
        .expect("leaving book")
        .id;
    api.set_reading_state(leaving_id, ReadingStatus::Reading, 0.42, None)
        .expect("seed progress");

    let first_removal = api
        .scan(&FakeDir::new().file("keep.epub"))
        .expect("removal scan");
    assert_eq!(first_removal.removed, 1);

    let state = api.reading_state(leaving_id).expect("reading state");
    assert_eq!(state.status, ReadingStatus::Finished);
    assert_eq!(state.status_source, "manual", "status_source is preserved");
    assert_eq!(state.progress, 0.42, "progress is preserved");

    let second_removal = api
        .scan(&FakeDir::new().file("keep.epub"))
        .expect("second removal scan");
    assert_eq!(
        second_removal.removed, 0,
        "a finished book is not removed twice"
    );

    let state = api.reading_state(leaving_id).expect("reading state");
    assert_eq!(state.status, ReadingStatus::Finished);
    assert_eq!(state.status_source, "manual");
    assert_eq!(state.progress, 0.42);
}

#[test]
fn renaming_a_file_keeps_one_book_with_its_labels_progress_and_locator() {
    let (_dir, _path, api) = database_at();
    let source = FakeDir::new().file("old name.epub");
    api.scan(&source).expect("first scan");
    let before = api.list_books().expect("list before");
    let id = before[0].id;
    api.set_reading_state(id, ReadingStatus::Reading, 0.66, Some(r#"{"page":3}"#))
        .expect("seed state");
    let label = api.create_label("Gothic", "#6e2630").expect("create label");
    api.attach_label(id, label.id).expect("attach label");

    let renamed = FakeDir::new()
        .dir("shelf")
        .file_with("shelf/new name.epub", source.bytes("old name.epub"));
    let report = api.scan(&renamed).expect("renamed scan");
    let after = api.list_books().expect("list after");

    assert_eq!(report.added, 0, "a rename is not a new book");
    assert_eq!(report.removed, 0, "a rename is not a removal");
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, id, "identity survives the move");
    assert_eq!(after[0].reading_status, ReadingStatus::Reading);

    let state = api.reading_state(id).expect("reading state");
    assert_eq!(state.progress, 0.66);
    assert_eq!(state.locator.as_deref(), Some(r#"{"page":3}"#));
    let labels = api.labels_for_book(id).expect("labels after rename");
    assert_eq!(labels, vec![label]);
}

#[test]
fn identical_bytes_at_two_paths_produce_one_book() {
    let (_dir, _path, api) = database_at();
    let bytes = common::minimal_epub("same book");
    let source = FakeDir::new()
        .file_with("first.epub", bytes.clone())
        .dir("nested")
        .file_with("nested/copy.epub", bytes);

    let report = api.scan(&source).expect("scan duplicates");

    assert_eq!(report.added, 1);
    assert_eq!(report.duplicates, 1);
    assert_eq!(api.list_books().expect("list books").len(), 1);
    assert_eq!(report.total, 1);

    // Re-importing the same bytes again is still rejected.
    let again = api.scan(&source).expect("rescan duplicates");
    assert_eq!(again.added, 0);
    assert_eq!(again.duplicates, 1);
    assert_eq!(api.list_books().expect("list books").len(), 1);
}

#[test]
fn a_rescan_repairs_a_truncated_title_without_touching_normal_titles() {
    let (_dir, db_path, api) = database_at();
    let filename = "Alex North - The Whisper Man ebook (2019).epub";
    let source = FakeDir::new()
        .file_with(
            filename,
            epub_with(
                "whisper-man",
                &["<dc:title>MAN</dc:title>".to_owned()],
                None,
            ),
        )
        .file_with(
            "normal.epub",
            epub_with(
                "normal-book",
                &["<dc:title>The Dispossessed</dc:title>".to_owned()],
                None,
            ),
        );
    api.scan(&source).expect("first scan");

    // Simulate a catalog written by an older version that kept the truncated
    // embedded title even though the filename already carried the full one.
    {
        let conn = rusqlite::Connection::open(&db_path).expect("open catalog directly");
        let changed = conn
            .execute("UPDATE books SET title = 'MAN' WHERE path = ?1", [filename])
            .expect("seed legacy title");
        assert_eq!(changed, 1);
    }

    let report = api.scan(&source).expect("repair scan");
    let books = api.list_books().expect("list books");

    assert_eq!(report.added, 0);
    assert_eq!(report.relinked, 0);
    assert!(
        books.iter().any(|book| book.title == "The Whisper Man"),
        "the rescan replaces the truncated title: {books:?}"
    );
    assert!(
        books.iter().any(|book| book.title == "The Dispossessed"),
        "a normal embedded title is left alone"
    );
    assert!(
        books.iter().all(|book| book.title != "MAN"),
        "no truncated title survives: {books:?}"
    );
}

#[test]
fn an_unchanged_rescan_reads_only_quick_keys_not_whole_files() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .file("quick.epub")
        .dir("nested")
        .file("nested/other.pdf");
    api.scan(&source).expect("first scan");
    assert!(
        source.full_reads() >= 2,
        "the first scan reads new files to hash and parse them"
    );

    source.reset_full_reads();
    let report = api.scan(&source).expect("rescan");
    assert_eq!(source.full_reads(), 0, "unchanged files are not read whole");
    assert_eq!(report.added, 0);
    assert_eq!(report.removed, 0);
    assert_eq!(report.duplicates, 0);
    assert_eq!(api.list_books().expect("list books").len(), 2);
}

#[test]
fn a_malformed_file_is_skipped_with_a_reason_and_does_not_abort_the_scan() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .file("good.epub")
        .file_with("broken.epub", b"this is not a zip".to_vec())
        .file_with("broken.pdf", b"%PDF-1.4 truncated".to_vec())
        .file("good.pdf");

    let report = api
        .scan(&source)
        .expect("a bad file must not abort the scan");

    assert_eq!(report.added, 2);
    assert_eq!(report.skipped.len(), 2);
    let reasons: HashSet<_> = report
        .skipped
        .iter()
        .map(|issue| (issue.name.as_str(), issue.reason.code()))
        .collect();
    assert_eq!(
        reasons,
        HashSet::from([
            ("broken.epub", "invalid_epub"),
            ("broken.pdf", "invalid_pdf"),
        ])
    );
    assert!(
        report.skipped.iter().all(|issue| !issue.name.contains('/')),
        "scan issues carry a name, never a path"
    );
    let titles: Vec<_> = api
        .list_books()
        .expect("list books")
        .into_iter()
        .map(|book| book.title)
        .collect();
    assert_eq!(titles, vec!["good", "good"]);
}

#[test]
fn an_m4b_lands_as_an_audiobook_with_its_narration() {
    let (_dir, api) = database();

    let report = api
        .scan(&FakeDir::new().file("The Hound.m4b"))
        .expect("scan an audiobook");
    let books = api.list_books().expect("list books");

    assert_eq!(report.added, 1);
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].format, BookFormat::Audio);
    assert_eq!(books[0].title, "The Hound");
    assert_eq!(books[0].slot_index, Some(0), "an audiobook is shelved");

    let narration = api
        .narration(books[0].id)
        .expect("read narration")
        .expect("the book has a narration");
    assert_eq!(narration.shape, NarrationShape::M4b);
    assert_eq!(narration.duration_ms, Some(5_400_000));
    assert!(!narration.missing);
}

#[test]
fn a_single_m4b_container_reports_its_chapter_atoms() {
    let (_dir, api) = database();
    let chapters = [
        ("The Hound", 0u64),
        ("The Curse", 1_800_000u64),
        ("The Stapletons", 3_600_000u64),
    ];
    let bytes = common::m4b_with_chapters("hound", 5_400_000, &chapters);

    api.scan(&FakeDir::new().file_with("The Hound.m4b", bytes))
        .expect("scan a chaptered audiobook");
    let book = api.list_books().expect("books").remove(0);
    let narration = api
        .narration(book.id)
        .expect("read narration")
        .expect("narration");

    assert_eq!(narration.chapters.len(), 3);
    assert_eq!(narration.chapters[0].title, "The Hound");
    assert_eq!(narration.chapters[0].start_ms, 0);
    assert_eq!(narration.chapters[0].duration_ms, 1_800_000);
    assert_eq!(narration.chapters[1].start_ms, 1_800_000);
    assert_eq!(narration.chapters[1].duration_ms, 1_800_000);
    assert_eq!(narration.chapters[2].title, "The Stapletons");
    assert_eq!(narration.chapters[2].start_ms, 3_600_000);
    assert_eq!(
        narration.chapters[2].duration_ms, 1_800_000,
        "the last mark ends at the container's duration"
    );
}

#[test]
fn an_m4a_is_a_narration_too() {
    let (_dir, api) = database();

    api.scan(&FakeDir::new().file("chapters.m4a"))
        .expect("scan an m4a");
    let books = api.list_books().expect("list books");
    let narration = api
        .narration(books[0].id)
        .expect("read narration")
        .expect("narration");

    assert_eq!(narration.shape, NarrationShape::M4a);
}

#[test]
fn a_drm_container_is_refused_with_its_own_reason() {
    let (_dir, api) = database();

    let report = api
        .scan(&FakeDir::new().file("Audible.aax"))
        .expect("scan a DRM'd file");

    assert!(api.list_books().expect("list books").is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, ScanIssueReason::DrmProtected);
}

#[test]
fn an_encrypted_m4b_is_refused_before_it_lands() {
    let (_dir, api) = database();

    let report = api
        .scan(&FakeDir::new().file_with("Secret.m4b", drm_m4b("secret")))
        .expect("scan an encrypted container");

    assert!(api.list_books().expect("list books").is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, ScanIssueReason::DrmProtected);
}

#[test]
fn a_broken_audio_container_is_refused_as_invalid_audio() {
    let (_dir, api) = database();

    let report = api
        .scan(&FakeDir::new().file_with("broken.m4b", b"not a container".to_vec()))
        .expect("scan a broken container");

    assert!(api.list_books().expect("list books").is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, ScanIssueReason::InvalidAudio);
}

#[test]
fn a_folder_of_mp3s_is_one_book_with_chapters_in_natural_order() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("The Hound")
        .file_with("The Hound/1.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/2.mp3", minimal_mp3("two", 3))
        .file_with("The Hound/10.mp3", minimal_mp3("ten", 5));

    let report = api.scan(&source).expect("scan an mp3 set");
    let books = api.list_books().expect("list books");

    assert_eq!(report.added, 1, "a folder is one Book, not one per file");
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].format, BookFormat::Audio);
    assert_eq!(books[0].title, "The Hound");
    assert_eq!(books[0].slot_index, Some(0), "the set is shelved once");

    let narration = api
        .narration(books[0].id)
        .expect("read narration")
        .expect("the set is a narration");
    assert_eq!(narration.shape, NarrationShape::Mp3Set);
    assert_eq!(narration.duration_ms, Some(mp3_duration_ms(10)));
    assert_eq!(
        narration
            .chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect::<Vec<_>>(),
        vec!["1", "2", "10"],
        "1 < 2 < 10, never lexicographic"
    );
    assert_eq!(
        narration
            .chapters
            .iter()
            .map(|chapter| (chapter.start_ms, chapter.duration_ms))
            .collect::<Vec<_>>(),
        vec![
            (0, mp3_duration_ms(2)),
            (mp3_duration_ms(2), mp3_duration_ms(3)),
            (mp3_duration_ms(5), mp3_duration_ms(5)),
        ]
    );
}

#[test]
fn renaming_the_set_or_its_folder_keeps_the_same_book() {
    let (_dir, api) = database();
    let before = FakeDir::new()
        .dir("Old Name")
        .file_with("Old Name/01.mp3", minimal_mp3("one", 2))
        .file_with("Old Name/02.mp3", minimal_mp3("two", 3));
    api.scan(&before).expect("first scan");
    let first = api.list_books().expect("list before");
    assert_eq!(first.len(), 1);
    let book_id = first[0].id;
    let narration_hash = api
        .narration(book_id)
        .expect("narration")
        .expect("a set")
        .chapters
        .len();
    assert_eq!(narration_hash, 2);

    let renamed = FakeDir::new()
        .dir("New Name")
        .file_with("New Name/Chapter 01.mp3", minimal_mp3("one", 2))
        .file_with("New Name/Chapter 02.mp3", minimal_mp3("two", 3));
    let report = api.scan(&renamed).expect("renamed scan");
    let after = api.list_books().expect("list after");

    assert_eq!(report.added, 0, "a rename is not a new book");
    assert_eq!(report.removed, 0, "a rename is not a removal");
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, book_id, "the set keeps its identity");
    let narration = api
        .narration(book_id)
        .expect("narration")
        .expect("still a set");
    assert_eq!(
        narration
            .chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Chapter 01", "Chapter 02"]
    );
}

#[test]
fn adding_or_removing_a_chapter_updates_the_same_book() {
    let (_dir, api) = database();
    let two = FakeDir::new()
        .dir("The Hound")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/02.mp3", minimal_mp3("two", 3));
    api.scan(&two).expect("first scan");
    let book_id = api.list_books().expect("list books")[0].id;

    let three = FakeDir::new()
        .dir("The Hound")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/02.mp3", minimal_mp3("two", 3))
        .file_with("The Hound/03.mp3", minimal_mp3("three", 4));
    let added = api.scan(&three).expect("scan with one more chapter");
    let books = api.list_books().expect("list after add");
    assert_eq!(added.added, 0, "a new chapter is not a new Book");
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, book_id);
    let narration = api.narration(book_id).expect("narration").expect("a set");
    assert_eq!(narration.chapters.len(), 3);
    assert_eq!(narration.duration_ms, Some(mp3_duration_ms(9)));

    let one_removed = FakeDir::new()
        .dir("The Hound")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/03.mp3", minimal_mp3("three", 4));
    let removed = api.scan(&one_removed).expect("scan after removal");
    let books = api.list_books().expect("list after removal");
    assert_eq!(removed.added, 0);
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, book_id);
    let narration = api.narration(book_id).expect("narration").expect("a set");
    assert_eq!(
        narration
            .chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect::<Vec<_>>(),
        vec!["01", "03"]
    );
    assert_eq!(narration.duration_ms, Some(mp3_duration_ms(6)));
}

#[test]
fn an_empty_or_mixed_unsupported_folder_is_refused() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Empty")
        .dir("Mixed")
        .file_with("Mixed/01.mp3", minimal_mp3("one", 2))
        .file_with("Mixed/02.flac", b"not an mp3".to_vec())
        .dir("Lossless")
        .file_with("Lossless/book.flac", b"still not an mp3".to_vec());

    let report = api
        .scan(&source)
        .expect("a refused folder must not abort the scan");

    assert!(api.list_books().expect("list books").is_empty());
    let reasons: HashSet<_> = report
        .skipped
        .iter()
        .map(|issue| (issue.name.as_str(), issue.reason.code()))
        .collect();
    assert_eq!(
        reasons,
        HashSet::from([
            ("Empty", "no_audio"),
            ("Mixed", "mixed_unsupported"),
            ("02.flac", "unsupported_audio"),
            ("book.flac", "unsupported_audio"),
        ])
    );
}

#[test]
fn rescanning_an_mp3_set_is_idempotent_and_reads_no_bytes() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("The Hound")
        .file_with("The Hound/1.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/2.mp3", minimal_mp3("two", 3))
        .file_with("The Hound/10.mp3", minimal_mp3("ten", 5));
    api.scan(&source).expect("first scan");
    let before = api.list_books().expect("list before");
    let narration = api
        .narration(before[0].id)
        .expect("narration")
        .expect("a set")
        .clone();

    source.reset_full_reads();
    let report = api.scan(&source).expect("rescan");
    let after = api.list_books().expect("list after");

    assert_eq!(report.added, 0);
    assert_eq!(report.removed, 0);
    assert_eq!(report.duplicates, 0);
    assert_eq!(source.full_reads(), 0, "the set quick key skips the reads");
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(
        api.narration(before[0].id).expect("narration"),
        Some(narration)
    );
}

#[test]
fn an_mp3_set_beside_its_epub_pairs_like_a_single_recording() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/02.mp3", minimal_mp3("two", 3));

    api.scan(&source).expect("scan a paired set");
    let books = api.list_books().expect("list books");

    assert_eq!(books.len(), 1, "the set belongs to the EPUB Book");
    assert_eq!(books[0].format, BookFormat::Epub);
    let narration = api
        .narration(books[0].id)
        .expect("narration")
        .expect("the EPUB carries the set");
    assert_eq!(narration.shape, NarrationShape::Mp3Set);
    assert_eq!(narration.chapters.len(), 2);
}

#[test]
fn the_only_unpaired_text_book_takes_a_mismatched_narration() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Texts")
        .file_with(
            "Texts/reading.epub",
            epub_with(
                "hound-text",
                &[
                    "<dc:title>The Hound of the Baskervilles</dc:title>".to_owned(),
                    "<dc:creator>Arthur Conan Doyle</dc:creator>".to_owned(),
                ],
                None,
            ),
        )
        .dir("Recordings")
        .file("Recordings/Dune.m4b");

    api.scan(&source)
        .expect("scan one text Book and one recording");
    let books = api.list_books().expect("list books");

    assert_eq!(books.len(), 1, "the only text Book takes the narration");
    assert_eq!(books[0].format, BookFormat::Epub);
    assert_eq!(books[0].title, "The Hound of the Baskervilles");
    assert!(
        api.narration(books[0].id)
            .expect("read narration")
            .is_some(),
        "the pairing is the default even when the titles differ"
    );
}

#[test]
fn two_unpaired_text_books_take_no_narration() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Texts")
        .file("Texts/first.epub")
        .file("Texts/second.epub")
        .dir("Recordings")
        .file("Recordings/Dune.m4b");

    api.scan(&source).expect("scan an ambiguous library");
    let books = api.list_books().expect("list books");

    assert_eq!(books.len(), 3, "two readings and the audio-only Book");
    let audio = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("the narration stands alone");
    assert!(api.narration(audio.id).expect("read narration").is_some());
    for book in books.iter().filter(|book| book.format == BookFormat::Epub) {
        assert!(
            api.narration(book.id).expect("read narration").is_none(),
            "more than one candidate pairs nothing"
        );
    }
}

#[test]
fn a_label_or_a_position_on_the_audio_row_blocks_the_only_candidate_pair() {
    let (_dir, api) = database();
    let audio_only = FakeDir::new().dir("Recordings").file("Recordings/Dune.m4b");
    api.scan(&audio_only).expect("scan the recording alone");
    let audio = api.list_books().expect("books")[0].clone();
    assert_eq!(audio.format, BookFormat::Audio);
    let label = api.create_label("Keep me", "#6e2630").expect("label");
    api.attach_label(audio.id, label.id)
        .expect("label the audio row");
    api.set_reading_state(audio.id, ReadingStatus::Reading, 0.2, Some("locator"))
        .expect("give the audio row a position");

    let both = FakeDir::new()
        .dir("Recordings")
        .file("Recordings/Dune.m4b")
        .dir("Texts")
        .file("Texts/other.epub");
    api.scan(&both).expect("scan the reading file beside it");
    let books = api.list_books().expect("books after the text arrived");

    assert_eq!(books.len(), 2, "extras on the audio row wait for the Flip");
    let audio = books
        .iter()
        .find(|book| book.format == BookFormat::Audio)
        .expect("the recording keeps its Book");
    assert!(api.narration(audio.id).expect("narration").is_some());
    assert_eq!(
        api.labels_for_book(audio.id).expect("labels"),
        vec![label],
        "the label was never merged away"
    );
    let text = books
        .iter()
        .find(|book| book.format == BookFormat::Epub)
        .expect("the text Book");
    assert!(api.narration(text.id).expect("narration").is_none());
}

#[test]
fn the_only_candidate_pair_can_be_unpaired_and_stays_unpaired() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Texts")
        .file("Texts/reading.epub")
        .dir("Recordings")
        .file("Recordings/Dune.m4b");

    api.scan(&source).expect("scan a mismatched pair");
    let books = api.list_books().expect("books");
    assert_eq!(books.len(), 1, "the only candidate pairs by default");
    let text_id = books[0].id;

    let audio_id = api.unpair_narration(text_id).expect("unpair the narration");
    let after = api.scan(&source).expect("rescan after unpair");
    let books = api.list_books().expect("books after the rescan");

    assert_eq!(after.added, 0);
    assert_eq!(after.removed, 0);
    assert_eq!(
        books.len(),
        2,
        "an explicit unpair is not undone by the scan"
    );
    assert!(
        api.narration(text_id).expect("text narration").is_none(),
        "the text Book stays unpaired"
    );
    assert!(
        api.narration(audio_id).expect("audio narration").is_some(),
        "the recording stays on its own Book"
    );
}

#[test]
fn a_missing_narration_leaves_the_book_and_clears_when_it_returns() {
    let (_dir, api) = database();
    let complete = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub")
        .file("The Hound/The Hound.m4b");

    api.scan(&complete).expect("scan a paired book");
    let paired = api.list_books().expect("list books");
    assert_eq!(paired.len(), 1);
    let book_id = paired[0].id;
    assert_eq!(paired[0].format, BookFormat::Epub);
    assert!(
        !api.narration(book_id)
            .expect("narration")
            .expect("a narration")
            .missing
    );

    // The recording leaves; the reading file stays. The Book stays on the
    // shelf, keeps its reading status and says the narration is missing.
    let text_only = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub");
    let report = api.scan(&text_only).expect("scan without the recording");
    assert_eq!(report.added, 0);
    assert_eq!(
        report.removed, 0,
        "a missing narration is not a removed Book"
    );
    let books = api.list_books().expect("books after the recording left");
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, book_id);
    assert_ne!(
        books[0].reading_status,
        ReadingStatus::Finished,
        "the reading file is still here"
    );
    let missing = api
        .narration(book_id)
        .expect("narration")
        .expect("the narration row stays");
    assert!(missing.missing, "Listen is disabled while it is missing");

    // Both files gone: now the Book itself is finished, per the glossary.
    let report = api.scan(&FakeDir::new()).expect("scan an empty folder");
    assert_eq!(report.removed, 1);
    assert_eq!(
        api.list_books().expect("books after both left")[0].reading_status,
        ReadingStatus::Finished
    );

    // Turning the files back on is enough; no repair action is needed.
    let report = api.scan(&complete).expect("scan the files back");
    assert_eq!(report.added, 0, "the returning recording is not a new Book");
    assert_eq!(report.relinked, 0, "the Book never lost its path");
    assert_eq!(api.list_books().expect("books after return").len(), 1);
    assert!(
        !api.narration(book_id)
            .expect("narration")
            .expect("the pair survived")
            .missing,
        "returning the files clears missing by itself"
    );
}

#[test]
fn deleting_a_paired_book_lists_every_file_and_leaves_no_orphan_rows() {
    let (_dir, path, api) = database_at();
    let source = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/02.mp3", minimal_mp3("two", 3));
    api.scan(&source).expect("scan a paired set");

    let book = api.list_books().expect("books")[0].clone();
    assert_eq!(book.format, BookFormat::Epub);
    let label = api.create_label("Gothic", "#6e2630").expect("label");
    api.attach_label(book.id, label.id).expect("attach label");
    api.set_reading_state(book.id, ReadingStatus::Reading, 0.4, Some("locator"))
        .expect("position");
    api.add_bookmark(book.id, r#"{"cfi":"epubcfi(/6/2!)"}"#)
        .expect("bookmark");

    assert_eq!(
        api.book_files(book.id).expect("every file of the Book"),
        vec![
            "The Hound/The Hound.epub".to_owned(),
            "The Hound/01.mp3".to_owned(),
            "The Hound/02.mp3".to_owned(),
        ],
        "Delete sees the reading file and every chapter of the set"
    );

    api.delete_book(book.id).expect("delete the Book");
    assert!(api.list_books().expect("books after delete").is_empty());
    assert!(
        api.narration(book.id).expect("narration lookup").is_none(),
        "the narration row went with its Book"
    );

    let conn = rusqlite::Connection::open(path).expect("open test database");
    for table in ["narrations", "reading_state", "book_labels", "annotations"] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("count child rows");
        assert_eq!(count, 0, "{table} must not keep an orphan row");
    }
    assert_eq!(
        api.list_labels().expect("labels").len(),
        1,
        "the label itself stays"
    );
}

#[test]
fn deleting_a_single_file_narration_lists_its_one_file() {
    let (_dir, api) = database();
    api.scan(&FakeDir::new().file("The Hound.m4b"))
        .expect("scan an audiobook");
    let book = api.list_books().expect("books")[0].clone();

    assert_eq!(
        api.book_files(book.id).expect("files"),
        vec!["The Hound.m4b".to_owned()],
        "the Book path and the narration path are the same file, listed once"
    );
}

#[test]
fn loose_parts_with_a_marker_are_one_narration() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .file_with("Dune Part 1.mp3", minimal_mp3("one", 2))
        .file_with("Dune Part 2.mp3", minimal_mp3("two", 3));

    api.scan(&source).expect("scan loose parts");
    let books = api.list_books().expect("books");

    assert_eq!(books.len(), 1, "two parts are one Book, not two");
    assert_eq!(books[0].format, BookFormat::Audio);
    assert_eq!(books[0].title, "Dune");
    let narration = api
        .narration(books[0].id)
        .expect("narration")
        .expect("a loose set");
    assert_eq!(narration.shape, NarrationShape::Mp3Set);
    let titles: Vec<&str> = narration
        .chapters
        .iter()
        .map(|chapter| chapter.title.as_str())
        .collect();
    assert_eq!(titles, vec!["Dune Part 1", "Dune Part 2"]);
}

#[test]
fn a_lone_part_stays_one_book() {
    let (_dir, api) = database();
    let source = FakeDir::new().file_with("Dune Part 1.mp3", minimal_mp3("one", 2));

    api.scan(&source).expect("scan a lone part");
    let books = api.list_books().expect("books");

    assert_eq!(books.len(), 1);
    let narration = api
        .narration(books[0].id)
        .expect("narration")
        .expect("a narration of one chapter");
    assert_eq!(narration.chapters.len(), 1);
}

#[test]
fn an_audio_only_book_has_no_alignment_source() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("Recording")
        .file_with("Recording/01.mp3", minimal_mp3("one", 2));

    api.scan(&source).expect("scan an audio-only Book");
    let book = api.list_books().expect("books").remove(0);
    assert_eq!(book.format, BookFormat::Audio);

    // An audio-only Book has no text to align against. Queuing it read the
    // whole recording as the text and refused a 1.2 GB narration as too large.
    assert!(
        api.alignment_source(book.id)
            .expect("alignment source")
            .is_none(),
        "an audio-only Book is never an alignment job"
    );
}

#[test]
fn a_paired_text_book_still_has_an_alignment_source() {
    let (_dir, api) = database();
    let source = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/02.mp3", minimal_mp3("two", 3));

    api.scan(&source).expect("scan a paired set");
    let book = api.list_books().expect("books").remove(0);
    assert_eq!(book.format, BookFormat::Epub);
    assert!(
        api.alignment_source(book.id)
            .expect("alignment source")
            .is_some(),
        "the text Book is the job"
    );
}
