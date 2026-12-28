//! Schema 11: the `shelf_object` side table.
//!
//! Kept out of `migrations.rs` so that module stays under its size budget. The
//! batch is additive and applies to any database below 11; it creates no rows
//! and needs no backfill, so an undressed library stores nothing.

/// A shelf object: one little thing standing on a board, at a depth.
///
/// A side table rather than a column on `shelves`, because an object is a row
/// per thing and a shelf has none, one or several. `depth` is `behind`,
/// `board` or `front`; a `behind`/`front` object names the book it overlaps,
/// and `x` is its left edge from that book's left edge. A `board` object has no
/// anchor. `on-top` is deliberately absent until stacks exist (ticket 03), so
/// the database cannot store a depth the app cannot honour.
///
/// Numbered 11 because it sorts after ticket 05's `book_pose` (10), the
/// integration branch tip this builds on. The batch is additive and applies to
/// any database below 11.
/// Schema 19: a board object may name the book it stands **after**.
///
/// `book_id` stays the anchor for `behind`/`front`/`top`, which must exist. A
/// board object is a row item; the reader can now insert it between any two
/// books. `after_book_id` is kept separate because its foreign key is
/// `ON DELETE SET NULL` (deleting the book leaves the ornament at the row's
/// end), while an anchored object's `book_id` is `CASCADE` and its depth CHECK
/// forbids a null anchor. `NULL` here means "after the whole row", which is
/// what every pre-19 board object means.
pub(crate) const MIGRATE_V18_TO_V19: &str = r#"
ALTER TABLE shelf_object ADD COLUMN after_book_id INTEGER REFERENCES books(id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS idx_shelf_object_after
    ON shelf_object (shelf_id, after_book_id)
    WHERE after_book_id IS NOT NULL;
"#;

/// Schema 20: more kinds, a cat-print variant, and a framed photo's dressing.
///
/// The marketplace kinds (lantern, hourglass, alarm clock, globe, owl, photo)
/// widen the `kind` CHECK, which SQLite cannot alter in place, so the table is
/// rebuilt with the v19 shape plus the new spellings — the same pattern as
/// v13's depth rebuild. The rebuild also adds the columns a styled object
/// carries: which cat print a `frame` stands, and a `photo`'s finish, mat,
/// crop, pan and its downscaled picture as a bounded data URL. Existing rows
/// take the defaults (`current` print, black finish, mat on, no crop), so an
/// upgraded library reads every object exactly as it stood.
pub(crate) const MIGRATE_V19_TO_V20: &str = r#"
DROP TABLE IF EXISTS shelf_object_new;

CREATE TABLE shelf_object_new (
    id              INTEGER PRIMARY KEY,
    shelf_id        INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL
                    CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car',
                                    'lantern', 'hourglass', 'alarmclock', 'globe', 'owl', 'photo')),
    depth           TEXT NOT NULL
                    CHECK (depth IN ('behind', 'board', 'front', 'top')),
    book_id         INTEGER REFERENCES books(id) ON DELETE CASCADE,
    x               INTEGER NOT NULL DEFAULT 0,
    after_book_id   INTEGER REFERENCES books(id) ON DELETE SET NULL,
    created_at      INTEGER NOT NULL,
    print_variant   TEXT NOT NULL DEFAULT 'current'
                    CHECK (print_variant IN ('current', 'profile', 'sleep')),
    finish          TEXT NOT NULL DEFAULT 'black'
                    CHECK (finish IN ('black', 'gilt', 'walnut', 'silver')),
    mat             INTEGER NOT NULL DEFAULT 1 CHECK (mat IN (0, 1)),
    crop_zoom       INTEGER NOT NULL DEFAULT 100 CHECK (crop_zoom BETWEEN 100 AND 220),
    pan_x           INTEGER NOT NULL DEFAULT 50 CHECK (pan_x BETWEEN 0 AND 100),
    pan_y           INTEGER NOT NULL DEFAULT 50 CHECK (pan_y BETWEEN 0 AND 100),
    image_data_url  TEXT
                    CHECK (image_data_url IS NULL OR length(image_data_url) <= 600000),
    CHECK ((depth = 'board') = (book_id IS NULL))
);

INSERT INTO shelf_object_new
    (id, shelf_id, kind, depth, book_id, x, after_book_id, created_at,
     print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url)
SELECT id, shelf_id, kind, depth, book_id, x, after_book_id, created_at,
       'current', 'black', 1, 100, 50, 50, NULL
