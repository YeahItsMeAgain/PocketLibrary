//! Migration tests, split from `migrations.rs` to keep that file readable.

use super::*;

/// Build the exact schema M6 left behind: version 2 plus every later batch.
fn version_six(conn: &Connection) {
    conn.execute_batch(SCHEMA_V2).expect("version-two schema");
    conn.execute_batch(MIGRATE_V2_TO_V3)
        .expect("downloads rebuild");
    conn.execute_batch(MIGRATE_V3_TO_V4).expect("mirror column");
    conn.execute_batch(MIGRATE_V4_TO_V5)
        .expect("enrichment rebuild");
    conn.execute_batch(MIGRATE_V5_TO_V6)
        .expect("spine style column");
    conn.pragma_update(None, "user_version", 6)
        .expect("mark as version six");
}

/// The exact schema M8 left behind: every batch through the download phase.
fn version_eight(conn: &Connection) {
    version_six(conn);
    conn.execute_batch(MIGRATE_V6_TO_V7).expect("spine rebuild");
    conn.execute_batch(MIGRATE_V7_TO_V8)
        .expect("download phase");
    conn.pragma_update(None, "user_version", 8)
        .expect("mark as version eight");
}

/// Version 8 plus books the shelf-object test can anchor against. Each entry is
/// (content hash, title, authors, added_at) and lands on the first shelf.
pub(super) fn version_eight_with_books(conn: &Connection, books: &[(&str, &str, &[&str], i64)]) {
    version_eight(conn);
    for (hash, title, authors, added_at) in books {
        let authors_json =
            serde_json::to_string(&authors.iter().map(|s| s.to_string()).collect::<Vec<_>>())
                .expect("authors json");
        conn.execute(
            "INSERT INTO books (content_hash, path, format, title, authors, added_at)
                 VALUES (?1, ?2, 'epub', ?3, ?4, ?5)",
            rusqlite::params![hash, format!("{title}.epub"), title, authors_json, added_at],
        )
        .expect("insert book");
    }
}

