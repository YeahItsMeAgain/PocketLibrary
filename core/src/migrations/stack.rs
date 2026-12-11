//! Schema 13: a stack, and the `on-top` depth an object can rest at.
//!
//! A stack is an ordered list of books lying flat, stored one row per book in
//! `stack_member`. Bottom-first order is a **stored fact** (`position`), never
//! the DOM's order: the prototype's most expensive bug was a pile whose index
//! meaning flipped between the model and the markup.
//!
//! `stack_id` is the bottom book's id, so a pile is addressed by the book the
//! reader put it on. Every member row references the base with `ON DELETE
//! CASCADE`; the service moves the remaining bands onto the next book before a
//! delete, so a removed base lowers the pile instead of erasing it.
//!
//! This batch also widens `shelf_object.depth` to accept `top`. Ticket 02 left
//! `on-top` out on purpose because there was no stack to rest on; now there is,
//! and the SQL CHECK and the UI's depth plan must learn it in the same release
//! or the control offers an option the database refuses. SQLite cannot alter a
//! CHECK in place, so the table is rebuilt with the same shape plus the new
//! spelling.
//!
//! Both the table and its indexes are created `IF NOT EXISTS`, and the rebuild
//! clears any half-finished copy first, so this arm is safe to run again over a
//! database whose `user_version` was rewound without dropping the tables.

/// The stack side table, and the widened object depth.
pub(crate) const MIGRATE_V12_TO_V13: &str = r#"
CREATE TABLE IF NOT EXISTS stack_member (
    book_id   INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    stack_id  INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL CHECK (position >= 0),
    yaw_deg   REAL NOT NULL DEFAULT 0 CHECK (yaw_deg >= -45 AND yaw_deg <= 45),
    dx_px     REAL NOT NULL DEFAULT 0 CHECK (dx_px >= -80 AND dx_px <= 80),
    dz_px     REAL NOT NULL DEFAULT 0 CHECK (dz_px >= -160 AND dz_px <= 160),
    UNIQUE (stack_id, position)
);

CREATE INDEX IF NOT EXISTS idx_stack_member_stack ON stack_member (stack_id, position);

DROP TABLE IF EXISTS shelf_object_new;

CREATE TABLE shelf_object_new (
    id           INTEGER PRIMARY KEY,
    shelf_id     INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
    kind         TEXT NOT NULL
                 CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car')),
    depth        TEXT NOT NULL
                 CHECK (depth IN ('behind', 'board', 'front', 'top')),
    book_id      INTEGER REFERENCES books(id) ON DELETE CASCADE,
    x            INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    CHECK ((depth = 'board') = (book_id IS NULL))
);

INSERT INTO shelf_object_new (id, shelf_id, kind, depth, book_id, x, created_at)
    SELECT id, shelf_id, kind, depth, book_id, x, created_at FROM shelf_object;

DROP TABLE shelf_object;

ALTER TABLE shelf_object_new RENAME TO shelf_object;