FROM shelf_object;

DROP TABLE shelf_object;

ALTER TABLE shelf_object_new RENAME TO shelf_object;

CREATE INDEX IF NOT EXISTS idx_shelf_object_shelf ON shelf_object (shelf_id, id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_shelf_object_anchor
    ON shelf_object (shelf_id, book_id, depth) WHERE book_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_shelf_object_after
    ON shelf_object (shelf_id, after_book_id)
    WHERE after_book_id IS NOT NULL;
"#;

/// Schema 22: a reader-set uniform scale per shelf object.
///
/// Additive: existing rows take the default `100`, so an upgraded library
/// paints every object exactly as it stood. The CHECK carries the same
/// 40..=200 bound the service refuses beyond, so the database cannot store
/// a scale the app cannot honour.
pub(crate) const MIGRATE_V21_TO_V22: &str = r#"
ALTER TABLE shelf_object ADD COLUMN scale_pct INTEGER NOT NULL DEFAULT 100
    CHECK (scale_pct BETWEEN 40 AND 200);
"#;

/// Schema 23: a stack top may hold many objects.
///
/// `top` is the one depth relaxed from one-object-per-anchor: `behind` and
/// `front` still take at most one object per book, but several objects may
/// rest side by side on one pile. The unique anchor index therefore becomes
/// partial, excluding `top` rows; the service refuses overlapping or
/// overhanging top objects instead of the database refusing the second row.
pub(crate) const MIGRATE_V22_TO_V23: &str = r#"
DROP INDEX IF EXISTS idx_shelf_object_anchor;
CREATE UNIQUE INDEX idx_shelf_object_anchor ON shelf_object (shelf_id, book_id, depth)
    WHERE book_id IS NOT NULL AND depth <> 'top';
"#;

/// Schema 24: the dragon on a skull joins the shelf object kinds.
///
/// The `kind` CHECK widens to accept `dragon`. SQLite cannot alter a CHECK in
/// place, so the table is rebuilt with every v23 column and constraint and
/// the existing rows are copied across unchanged — their styling, after-book
/// anchor and scale all survive. The partial anchor index is recreated so a
/// pile top still holds many objects.
pub(crate) const MIGRATE_V23_TO_V24: &str = r#"
DROP TABLE IF EXISTS shelf_object_new;

CREATE TABLE shelf_object_new (
    id              INTEGER PRIMARY KEY,
    shelf_id        INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL
                    CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car',
                                    'lantern', 'hourglass', 'alarmclock', 'globe', 'owl',
                                    'dragon', 'photo')),
    depth           TEXT NOT NULL
                    CHECK (depth IN ('behind', 'board', 'front', 'top')),
    book_id         INTEGER REFERENCES books(id) ON DELETE CASCADE,
    x               INTEGER NOT NULL DEFAULT 0,
    after_book_id   INTEGER REFERENCES books(id) ON DELETE SET NULL,
    created_at      INTEGER NOT NULL,
    print_variant   TEXT NOT NULL DEFAULT 'current'
                    CHECK (print_variant IN ('current', 'profile', 'sleep')),
    finish          TEXT NOT NULL DEFAULT 'black'
                    CHECK (finish IN ('black', 'gilt', 'walnut', 'silver')),
    mat             INTEGER NOT NULL DEFAULT 1 CHECK (mat IN (0, 1)),
    crop_zoom       INTEGER NOT NULL DEFAULT 100 CHECK (crop_zoom BETWEEN 100 AND 220),
    pan_x           INTEGER NOT NULL DEFAULT 50 CHECK (pan_x BETWEEN 0 AND 100),
    pan_y           INTEGER NOT NULL DEFAULT 50 CHECK (pan_y BETWEEN 0 AND 100),
    image_data_url  TEXT
                    CHECK (image_data_url IS NULL OR length(image_data_url) <= 600000),
    scale_pct       INTEGER NOT NULL DEFAULT 100
                    CHECK (scale_pct BETWEEN 40 AND 200),
    CHECK ((depth = 'board') = (book_id IS NULL))
);

INSERT INTO shelf_object_new
    (id, shelf_id, kind, depth, book_id, x, after_book_id, created_at,
     print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url,
     scale_pct)
SELECT id, shelf_id, kind, depth, book_id, x, after_book_id, created_at,
       print_variant, finish, mat, crop_zoom, pan_x, pan_y, image_data_url,
       scale_pct
FROM shelf_object;