#[test]
fn version_nine_adds_audio_books_and_narrations() {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    version_eight(&conn);
    conn.execute(
        "INSERT INTO books (content_hash, path, format, title, authors, added_at)
             VALUES ('hash', 'book.epub', 'epub', 'A Book', '[]', 1)",
        [],
    )
    .expect("insert a text book before the migration");

    migrate(&mut conn).expect("migrate eight to nine");

    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read version");
    assert_eq!(version, SCHEMA_VERSION);

    let format: String = conn
        .query_row(
            "SELECT format FROM books WHERE content_hash = 'hash'",
            [],
            |row| row.get(0),
        )
        .expect("the existing book survives");
    assert_eq!(format, "epub");

    conn.execute(
        "INSERT INTO books (content_hash, path, format, title, authors, added_at)
             VALUES ('audio', 'book.m4b', 'audio', 'A Recording', '[]', 2)",
        [],
    )
    .expect("audio is a valid format");

    let book_id: i64 = conn
        .query_row(
            "SELECT id FROM books WHERE content_hash = 'audio'",
            [],
            |row| row.get(0),
        )
        .expect("audio book id");
    conn.execute(
        "INSERT INTO narrations (book_id, path, content_hash, shape, duration_ms, added_at)
             VALUES (?1, 'book.m4b', 'audio', 'm4b', 5400000, 2)",
        [book_id],
    )
    .expect("insert a narration");

    let chapters: String = conn
        .query_row(
            "SELECT chapters FROM narrations WHERE book_id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .expect("read chapters");
    assert_eq!(chapters, "[]", "a container starts without chapter marks");

    conn.execute(
        "INSERT INTO narrations (book_id, path, content_hash, shape, added_at)
             VALUES (?1, 'other.m4b', 'other', 'm4b', 3)",
        [book_id],
    )
    .expect_err("a book has at most one narration");

    conn.execute("DELETE FROM books WHERE id = ?1", [book_id])
        .expect("delete the audio book");
    let remaining: i64 = conn
        .query_row("SELECT COUNT(*) FROM narrations", [], |row| row.get(0))
        .expect("count narrations");
    assert_eq!(remaining, 0, "deleting a book removes its narration");
}

#[test]
fn version_seven_gains_the_download_phase_column() {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    version_six(&conn);
    conn.execute_batch(MIGRATE_V6_TO_V7).expect("spine rebuild");
    conn.pragma_update(None, "user_version", 7)
        .expect("mark as version seven");

    migrate(&mut conn).expect("migrate seven to the current version");

    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read version");
    assert_eq!(version, SCHEMA_VERSION);

    conn.execute(
        "INSERT INTO downloads (md5, title, format, created_at, updated_at)
             VALUES ('abc', 'A Book', 'epub', 1, 1)",
        [],
    )
    .expect("insert download");
    let phase: Option<String> = conn
        .query_row("SELECT phase FROM downloads", [], |row| row.get(0))
        .expect("read phase");
    assert_eq!(phase, None, "legacy rows have no phase");

    conn.execute("UPDATE downloads SET phase = 'connecting'", [])
        .expect("connecting is a valid phase");
    conn.execute("UPDATE downloads SET phase = 'guessing'", [])
        .expect_err("unknown phases are rejected");
}

#[test]
fn version_five_gains_the_three_spine_styles() {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    conn.execute_batch(SCHEMA_V2).expect("version-two schema");
    conn.execute_batch(MIGRATE_V2_TO_V3)
        .expect("downloads rebuild");
    conn.execute_batch(MIGRATE_V3_TO_V4).expect("mirror column");
    conn.execute_batch(MIGRATE_V4_TO_V5)
        .expect("enrichment rebuild");
    conn.pragma_update(None, "user_version", 5)
        .expect("mark as version five");

    migrate(&mut conn).expect("migrate to the current version");

    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read version");
    assert_eq!(version, SCHEMA_VERSION);

    conn.execute(
        "INSERT INTO books (content_hash, path, format, title, authors, added_at)
             VALUES ('hash', 'book.epub', 'epub', 'A Book', '[]', 1)",
        [],
    )
    .expect("insert book");
    let style: Option<String> = conn
        .query_row("SELECT spine_style FROM books", [], |row| row.get(0))
        .expect("read style");
    assert_eq!(style, None, "NULL means the Art default");

    conn.execute(
        "UPDATE books SET spine_style = 'art' WHERE content_hash = 'hash'",
        [],
    )
    .expect("art is a valid style");
    conn.execute(
        "UPDATE books SET spine_style = 'cloth' WHERE content_hash = 'hash'",
        [],
    )
    .expect("cloth is a valid style");
    conn.execute(
        "UPDATE books SET spine_style = 'typography' WHERE content_hash = 'hash'",
        [],
    )
    .expect("typography is a valid style");
    conn.execute(
        "UPDATE books SET spine_style = 'wrap' WHERE content_hash = 'hash'",
        [],
    )
    .expect_err("wrap is no longer a valid style");
    conn.execute(
        "UPDATE books SET spine_style = 'full-bleed' WHERE content_hash = 'hash'",
        [],
    )
    .expect_err("full-bleed is no longer a valid style");
    conn.execute(
        "UPDATE books SET spine_style = 'hybrid' WHERE content_hash = 'hash'",
        [],
    )
    .expect_err("unknown styles are rejected");
}

#[test]
fn version_six_migrates_art_and_keeps_styles_and_children() {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    version_six(&conn);

    for (id, style) in [
        (1, Some("wrap")),
        (2, Some("cloth")),
        (3, None),
        (4, Some("full-bleed")),
    ] {
        conn.execute(
            "INSERT INTO books (
                    id, content_hash, path, format, title, authors, added_at,
                    shelf_id, slot_index, spine_style
                 ) VALUES (?1, ?2, ?3, 'epub', ?4, '[]', 1, 1, ?5, ?6)",
            rusqlite::params![
                id,
                format!("hash-{id}"),
                format!("book-{id}.epub"),
                format!("Book {id}"),
                id - 1,
                style
            ],
        )
        .expect("insert pre-migration book");
    }
    conn.execute(
        "INSERT INTO reading_state (book_id, status) VALUES (1, 'reading')",
        [],
    )
    .expect("child reading state");
    conn.execute(
        "INSERT INTO labels (id, name, colour, created_at)
             VALUES (1, 'Read', '#6e2630', 1)",
        [],
    )
    .expect("child label");
    conn.execute(
        "INSERT INTO book_labels (book_id, label_id) VALUES (2, 1)",
        [],
    )
    .expect("book label");

    migrate(&mut conn).expect("migrate six to the current version");

    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read version");
    assert_eq!(version, SCHEMA_VERSION);

    let styles: Vec<Option<String>> = conn
        .prepare("SELECT spine_style FROM books ORDER BY id")
        .expect("prepare styles")
        .query_map([], |row| row.get(0))
        .expect("query styles")
        .collect::<rusqlite::Result<_>>()
        .expect("read styles");
    assert_eq!(
        styles,
        vec![
            Some("art".into()),
            Some("cloth".into()),
            None,
            Some("art".into())
        ],
        "wrap and full-bleed become art; cloth and NULL survive"
    );

    conn.execute(
        "UPDATE books SET spine_style = 'typography' WHERE id = 3",
        [],
    )
    .expect("typography is accepted");
    conn.execute("UPDATE books SET spine_style = 'wrap' WHERE id = 3", [])
        .expect_err("wrap is rejected");
    conn.execute(
        "UPDATE books SET spine_style = 'full-bleed' WHERE id = 3",
        [],
    )
    .expect_err("full-bleed is rejected");
    conn.execute("UPDATE books SET spine_style = 'hybrid' WHERE id = 3", [])
        .expect_err("unknown styles are still rejected");

    let reading: String = conn
        .query_row(
            "SELECT status FROM reading_state WHERE book_id = 1",
            [],
            |row| row.get(0),
        )
        .expect("child reading state survives");
    assert_eq!(reading, "reading");
    let labels: i64 = conn
        .query_row("SELECT COUNT(*) FROM book_labels", [], |row| row.get(0))
        .expect("book label survives");
    assert_eq!(labels, 1);

    // The indices are recreated on the rebuilt table.
    let indices: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND tbl_name = 'books'
                   AND name IN (
                     'idx_books_shelf_slot', 'idx_books_shelf_slot_unique',
                     'idx_books_quick_key', 'idx_books_title'
                   )",
            [],
            |row| row.get(0),
        )
        .expect("read indices");
    assert_eq!(indices, 4);
}