CREATE INDEX IF NOT EXISTS idx_shelf_object_shelf ON shelf_object (shelf_id, id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_shelf_object_anchor
    ON shelf_object (shelf_id, book_id, depth) WHERE book_id IS NOT NULL;
"#;

/// Only the stack table half of [`MIGRATE_V12_TO_V13`], for databases whose
/// object table already allows `top` (a rewound nineteen/twenty shape) or
/// does not exist yet and is created by the shelf-object base batch first.
/// Creating it on its own must never rebuild `shelf_object` underneath a
/// database that already carries the later columns.
pub(crate) const STACK_TABLE_MIGRATION: &str = r#"
CREATE TABLE IF NOT EXISTS stack_member (
    book_id   INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    stack_id  INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL CHECK (position >= 0),
    yaw_deg   REAL NOT NULL DEFAULT 0 CHECK (yaw_deg >= -45 AND yaw_deg <= 45),
    dx_px     REAL NOT NULL DEFAULT 0 CHECK (dx_px >= -80 AND dx_px <= 80),
    dz_px     REAL NOT NULL DEFAULT 0 CHECK (dz_px >= -160 AND dz_px <= 160),
    UNIQUE (stack_id, position)
);

CREATE INDEX IF NOT EXISTS idx_stack_member_stack ON stack_member (stack_id, position);
"#;

/// The `top` rebuild for a database that already carries `after_book_id`
/// but whose depth CHECK predates `top`: the same widened shape as
/// [`MIGRATE_V12_TO_V13`] plus the after anchor, preserved by name.
pub(crate) const SHELF_OBJECT_TOP_WITH_AFTER_MIGRATION: &str = r#"
DROP TABLE IF EXISTS shelf_object_new;

CREATE TABLE shelf_object_new (
    id           INTEGER PRIMARY KEY,
    shelf_id     INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
    kind         TEXT NOT NULL
                 CHECK (kind IN ('plant', 'candle', 'frame', 'skull', 'car')),
    depth        TEXT NOT NULL
                 CHECK (depth IN ('behind', 'board', 'front', 'top')),
    book_id      INTEGER REFERENCES books(id) ON DELETE CASCADE,
    x            INTEGER NOT NULL DEFAULT 0,
    after_book_id INTEGER REFERENCES books(id) ON DELETE SET NULL,
    created_at   INTEGER NOT NULL,
    CHECK ((depth = 'board') = (book_id IS NULL))
);

INSERT INTO shelf_object_new
    (id, shelf_id, kind, depth, book_id, x, after_book_id, created_at)
    SELECT id, shelf_id, kind, depth, book_id, x, after_book_id, created_at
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

#[cfg(test)]
mod tests {
    use super::super::migrate;
    use super::super::tests::version_eight_with_books;
    use rusqlite::Connection;

    #[test]
    fn version_thirteen_stores_a_bottom_first_pile_and_allows_on_top() {
        let mut conn = Connection::open_in_memory().expect("in-memory database");
        version_eight_with_books(
            &conn,
            &[("alpha", "Alpha", &[], 1), ("beta", "Beta", &[], 1)],
        );
        migrate(&mut conn).expect("migrate to the current version");

        // Bottom-first order is the stored `position`, not an implicit order.
        conn.execute(
            "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
             VALUES (1, 1, 0, 18, 0, 0)",
            [],
        )
        .expect("the base band is stored");
        conn.execute(
            "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
             VALUES (2, 1, 1, -9, 4, 2)",
            [],
        )
        .expect("the band above it is stored");
        let order: Vec<i64> = conn
            .prepare("SELECT book_id FROM stack_member WHERE stack_id = 1 ORDER BY position")
            .expect("prepare")
            .query_map([], |row| row.get(0))
            .expect("query")
            .collect::<std::result::Result<_, _>>()
            .expect("rows");
        assert_eq!(order, vec![1, 2], "position is bottom-first and survives");

        conn.execute(
            "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
             VALUES (1, 2, 2, 0, 0, 0)",
            [],
        )
        .expect_err("a book belongs to one pile");
        conn.execute(
            "INSERT INTO stack_member (book_id, stack_id, position, yaw_deg, dx_px, dz_px)
             VALUES (2, 1, 0, 60, 0, 0)",
            [],
        )
        .expect_err("a turn beyond the camera's range is rejected");

        // on-top now exists in SQL, and it takes an anchor (the stack's base).
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'top', 1, 0, 1)",
            [],
        )
        .expect("an object can rest on a pile");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'skull', 'top', NULL, 0, 1)",
            [],
        )
        .expect_err("on-top names the pile it rests on");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'front', 1, 0, 1)",
            [],
        )
        .expect("the existing depths still work");
        conn.execute(
            "INSERT INTO shelf_object (shelf_id, kind, depth, book_id, x, created_at)
             VALUES (1, 'candle', 'board', NULL, 0, 1)",
            [],
        )
        .expect("a board object still has no anchor");

        // Deleting the base of a pile takes the pile with it.
        conn.execute("DELETE FROM books WHERE id = 1", [])
            .expect("delete book");
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM stack_member", [], |row| row.get(0))
            .expect("count members");
        assert_eq!(left, 0, "a pile whose base is gone is gone");
        let top: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM shelf_object WHERE depth = 'top'",
                [],
                |row| row.get(0),
            )
            .expect("count top objects");
        assert_eq!(top, 0, "an object on top follows the pile it rested on");
    }
}
