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