/// The exact schema version 14 left behind: every batch before the split
/// between a page and a voice.
fn version_fourteen(conn: &Connection) {
    version_eight(conn);
    for batch in [
        MIGRATE_V8_TO_V9,
        MIGRATE_V8_TO_V9_POSE,
        MIGRATE_V9_TO_V10,
        MIGRATE_V10_TO_V11,
        SHELF_OBJECT_MIGRATION,
        MIGRATE_V11_TO_V12,
        MIGRATE_V12_TO_V13,
        MIGRATE_V13_TO_V14,
    ] {
        conn.execute_batch(batch).expect("later migration batch");
    }
    conn.pragma_update(None, "user_version", 14)
        .expect("mark as version fourteen");
}

#[test]
fn version_fifteen_splits_the_page_from_the_voice() {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    version_fourteen(&conn);
    conn.execute(
        "INSERT INTO books (id, content_hash, path, format, title, added_at)
             VALUES (1, 'heard', 'heard.m4b', 'audio', 'Heard', 1)",
        [],
    )
    .expect("a listening Book");
    conn.execute(
        "INSERT INTO books (id, content_hash, path, format, title, added_at)
             VALUES (2, 'read', 'read.epub', 'epub', 'Read', 1)",
        [],
    )
    .expect("a reading Book");
    conn.execute(
        "INSERT INTO reading_state (book_id, status, progress, locator)
             VALUES (1, 'reading', 0.4, 'audio:12345')",
        [],
    )
    .expect("a legacy listening row");
    conn.execute(
        "INSERT INTO reading_state (book_id, status, progress, locator)
             VALUES (2, 'reading', 0.2, 'epubcfi(/6/2!/4/2)')",
        [],
    )
    .expect("a reader row");

    migrate(&mut conn).expect("migrate fourteen to fifteen");

    let heard: (Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT locator, audio_position_ms FROM reading_state WHERE book_id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the listening row");
    assert_eq!(heard, (None, Some(12_345)));

    let read: (Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT locator, audio_position_ms FROM reading_state WHERE book_id = 2",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the reader row");
    assert_eq!(
        read,
        (Some("epubcfi(/6/2!/4/2)".to_owned()), None),
        "a reader locator is not turned into audio, and no audio is invented"
    );
}

#[test]
fn version_fourteen_carries_an_acquisition_jacket() {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    migrate(&mut conn).expect("create the current schema");

    conn.execute(
        "INSERT INTO books (content_hash, path, format, title, added_at, cover_source)
             VALUES ('audio-hash', 'book.m4b', 'audio', 'A Recording', 1, 'audiobookbay')",
        [],
    )
    .expect("the acquisition provenance is accepted");

    let cover_url_column: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('downloads') WHERE name = 'cover_url'",
            [],
            |row| row.get(0),
        )
        .expect("read downloads columns");
    assert_eq!(cover_url_column, 1);

    conn.execute(
        "UPDATE books SET cover_source = 'unknown_source' WHERE content_hash = 'audio-hash'",
        [],
    )
    .expect_err("the CHECK still rejects an unknown provenance");
}