DROP TABLE shelf_object;

ALTER TABLE shelf_object_new RENAME TO shelf_object;

CREATE INDEX IF NOT EXISTS idx_shelf_object_shelf ON shelf_object (shelf_id, id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_shelf_object_anchor ON shelf_object (shelf_id, book_id, depth)
    WHERE book_id IS NOT NULL AND depth <> 'top';
CREATE INDEX IF NOT EXISTS idx_shelf_object_after
    ON shelf_object (shelf_id, after_book_id)
    WHERE after_book_id IS NOT NULL;
"#;

pub(crate) const MIGRATE_V10_TO_V11: &str = r#"
CREATE TABLE IF NOT EXISTS shelf_object (
    id           INTEGER PRIMARY KEY,
    shelf_id     INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
    kind         TEXT NOT NULL
                 CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car')),
    depth        TEXT NOT NULL
                 CHECK (depth IN ('behind', 'board', 'front')),
    book_id      INTEGER REFERENCES books(id) ON DELETE CASCADE,
    x            INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    CHECK ((depth = 'board') = (book_id IS NULL))
);

CREATE INDEX IF NOT EXISTS idx_shelf_object_shelf ON shelf_object (shelf_id, id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_shelf_object_anchor ON shelf_object (shelf_id, book_id, depth)
    WHERE book_id IS NOT NULL;
"#;

#[cfg(test)]
mod tests {
    use super::super::migrate;
    use super::super::tests::version_eight_with_books;
    use rusqlite::Connection;

    #[test]
    fn version_nineteen_adds_the_board_after_anchor() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
        migrate(&mut conn).expect("migrate to the current version");

        let has_after: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('shelf_object')
                 WHERE name = 'after_book_id'",
                [],
                |row| row.get(0),
            )
            .expect("the column exists");
        assert_eq!(has_after, 1);

        conn.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, after_book_id, created_at)
             VALUES (1, 'skull', 'board', NULL, 0, 1, 1)",
            [],
        )
        .expect("a board object may stand after a book");
        let after: Option<i64> = conn
            .query_row("SELECT after_book_id FROM shelf_object", [], |row| {
                row.get(0)
            })
            .expect("the seam is stored");
        assert_eq!(after, Some(1));

        // The after anchor is SET NULL: deleting the book leaves the ornament
        // at the row's end rather than erasing it with the book.
        conn.execute("DELETE FROM books WHERE id = 1", [])
            .expect("delete the anchor book");
        let after: Option<i64> = conn
            .query_row("SELECT after_book_id FROM shelf_object", [], |row| {
                row.get(0)
            })
            .expect("the object survives");
        assert_eq!(after, None);
    }

    #[test]
    fn version_twenty_rebuilds_the_object_table_with_the_new_kinds() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
        migrate(&mut conn).expect("migrate to the current version");

        // The pre-existing kind rides through the rebuild with its defaults.
        conn.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'frame', 'board', NULL, 0, 1)",
            [],
        )
        .expect("a frame stands");
        let (print, mat, crop): (String, i64, i64) = conn
            .query_row(
                "SELECT print_variant, mat, crop_zoom FROM shelf_object",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("the row survives the rebuild");
        assert_eq!((print.as_str(), mat, crop), ("current", 1, 100));

        // Every marketplace kind is storable now, and a photo carries its
        // bounded picture, finish and crop.
        for kind in [
            "lantern",
            "hourglass",
            "alarmclock",
            "globe",
            "owl",
            "photo",
        ] {
            conn.execute(
                "INSERT INTO shelf_object
                    (shelf_id, kind, depth, book_id, x, created_at,
                     finish, image_data_url)
                 VALUES (1, ?1, 'front', 1, 0, 1, 'gilt', ?2)",
                rusqlite::params![
                    kind,
                    if kind == "photo" {
                        Some("data:image/jpeg;base64,AAAA")
                    } else {
                        None
                    }
                ],
            )
            .unwrap_or_else(|e| panic!("{kind} should be accepted: {e}"));
            conn.execute("DELETE FROM shelf_object WHERE kind = ?1", [kind])
                .expect("clear for the next kind");
        }

        conn.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'lamp', 'board', NULL, 0, 1)",
            [],
        )
        .expect_err("an unknown kind is still refused");
        conn.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, created_at, crop_zoom)
             VALUES (1, 'photo', 'board', NULL, 0, 1, 999)",
            [],
        )
        .expect_err("a crop past the bound is refused");
    }

    #[test]
    fn version_twenty_two_adds_a_scale_defaulting_to_100_on_old_rows() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
        migrate(&mut conn).expect("migrate to the current version");

        // Rebuild the version-21 shape — no scale column, stamped 21 — with
        // a row already standing on it, exactly as a released install holds
        // one. The upgrade must add the column under that row.
        conn.execute("ALTER TABLE shelf_object DROP COLUMN scale_pct", [])
            .expect("drop back to the twenty-one shape");
        conn.pragma_update(None, "user_version", 21)
            .expect("stamp version twenty-one");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'board', NULL, 0, 1)",
            [],
        )
        .expect("a pre-scale board object");

        migrate(&mut conn).expect("migrate twenty-one to twenty-two");

        let has_scale: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('shelf_object')
                 WHERE name = 'scale_pct'",
                [],
                |row| row.get(0),
            )
            .expect("the column exists");
        assert_eq!(has_scale, 1);
        let scale: i64 = conn
            .query_row("SELECT scale_pct FROM shelf_object", [], |row| row.get(0))
            .expect("the old row survives");
        assert_eq!(scale, 100, "an old row takes the default scale");

        // The bounds are the database's as well as the service's.
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at, scale_pct)
             VALUES (1, 'candle', 'board', NULL, 0, 1, 39)",
            [],
        )
        .expect_err("a scale below 40 is refused");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at, scale_pct)
             VALUES (1, 'candle', 'board', NULL, 0, 1, 201)",
            [],
        )
        .expect_err("a scale above 200 is refused");
        conn.execute("UPDATE shelf_object SET scale_pct = 40", [])
            .expect("the smallest scale is stored");
        conn.execute("UPDATE shelf_object SET scale_pct = 200", [])
            .expect("the largest scale is stored");
    }

    #[test]
    fn version_twenty_three_lets_a_top_hold_many_but_keeps_one_per_front_anchor() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
        migrate(&mut conn).expect("migrate to the current version");

        // Rebuild the version-22 shape — the old one-per-anchor index,
        // stamped 22 — with a top object already standing on it, exactly
        // as a released install holds one.
        conn.execute("DROP INDEX idx_shelf_object_anchor", [])
            .expect("drop the partial index back to the twenty-two shape");
        conn.execute(
            "CREATE UNIQUE INDEX idx_shelf_object_anchor
             ON shelf_object (shelf_id, book_id, depth) WHERE book_id IS NOT NULL",
            [],
        )
        .expect("recreate the old anchor index");
        conn.pragma_update(None, "user_version", 22)
            .expect("stamp version twenty-two");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'top', 1, 0, 1)",
            [],
        )
        .expect("a pre-relaxation top object");

        migrate(&mut conn).expect("migrate twenty-two to twenty-three");

        let index_sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master
                 WHERE type = 'index' AND name = 'idx_shelf_object_anchor'",
                [],
                |row| row.get(0),
            )
            .expect("the anchor index survives");
        assert!(
            index_sql.contains("'top'"),
            "the anchor index is partial past twenty-three: {index_sql}"
        );

        // A second (and third) top on the same anchor is storable now.
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'top', 1, 40, 1)",
            [],
        )
        .expect("a second object may rest on the same top");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'frame', 'top', 1, 90, 1)",
            [],
        )
        .expect("a third object may rest on the same top");

        // `front` keeps one object per anchor: the index still refuses it.
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'front', 1, 0, 1)",
            [],
        )
        .expect("a front object is accepted");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'front', 1, 0, 1)",
            [],
        )
        .expect_err("one object per front anchor is still the database's rule");
    }

    #[test]
    fn version_twenty_four_adds_dragon_and_keeps_stored_objects() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
        migrate(&mut conn).expect("migrate to the current version");

        // Recreate the version-23 table shape (no `dragon` in the kind CHECK)
        // with a styled, scaled, after-anchored object on it, stamped 23 —
        // exactly as a released 0.4.8 install holds one.
        conn.execute_batch(
            r#"
            DROP TABLE shelf_object;
            CREATE TABLE shelf_object (
                id              INTEGER PRIMARY KEY,
                shelf_id        INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
                kind            TEXT NOT NULL
                                CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car',
                                                'lantern', 'hourglass', 'alarmclock', 'globe', 'owl', 'photo')),
                depth           TEXT NOT NULL
                                CHECK (depth IN ('behind', 'board', 'front', 'top')),
                book_id         INTEGER REFERENCES books(id) ON DELETE CASCADE,
                x               INTEGER NOT NULL DEFAULT 0,
                after_book_id   INTEGER REFERENCES books(id) ON DELETE SET NULL,
                created_at      INTEGER NOT NULL,
                print_variant   TEXT NOT NULL DEFAULT 'current'
                                CHECK (print_variant IN ('current', 'profile', 'sleep')),
                finish          TEXT NOT NULL DEFAULT 'black'
                                CHECK (finish IN ('black', 'gilt', 'walnut', 'silver')),
                mat             INTEGER NOT NULL DEFAULT 1 CHECK (mat IN (0, 1)),
                crop_zoom       INTEGER NOT NULL DEFAULT 100 CHECK (crop_zoom BETWEEN 100 AND 220),
                pan_x           INTEGER NOT NULL DEFAULT 50 CHECK (pan_x BETWEEN 0 AND 100),
                pan_y           INTEGER NOT NULL DEFAULT 50 CHECK (pan_y BETWEEN 0 AND 100),
                image_data_url  TEXT
                                CHECK (image_data_url IS NULL OR length(image_data_url) <= 600000),
                scale_pct       INTEGER NOT NULL DEFAULT 100
                                CHECK (scale_pct BETWEEN 40 AND 200),
                CHECK ((depth = 'board') = (book_id IS NULL))
            );
            CREATE INDEX idx_shelf_object_shelf ON shelf_object (shelf_id, id);
            CREATE UNIQUE INDEX idx_shelf_object_anchor ON shelf_object (shelf_id, book_id, depth)
                WHERE book_id IS NOT NULL AND depth <> 'top';
            CREATE INDEX idx_shelf_object_after ON shelf_object (shelf_id, after_book_id)
                WHERE after_book_id IS NOT NULL;
            INSERT INTO shelf_object
                (id, shelf_id, kind, depth, book_id, x, after_book_id, created_at,
                 print_variant, finish, mat, scale_pct)
            VALUES (7, 1, 'frame', 'board', NULL, 12, 1, 100, 'profile', 'gilt', 0, 150);
            "#,
        )
        .expect("the version-twenty-three shape");
        conn.pragma_update(None, "user_version", 23)
            .expect("stamp version twenty-three");

        migrate(&mut conn).expect("migrate twenty-three to twenty-four");

        let stored: (i64, String, String, i64, String, String, i64, i64) = conn
            .query_row(
                "SELECT id, kind, print_variant, scale_pct, finish, depth, x, after_book_id
                 FROM shelf_object",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .expect("the existing object survives the rebuild");
        assert_eq!(
            stored,
            (
                7,
                "frame".to_owned(),
                "profile".to_owned(),
                150,
                "gilt".to_owned(),
                "board".to_owned(),
                12,
                1
            )
        );

        conn.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'dragon', 'front', 1, 0, 1)",
            [],
        )
        .expect("the dragon on a skull is storable now");
        conn.execute(
            "INSERT INTO shelf_object
                (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'lamp', 'board', NULL, 0, 1)",
            [],
        )
        .expect_err("an unknown kind is still refused");
    }

    #[test]
    fn version_eleven_adds_an_empty_shelf_object_side_table() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(&conn, &[("alpha", "Alpha", &[], 1)]);
        migrate(&mut conn).expect("migrate to the current version");

        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM shelf_object", [], |row| row.get(0))
            .expect("shelf_object exists");
        assert_eq!(rows, 0, "an undressed shelf stores nothing");

        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'board', NULL, 0, 1)",
            [],
        )
        .expect("a board object is accepted");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'front', 1, 24, 1)",
            [],
        )
        .expect("a front object is accepted");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'top', NULL, 0, 1)",
            [],
        )
        .expect_err("on-top is not a depth the schema can store");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'board', 1, 0, 1)",
            [],
        )
        .expect_err("a board object has no anchor");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'front', 1, 0, 1)",
            [],
        )
        .expect_err("one object per anchor per depth");

        conn.execute("DELETE FROM books WHERE id = 1", [])
            .expect("delete book");
        let left: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM shelf_object WHERE book_id IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .expect("count objects");
        assert_eq!(left, 0, "an anchored object follows its book");
        let board: i64 = conn
            .query_row("SELECT COUNT(*) FROM shelf_object", [], |row| row.get(0))
            .expect("count objects");
        assert_eq!(board, 1, "a board object does not");
    }
}
