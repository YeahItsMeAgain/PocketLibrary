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

CREATE INDEX idx_shelf_object_shelf ON shelf_object (shelf_id, id);
CREATE UNIQUE INDEX idx_shelf_object_anchor ON shelf_object (shelf_id, book_id, depth)
    WHERE book_id IS NOT NULL;
"#;

#[cfg(test)]
mod tests {
    use super::super::migrate;
    use super::super::tests::version_eight_with_books;
    use rusqlite::Connection;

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