/// Build the database exactly as a released build left it at `target`
/// (2..=15): the 0.3.x ladder, with no shelf tables. The shelf branch
/// stapled `book_pose` creation under `version < 9` and `shelf_object`
/// under `version < 11`, so a released database at 9..=15 carries neither
/// table — the shape the 0.4.0 upgrade has to survive.
fn released_upto(conn: &Connection, target: i64) {
    conn.execute_batch(SCHEMA_V2).expect("version-two schema");
    if target >= 3 {
        conn.execute_batch(MIGRATE_V2_TO_V3).expect("v2 to v3");
    }
    if target >= 4 {
        conn.execute_batch(MIGRATE_V3_TO_V4).expect("v3 to v4");
    }
    if target >= 5 {
        conn.execute_batch(MIGRATE_V4_TO_V5).expect("v4 to v5");
    }
    if target >= 6 {
        conn.execute_batch(MIGRATE_V5_TO_V6).expect("v5 to v6");
    }
    if target >= 7 {
        conn.execute_batch(MIGRATE_V6_TO_V7).expect("v6 to v7");
    }
    if target >= 8 {
        conn.execute_batch(MIGRATE_V7_TO_V8).expect("v7 to v8");
    }
    if target >= 9 {
        conn.execute_batch(MIGRATE_V8_TO_V9).expect("v8 to v9");
    }
    if target >= 10 {
        conn.execute_batch(MIGRATE_V9_TO_V10).expect("v9 to v10");
    }
    if target >= 11 {
        conn.execute_batch(MIGRATE_V10_TO_V11).expect("v10 to v11");
    }
    if target >= 12 {
        conn.execute_batch(MIGRATE_V11_TO_V12).expect("v11 to v12");
    }
    if target >= 13 {
        conn.execute_batch(MIGRATE_V12_TO_V13).expect("v12 to v13");
    }
    if target >= 14 {
        conn.execute_batch(MIGRATE_V13_TO_V14).expect("v13 to v14");
    }
    if target >= 15 {
        conn.execute_batch(MIGRATE_V14_TO_V15).expect("v14 to v15");
    }
    conn.pragma_update(None, "user_version", target)
        .expect("stamp the released version");
}

/// Seed a small library a real 0.3.x install would hold: two shelves in
/// the `capacity` era, three shelved books, a label and reading progress.
fn seed_released_library(conn: &Connection) {
    conn.execute(
        "INSERT INTO shelves (ordinal, capacity) VALUES (1, 20), (2, 5)",
        [],
    )
    .expect("second shelf and an empty third shelf");
    for (id, hash, title, authors, shelf, slot) in [
        (1, "hash-alpha", "Alpha", r#"["Ann Author"]"#, 1, 0),
        (
            2,
            "hash-beta",
            "Beta",
            r#"["Bob Writer","Bea Writer"]"#,
            1,
            1,
        ),
        (3, "hash-gamma", "Gamma", r#"[]"#, 2, 0),
    ] {
        conn.execute(
            "INSERT INTO books (id, content_hash, path, format, title, authors,
                                added_at, shelf_id, slot_index)
             VALUES (?1, ?2, ?3, 'epub', ?4, ?5, 1, ?6, ?7)",
            rusqlite::params![
                id,
                hash,
                format!("{title}.epub"),
                title,
                authors,
                shelf,
                slot
            ],
        )
        .expect("seed book");
    }
    conn.execute(
        "INSERT INTO labels (id, name, colour, created_at)
         VALUES (1, 'Read', '#6e2630', 1)",
        [],
    )
    .expect("seed label");
    conn.execute(
        "INSERT INTO book_labels (book_id, label_id) VALUES (1, 1)",
        [],
    )
    .expect("seed book label");
    conn.execute(
        "INSERT INTO reading_state (book_id, status, progress) VALUES (1, 'reading', 0.5)",
        [],
    )
    .expect("seed reading state");
}

fn assert_released_library_preserved(conn: &Connection) {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read version");
    assert_eq!(version, SCHEMA_VERSION);
    let books: Vec<(String, String, i64, i64)> = conn
        .prepare("SELECT title, authors, shelf_id, slot_index FROM books ORDER BY id")
        .expect("prepare books")
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .expect("query books")
        .collect::<rusqlite::Result<_>>()
        .expect("read books");
    assert_eq!(
        books,
        vec![
            ("Alpha".into(), r#"["Ann Author"]"#.into(), 1, 0),
            ("Beta".into(), r#"["Bob Writer","Bea Writer"]"#.into(), 1, 1),
            ("Gamma".into(), r#"[]"#.into(), 2, 0),
        ],
        "books survive with shelf and slot intact"
    );
    let shelves: Vec<i64> = conn
        .prepare("SELECT width_px FROM shelves ORDER BY ordinal")
        .expect("prepare shelves")
        .query_map([], row_to_i64)
        .expect("query shelves")
        .collect::<rusqlite::Result<_>>()
        .expect("read shelves");
    assert_eq!(shelves.len(), 3, "every shelf survives, empty ones too");
    assert!(
        shelves.iter().all(|width| *width > 0),
        "every shelf spends a positive width, got {shelves:?}"
    );
    let capacity: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('shelves') WHERE name = 'capacity'",
            [],
            |row| row.get(0),
        )
        .expect("read capacity presence");
    assert_eq!(capacity, 0, "the slot count is gone at twenty");
    let labels: i64 = conn
        .query_row("SELECT COUNT(*) FROM book_labels", [], |row| row.get(0))
        .expect("count book labels");
    assert_eq!(labels, 1, "labels survive");
    let progress: f64 = conn
        .query_row(
            "SELECT progress FROM reading_state WHERE book_id = 1",
            [],
            |row| row.get(0),
        )
        .expect("reading state survives");
    assert_eq!(progress, 0.5);
}

fn row_to_i64(row: &rusqlite::Row<'_>) -> rusqlite::Result<i64> {
    row.get(0)
}

#[test]
fn released_databases_from_every_version_reach_twenty() {
    // Every released schema (0.3.x shipped 15; 0.1.x shipped 4, 5, 7, 8)
    // and every intermediate dev stamp between them, built with the
    // released ladder only — no shelf tables anywhere.
    for start in 2..=15 {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        released_upto(&conn, start);
        seed_released_library(&conn);
        migrate(&mut conn)
            .unwrap_or_else(|e| panic!("released schema {start} must reach twenty: {e}"));
        assert_released_library_preserved(&conn);
    }
}

/// Build the shelf-branch shape at 16..=19 on top of a released fifteen:
/// width replaces capacity, pose gains its foot, objects stand and gain
/// stacks, then the after-book anchor. Objects are seeded where the
/// shape can hold them.
fn dev_upto(conn: &Connection, target: i64) {
    released_upto(conn, 15);
    seed_released_library(conn);
    if target >= 16 {
        conn.execute_batch(MIGRATE_V15_TO_V16_ADD)
            .expect("width column");
        conn.execute("UPDATE shelves SET width_px = 500", [])
            .expect("give shelves a carried width");
        conn.execute_batch(MIGRATE_V15_TO_V16_DROP)
            .expect("drop capacity");
        conn.execute_batch(MIGRATE_V8_TO_V9_POSE)
            .expect("pose table");
    }
    if target >= 17 {
        conn.execute_batch(MIGRATE_V16_TO_V17).expect("foot column");
    }
    if target >= 18 {
        conn.execute_batch(SHELF_OBJECT_MIGRATION)
            .expect("shelf objects");
        conn.execute_batch(STACK_MIGRATION)
            .expect("stacks and on-top");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'board', NULL, 0, 1)",
            [],
        )
        .expect("board object");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'front', 1, 24, 1)",
            [],
        )
        .expect("front object");
        conn.execute(
            "INSERT INTO stack_member (book_id, stack_id, position) VALUES (2, 1, 1)",
            [],
        )
        .expect("stack member");
    }
    if target >= 19 {
        conn.execute_batch(SHELF_OBJECT_AFTER_MIGRATION)
            .expect("after anchor");
        conn.execute(
            "UPDATE shelf_object SET after_book_id = 2 WHERE depth = 'board'",
            [],
        )
        .expect("stand the board object after a book");
    }
    conn.pragma_update(None, "user_version", target)
        .expect("stamp the dev version");
}

#[test]
fn dev_databases_from_sixteen_to_nineteen_reach_twenty() {
    for start in 16..=19 {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        dev_upto(&conn, start);
        migrate(&mut conn).unwrap_or_else(|e| panic!("dev schema {start} must reach twenty: {e}"));
        assert_released_library_preserved(&conn);
        let objects: i64 = conn
            .query_row("SELECT COUNT(*) FROM shelf_object", [], |row| row.get(0))
            .expect("objects survive");
        assert_eq!(
            objects,
            if start >= 18 { 2 } else { 0 },
            "schema {start}: objects survive"
        );
        if start >= 19 {
            let after: Option<i64> = conn
                .query_row(
                    "SELECT after_book_id FROM shelf_object WHERE depth = 'board'",
                    [],
                    |row| row.get(0),
                )
                .expect("after anchor survives");
            assert_eq!(after, Some(2));
        }
        if start >= 18 {
            let members: i64 = conn
                .query_row("SELECT COUNT(*) FROM stack_member", [], |row| row.get(0))
                .expect("stack members survive");
            assert_eq!(members, 1);
        }
    }
}

#[test]
fn partially_applied_shelf_steps_converge() {
    // A rewound or half-run ladder: later shelf steps already applied
    // (or the tables later steps need were never created) while
    // `user_version` still says fifteen, sixteen, eighteen or nineteen.
    // Each case builds a released fifteen, applies one partial state,
    // stamps a version, and must converge with its rows intact.
    for case in 0..11 {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        if case != 7 && case != 8 {
            released_upto(&conn, 15);
            seed_released_library(&conn);
        }
        let mut stamp = 15;
        match case {
            0 => {
                // Died after adding width_px, before backfill and drop.
                conn.execute_batch(MIGRATE_V15_TO_V16_ADD)
                    .expect("width alone");
            }
            1 => {
                // Died after backfill and drop, before pose existed.
                conn.execute_batch(MIGRATE_V15_TO_V16_ADD)
                    .expect("width column");
                conn.execute("UPDATE shelves SET width_px = 500", [])
                    .expect("carried width");
                conn.execute_batch(MIGRATE_V15_TO_V16_DROP)
                    .expect("drop capacity");
            }
            2 => {
                // Pose table present (lean only), no foot column yet.
                conn.execute_batch(MIGRATE_V8_TO_V9_POSE)
                    .expect("lean-only pose");
                conn.execute(
                    "INSERT INTO book_pose (book_id, lean_deg, updated_at) VALUES (1, 5, 1)",
                    [],
                )
                .expect("pose row");
            }
            3 => {
                // Pose complete with foot offset, stamped back at fifteen.
                conn.execute_batch(MIGRATE_V8_TO_V9_POSE)
                    .expect("pose table");
                conn.execute_batch(MIGRATE_V16_TO_V17).expect("foot column");
                conn.execute(
                    "INSERT INTO book_pose (book_id, lean_deg, foot_offset, updated_at)
                     VALUES (1, 5, 12, 1)",
                    [],
                )
                .expect("pose row");
            }
            4 => {
                // Shelf objects at their first shape, no pose table.
                conn.execute_batch(SHELF_OBJECT_MIGRATION)
                    .expect("first-shape objects");
                conn.execute(
                    "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
                     VALUES (1, 'skull', 'board', NULL, 0, 1)",
                    [],
                )
                .expect("board object");
            }
            5 => {
                // Stack table created, object table not yet widened.
                conn.execute_batch(SHELF_OBJECT_MIGRATION)
                    .expect("first-shape objects");
                conn.execute_batch(
                    "CREATE TABLE IF NOT EXISTS stack_member (
                         book_id   INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
                         stack_id  INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                         position  INTEGER NOT NULL CHECK (position >= 0),
                         yaw_deg   REAL NOT NULL DEFAULT 0 CHECK (yaw_deg >= -45 AND yaw_deg <= 45),
                         dx_px     REAL NOT NULL DEFAULT 0 CHECK (dx_px >= -80 AND dx_px <= 80),
                         dz_px     REAL NOT NULL DEFAULT 0 CHECK (dz_px >= -160 AND dz_px <= 160),
                         UNIQUE (stack_id, position)
                     );
                     INSERT INTO stack_member (book_id, stack_id, position)
                     VALUES (2, 1, 1);",
                )
                .expect("stack table alone");
            }
            6 => {
                // Post-stack shape (on-top allowed), rewound to fifteen.
                conn.execute_batch(MIGRATE_V8_TO_V9_POSE)
                    .expect("pose table");
                conn.execute_batch(MIGRATE_V16_TO_V17).expect("foot column");
                conn.execute_batch(SHELF_OBJECT_MIGRATION)
                    .expect("first-shape objects");
                conn.execute_batch(STACK_MIGRATION).expect("stack rebuild");
                conn.execute(
                    "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
                     VALUES (1, 'skull', 'top', 1, 0, 1)",
                    [],
                )
                .expect("on-top object");
            }
            7 => {
                // Nineteen shape rewound to fifteen: the after anchor
                // must survive, not be re-added as NULL.
                dev_upto(&conn, 19);
            }
            8 => {
                // Twenty shape rewound to fifteen: styling must survive.
                dev_upto(&conn, 19);
                conn.execute_batch(SHELF_OBJECT_STYLE_MIGRATION)
                    .expect("style rebuild");
                conn.execute(
                    "UPDATE shelf_object SET print_variant = 'profile',
                             finish = 'gilt', mat = 0, crop_zoom = 150
                     WHERE depth = 'board'",
                    [],
                )
                .expect("dress the board object");
            }
            9 => {
                // Stamped eighteen with neither pose nor objects.
                conn.execute_batch(MIGRATE_V15_TO_V16_ADD)
                    .expect("width column");
                conn.execute_batch(MIGRATE_V15_TO_V16_DROP)
                    .expect("drop capacity");
                stamp = 18;
            }
            _ => {
                // Stamped nineteen with a stack but no object table.
                conn.execute_batch(MIGRATE_V15_TO_V16_ADD)
                    .expect("width column");
                conn.execute_batch(MIGRATE_V15_TO_V16_DROP)
                    .expect("drop capacity");
                conn.execute_batch(MIGRATE_V8_TO_V9_POSE)
                    .expect("pose table");
                conn.execute_batch(MIGRATE_V16_TO_V17).expect("foot column");
                conn.execute_batch(
                    "CREATE TABLE IF NOT EXISTS stack_member (
                         book_id   INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
                         stack_id  INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                         position  INTEGER NOT NULL CHECK (position >= 0),
                         yaw_deg   REAL NOT NULL DEFAULT 0 CHECK (yaw_deg >= -45 AND yaw_deg <= 45),
                         dx_px     REAL NOT NULL DEFAULT 0 CHECK (dx_px >= -80 AND dx_px <= 80),
                         dz_px     REAL NOT NULL DEFAULT 0 CHECK (dz_px >= -160 AND dz_px <= 160),
                         UNIQUE (stack_id, position)
                     );",
                )
                .expect("stack table alone");
                stamp = 19;
            }
        }
        conn.pragma_update(None, "user_version", stamp)
            .expect("stamp the partial state");
        migrate(&mut conn).unwrap_or_else(|e| panic!("partial case {case} must converge: {e}"));
        assert_released_library_preserved(&conn);
        match case {
            2 | 3 => {
                let pose: (f64, f64) = conn
                    .query_row(
                        "SELECT lean_deg, foot_offset FROM book_pose WHERE book_id = 1",
                        [],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .expect("pose row survives");
                assert_eq!(pose.0, 5.0, "case {case}: lean survives");
                if case == 3 {
                    assert_eq!(pose.1, 12.0, "the foot offset survives");
                }
            }
            4 => {
                let objects: i64 = conn
                    .query_row("SELECT COUNT(*) FROM shelf_object", [], |row| row.get(0))
                    .expect("objects survive");
                assert_eq!(objects, 1);
            }
            5 => {
                let members: i64 = conn
                    .query_row("SELECT COUNT(*) FROM stack_member", [], |row| row.get(0))
                    .expect("stack members survive");
                assert_eq!(members, 1);
            }
            6 => {
                let top: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM shelf_object WHERE depth = 'top'",
                        [],
                        |row| row.get(0),
                    )
                    .expect("on-top object survives");
                assert_eq!(top, 1);
            }
            7 => {
                let after: Option<i64> = conn
                    .query_row(
                        "SELECT after_book_id FROM shelf_object WHERE depth = 'board'",
                        [],
                        |row| row.get(0),
                    )
                    .expect("after anchor survives");
                assert_eq!(after, Some(2), "rewound nineteen keeps its anchor");
            }
            8 => {
                let styled: (String, String, i64, i64, Option<i64>) = conn
                    .query_row(
                        "SELECT print_variant, finish, mat, crop_zoom, after_book_id
                         FROM shelf_object WHERE depth = 'board'",
                        [],
                        |row| {
                            Ok((
                                row.get(0)?,
                                row.get(1)?,
                                row.get(2)?,
                                row.get(3)?,
                                row.get(4)?,
                            ))
                        },
                    )
                    .expect("styled object survives");
                assert_eq!(
                    styled,
                    ("profile".into(), "gilt".into(), 0, 150, Some(2)),
                    "rewound twenty keeps styling and anchor"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn a_pre_rebase_shelf_database_upgrades_without_a_duplicate_column() {
    // The phone that ran the pre-rebase 0.1.31 shelf build holds this exact
    // shape: shelves.width_px and book_pose.foot_offset exist, capacity is
    // still the width the row spends, and user_version says 13. The ladder
    // must ask the tables, not trust the version, or every launch dies on
    // "duplicate column name: width_px".
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
    // The pre-rebase arms, applied at 13: the width column plus the pose
    // table with its foot column, capacity left in place.
    conn.execute_batch(
        "ALTER TABLE shelves ADD COLUMN width_px INTEGER NOT NULL DEFAULT 640
             CHECK (width_px > 0);
         CREATE TABLE IF NOT EXISTS book_pose (
             book_id     INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
             lean_deg    REAL NOT NULL DEFAULT 0
                         CHECK (lean_deg >= -10 AND lean_deg <= 10),
             updated_at  INTEGER NOT NULL
         );
         ALTER TABLE book_pose ADD COLUMN foot_offset REAL NOT NULL DEFAULT 0
             CHECK (foot_offset >= -600 AND foot_offset <= 600);
         CREATE TABLE shelf_object (
             id         INTEGER PRIMARY KEY,
             shelf_id   INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
             kind       TEXT NOT NULL
                        CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car')),
             depth      TEXT NOT NULL CHECK (depth IN ('behind', 'board', 'front')),
             book_id    INTEGER REFERENCES books(id) ON DELETE CASCADE,
             x          INTEGER NOT NULL DEFAULT 0,
             created_at INTEGER NOT NULL,
             CHECK ((depth = 'board') = (book_id IS NULL))
         );
         PRAGMA user_version = 13;",
    )
    .expect("build the pre-rebase shape");

    // The shelf's width reflects what its row spends, so the upgrade keeps
    // the room the reader already had.
    let width: i64 = conn
        .query_row("SELECT width_px FROM shelves WHERE id = 1", [], |row| {
            row.get(0)
        })
        .expect("read the carried width");
    assert!(width > 0, "a carried width_px is not reset to the default");

    migrate(&mut conn).expect("the pre-rebase database upgrades cleanly");

    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read version");
    assert_eq!(version, SCHEMA_VERSION);

    // The carried width survived; capacity is gone as the room model wants.
    let width: i64 = conn
        .query_row("SELECT width_px FROM shelves WHERE id = 1", [], |row| {
            row.get(0)
        })
        .expect("read the kept width");
    assert!(width > 0);
    let capacity: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('shelves') WHERE name = 'capacity'",
            [],
            |row| row.get(0),
        )
        .expect("read capacity presence");
    assert_eq!(capacity, 0, "the slot count is dropped once more");
}
