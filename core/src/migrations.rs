//! `PRAGMA user_version` migrations for the library database.
//!
//! Version 2 replaces the provisional path-derived identity used by ticket 02
//! with a real BLAKE3 content hash. Because those old hashes cannot be trusted,
//! the migration clears books and everything that depends on a book id (reading
//! state, annotations, book labels) and lets the launch scan rebuild the shelf
//! from the library folder. Shelves, labels and settings survive.

use rusqlite::Connection;

#[path = "migrations/shelf_object.rs"]
mod shelf_object;
use shelf_object::MIGRATE_V10_TO_V11 as SHELF_OBJECT_MIGRATION;
use shelf_object::MIGRATE_V18_TO_V19 as SHELF_OBJECT_AFTER_MIGRATION;
use shelf_object::MIGRATE_V19_TO_V20 as SHELF_OBJECT_STYLE_MIGRATION;
use shelf_object::MIGRATE_V21_TO_V22 as SHELF_OBJECT_SCALE_MIGRATION;
use shelf_object::MIGRATE_V22_TO_V23 as SHELF_OBJECT_MANY_TOP_MIGRATION;
use shelf_object::MIGRATE_V23_TO_V24 as SHELF_OBJECT_DRAGON_MIGRATION;

#[path = "migrations/stack.rs"]
mod stack;
use stack::MIGRATE_V12_TO_V13 as STACK_MIGRATION;
use stack::SHELF_OBJECT_TOP_WITH_AFTER_MIGRATION;
use stack::STACK_TABLE_MIGRATION;

#[path = "migrations/board_fit.rs"]
pub(crate) mod board_fit;

use crate::SCHEMA_VERSION;
use crate::diagnostics::{Level, log_event};
use crate::error::{Error, Result};

const SCHEMA_V2: &str = r#"
CREATE TABLE shelves (
    id        INTEGER PRIMARY KEY,
    ordinal   INTEGER NOT NULL UNIQUE CHECK (ordinal >= 0),
    capacity  INTEGER NOT NULL DEFAULT 12 CHECK (capacity > 0)
);

-- A fresh library opens with one empty shelf, ready for the first book.
INSERT INTO shelves (ordinal, capacity) VALUES (0, 12);

CREATE TABLE books (
    id              INTEGER PRIMARY KEY,
    content_hash    TEXT NOT NULL UNIQUE,
    quick_key       TEXT,
    path            TEXT NOT NULL,
    format          TEXT NOT NULL CHECK (format IN ('epub', 'pdf')),
    title           TEXT NOT NULL,
    authors         TEXT NOT NULL DEFAULT '[]',
    series          TEXT,
    language        TEXT,
    description     TEXT,
    publisher       TEXT,
    published_date  TEXT,
    identifier      TEXT,
    page_count      INTEGER CHECK (page_count IS NULL OR page_count >= 0),
    cover_path      TEXT,
    cover_source    TEXT CHECK (cover_source IS NULL OR cover_source IN ('embedded', 'rendered', 'generated')),
    added_at        INTEGER NOT NULL,
    shelf_id        INTEGER REFERENCES shelves(id) ON DELETE RESTRICT,
    slot_index      INTEGER CHECK (slot_index IS NULL OR slot_index >= 0),
    CHECK ((shelf_id IS NULL) = (slot_index IS NULL))
);

CREATE INDEX idx_books_shelf_slot ON books (shelf_id, slot_index);
CREATE UNIQUE INDEX idx_books_shelf_slot_unique
    ON books (shelf_id, slot_index)
    WHERE shelf_id IS NOT NULL;
CREATE INDEX idx_books_quick_key ON books (quick_key) WHERE quick_key IS NOT NULL;
CREATE INDEX idx_books_title ON books (title COLLATE NOCASE);

CREATE TABLE labels (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    colour      TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

CREATE TABLE book_labels (
    book_id   INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    label_id  INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    PRIMARY KEY (book_id, label_id)
);

CREATE INDEX idx_book_labels_label ON book_labels (label_id);

CREATE TABLE reading_state (
    book_id          INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    status           TEXT NOT NULL DEFAULT 'unread'
                     CHECK (status IN ('unread', 'reading', 'finished')),
    status_source    TEXT NOT NULL DEFAULT 'auto'
                     CHECK (status_source IN ('auto', 'manual')),
    progress         REAL NOT NULL DEFAULT 0
                     CHECK (progress >= 0 AND progress <= 1),
    locator          TEXT,
    last_opened_at   INTEGER,
    finished_at      INTEGER
);

CREATE INDEX idx_reading_state_status ON reading_state (status);

CREATE TABLE annotations (
    id          INTEGER PRIMARY KEY,
    book_id     INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('highlight', 'note', 'bookmark')),
    colour      TEXT,
    note        TEXT,
    locator     TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE INDEX idx_annotations_book ON annotations (book_id, created_at);

CREATE TABLE downloads (
    id          INTEGER PRIMARY KEY,
    md5         TEXT,
    title       TEXT NOT NULL,
    source      TEXT,
    state       TEXT NOT NULL DEFAULT 'queued'
                CHECK (state IN ('queued', 'downloading', 'completed', 'failed', 'cancelled')),
    bytes       INTEGER NOT NULL DEFAULT 0,
    error       TEXT,
    created_at  INTEGER NOT NULL,
    finished_at INTEGER
);

CREATE INDEX idx_downloads_state ON downloads (state, created_at);
CREATE INDEX idx_downloads_md5 ON downloads (md5) WHERE md5 IS NOT NULL;

CREATE TABLE settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,
    updated_at  INTEGER NOT NULL
);

INSERT INTO settings (key, value, updated_at)
VALUES ('shelf_capacity', '12', unixepoch());
"#;

/// Ticket 11 rebuilds the provisional downloads table with the queue fields the
/// resolver and UI need. Pre-M2 rows had no history worth keeping.
const MIGRATE_V2_TO_V3: &str = r#"
DROP TABLE IF EXISTS downloads;
CREATE TABLE downloads (
    id          INTEGER PRIMARY KEY,
    md5         TEXT NOT NULL,
    title       TEXT NOT NULL,
    authors     TEXT NOT NULL DEFAULT '[]',
    year        INTEGER,
    format      TEXT NOT NULL CHECK (format IN ('epub', 'pdf')),
    source      TEXT NOT NULL DEFAULT '',
    mirror_urls TEXT NOT NULL DEFAULT '[]',
    state       TEXT NOT NULL DEFAULT 'queued'
                CHECK (state IN ('queued', 'running', 'completed', 'failed', 'cancelled')),
    bytes       INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER,
    error       TEXT,
    error_code  TEXT,
    book_id     INTEGER REFERENCES books(id) ON DELETE SET NULL,
    filename    TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    finished_at INTEGER
);
CREATE INDEX idx_downloads_state ON downloads (state, created_at);
CREATE INDEX idx_downloads_md5 ON downloads (md5);
"#;

/// Ticket 11 follow-up: remember which mirror a row is using so failover is
/// visible in the queue instead of only surfacing as a terminal error.
const MIGRATE_V3_TO_V4: &str = r#"
ALTER TABLE downloads ADD COLUMN mirror TEXT;
"#;

/// Pre-release reset: path-derived hashes are invalid, so dependent book data
/// goes with the books. Labels, shelves and settings are intentionally kept.
const MIGRATE_V1_TO_V2: &str = r#"
DELETE FROM book_labels;
DELETE FROM annotations;
DELETE FROM reading_state;
DELETE FROM books;
ALTER TABLE books ADD COLUMN page_count INTEGER
    CHECK (page_count IS NULL OR page_count >= 0);
ALTER TABLE books ADD COLUMN cover_source TEXT
    CHECK (cover_source IS NULL OR cover_source IN ('embedded', 'rendered', 'generated'));
"#;

/// M5 adds online enrichment: file-derived originals that survive an online
/// cover or blurb, a per-field provenance table, and a cache of lookup results.
///
/// `books.cover_source` gains online and device values, and SQLite cannot alter
/// a CHECK constraint in place, so the table is rebuilt. Foreign keys are
/// switched off by [`migrate`] around this batch; the dependent tables keep
/// pointing at the new `books` table by name.
const MIGRATE_V4_TO_V5: &str = r#"
CREATE TABLE books_new (
    id                  INTEGER PRIMARY KEY,
    content_hash        TEXT NOT NULL UNIQUE,
    quick_key           TEXT,
    path                TEXT NOT NULL,
    format              TEXT NOT NULL CHECK (format IN ('epub', 'pdf')),
    title               TEXT NOT NULL,
    authors             TEXT NOT NULL DEFAULT '[]',
    series              TEXT,
    language            TEXT,
    description         TEXT,
    publisher           TEXT,
    published_date      TEXT,
    identifier          TEXT,
    page_count          INTEGER CHECK (page_count IS NULL OR page_count >= 0),
    cover_path          TEXT,
    cover_source        TEXT CHECK (cover_source IS NULL OR cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device')),
    added_at            INTEGER NOT NULL,
    shelf_id            INTEGER REFERENCES shelves(id) ON DELETE RESTRICT,
    slot_index          INTEGER CHECK (slot_index IS NULL OR slot_index >= 0),
    file_description    TEXT,
    file_cover_path     TEXT,
    file_cover_source   TEXT CHECK (file_cover_source IS NULL OR file_cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device')),
    CHECK ((shelf_id IS NULL) = (slot_index IS NULL))
);

INSERT INTO books_new (
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source
)
SELECT
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    description, cover_path, cover_source
FROM books;

-- The old table's CHECK still accepts `wrap`/`full-bleed` but not `art`, so the
-- rename happens while copying into the new table rather than by UPDATE.
DROP TABLE books;
ALTER TABLE books_new RENAME TO books;

CREATE INDEX idx_books_shelf_slot ON books (shelf_id, slot_index);
CREATE UNIQUE INDEX idx_books_shelf_slot_unique
    ON books (shelf_id, slot_index)
    WHERE shelf_id IS NOT NULL;
CREATE INDEX idx_books_quick_key ON books (quick_key) WHERE quick_key IS NOT NULL;
CREATE INDEX idx_books_title ON books (title COLLATE NOCASE);

CREATE TABLE book_enrichment (
    book_id             INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    source              TEXT NOT NULL,
    matched_key         TEXT,
    confidence          TEXT NOT NULL,
    status              TEXT NOT NULL CHECK (status IN ('ok', 'no_match', 'error')),
    applied_fields      TEXT NOT NULL DEFAULT '[]',
    attribution_label   TEXT,
    attribution_url     TEXT,
    cover_keys          TEXT NOT NULL DEFAULT '[]',
    fetched_at          INTEGER NOT NULL,
    PRIMARY KEY (book_id, source)
);

CREATE TABLE field_provenance (
    book_id     INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    field       TEXT NOT NULL CHECK (field IN ('description', 'cover')),
    source      TEXT NOT NULL,
    source_url  TEXT,
    PRIMARY KEY (book_id, field)
);
"#;

/// M6 adds the per-book spine presentation style. The column is nullable so a
/// database written before this migration keeps working; readers treat NULL as
/// the `wrap` default.
const MIGRATE_V5_TO_V6: &str = r#"
ALTER TABLE books ADD COLUMN spine_style TEXT
    CHECK (spine_style IS NULL OR spine_style IN ('wrap', 'full-bleed', 'cloth'));
"#;

/// M7 renames the art style to `art` and adds `typography`, removing the
/// retired `full-bleed` value. Every `wrap` or `full-bleed` row folds into
/// `art`; `cloth`, `typography` and NULL survive unchanged (NULL still means
/// the Art default). SQLite cannot alter a CHECK constraint in place, so
/// `books` is rebuilt exactly as M5 does it: every column, index and the
/// foreign keys from dependent tables are kept.
const MIGRATE_V6_TO_V7: &str = r#"
CREATE TABLE books_new (
    id                  INTEGER PRIMARY KEY,
    content_hash        TEXT NOT NULL UNIQUE,
    quick_key           TEXT,
    path                TEXT NOT NULL,
    format              TEXT NOT NULL CHECK (format IN ('epub', 'pdf')),
    title               TEXT NOT NULL,
    authors             TEXT NOT NULL DEFAULT '[]',
    series              TEXT,
    language            TEXT,
    description         TEXT,
    publisher           TEXT,
    published_date      TEXT,
    identifier          TEXT,
    page_count          INTEGER CHECK (page_count IS NULL OR page_count >= 0),
    cover_path          TEXT,
    cover_source        TEXT CHECK (cover_source IS NULL OR cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device')),
    added_at            INTEGER NOT NULL,
    shelf_id            INTEGER REFERENCES shelves(id) ON DELETE RESTRICT,
    slot_index          INTEGER CHECK (slot_index IS NULL OR slot_index >= 0),
    file_description    TEXT,
    file_cover_path     TEXT,
    file_cover_source   TEXT CHECK (file_cover_source IS NULL OR file_cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device')),
    spine_style         TEXT CHECK (spine_style IS NULL OR spine_style IN (
                            'art', 'cloth', 'typography')),
    CHECK ((shelf_id IS NULL) = (slot_index IS NULL))
);

INSERT INTO books_new (
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source, spine_style
)
SELECT
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source,
    CASE spine_style
        WHEN 'wrap' THEN 'art'
        WHEN 'full-bleed' THEN 'art'
        ELSE spine_style
    END
FROM books;

DROP TABLE books;
ALTER TABLE books_new RENAME TO books;

CREATE INDEX idx_books_shelf_slot ON books (shelf_id, slot_index);
CREATE UNIQUE INDEX idx_books_shelf_slot_unique
    ON books (shelf_id, slot_index)
    WHERE shelf_id IS NOT NULL;
CREATE INDEX idx_books_quick_key ON books (quick_key) WHERE quick_key IS NOT NULL;
CREATE INDEX idx_books_title ON books (title COLLATE NOCASE);
"#;

/// Honest download progress: a running row carries the phase the worker is in
/// so the queue can say what it is doing while a mirror is slow.
const MIGRATE_V7_TO_V8: &str = r#"
ALTER TABLE downloads ADD COLUMN phase TEXT
    CHECK (phase IS NULL OR phase IN (
        'queued', 'resolving', 'connecting', 'downloading',
        'verifying', 'landing', 'preparing'));
"#;

/// M9 gives a Book a narration. `format` gains `audio` for a title whose only
/// file is a recording, and a narration row carries the recording's own
/// identity, shape and duration. `books` is rebuilt for the format CHECK, as M5
/// and M7 do; the narration table is new, so the rebuild has no child rows of
/// its own to preserve.
const MIGRATE_V8_TO_V9: &str = r#"
CREATE TABLE books_new (
    id                  INTEGER PRIMARY KEY,
    content_hash        TEXT NOT NULL UNIQUE,
    quick_key           TEXT,
    path                TEXT NOT NULL,
    format              TEXT NOT NULL CHECK (format IN ('epub', 'pdf', 'audio')),
    title               TEXT NOT NULL,
    authors             TEXT NOT NULL DEFAULT '[]',
    series              TEXT,
    language            TEXT,
    description         TEXT,
    publisher           TEXT,
    published_date      TEXT,
    identifier          TEXT,
    page_count          INTEGER CHECK (page_count IS NULL OR page_count >= 0),
    cover_path          TEXT,
    cover_source        TEXT CHECK (cover_source IS NULL OR cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device')),
    added_at            INTEGER NOT NULL,
    shelf_id            INTEGER REFERENCES shelves(id) ON DELETE RESTRICT,
    slot_index          INTEGER CHECK (slot_index IS NULL OR slot_index >= 0),
    file_description    TEXT,
    file_cover_path     TEXT,
    file_cover_source   TEXT CHECK (file_cover_source IS NULL OR file_cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device')),
    spine_style         TEXT CHECK (spine_style IS NULL OR spine_style IN (
                            'art', 'cloth', 'typography')),
    CHECK ((shelf_id IS NULL) = (slot_index IS NULL))
);

INSERT INTO books_new (
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source, spine_style
)
SELECT
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source, spine_style
FROM books;

DROP TABLE books;
ALTER TABLE books_new RENAME TO books;

CREATE INDEX idx_books_shelf_slot ON books (shelf_id, slot_index);
CREATE UNIQUE INDEX idx_books_shelf_slot_unique
    ON books (shelf_id, slot_index)
    WHERE shelf_id IS NOT NULL;
CREATE INDEX idx_books_quick_key ON books (quick_key) WHERE quick_key IS NOT NULL;
CREATE INDEX idx_books_title ON books (title COLLATE NOCASE);

CREATE TABLE narrations (
    id            INTEGER PRIMARY KEY,
    book_id       INTEGER NOT NULL UNIQUE REFERENCES books(id) ON DELETE CASCADE,
    path          TEXT NOT NULL,
    content_hash  TEXT NOT NULL,
    shape         TEXT NOT NULL CHECK (shape IN ('m4b', 'm4a', 'mp3-set')),
    duration_ms   INTEGER CHECK (duration_ms IS NULL OR duration_ms >= 0),
    source        TEXT NOT NULL DEFAULT 'scan' CHECK (source IN ('scan', 'acquisition')),
    missing       INTEGER NOT NULL DEFAULT 0 CHECK (missing IN (0, 1)),
    added_at      INTEGER NOT NULL
);
"#;

/// M10 remembers a pairing the reader undid.
///
/// Unpairing leaves both files in the library, so without a mark the next scan
/// would find the same two rows and pair them again. `auto_pair = 0` keeps the
/// scan from undoing an explicit choice; pairing the two again clears it.
const MIGRATE_V9_TO_V10: &str = r#"
ALTER TABLE narrations ADD COLUMN auto_pair INTEGER NOT NULL DEFAULT 1
    CHECK (auto_pair IN (0, 1));
ALTER TABLE narrations ADD COLUMN quick_key TEXT;
"#;

/// M11 gives a narration its chapter list. A folder set needs one chapter per
/// file in listening order; a single container starts with none until it
/// declares its own marks. Existing rows keep an empty list.
const MIGRATE_V10_TO_V11: &str = r#"
ALTER TABLE narrations ADD COLUMN chapters TEXT NOT NULL DEFAULT '[]';
"#;

/// M12 lets the download queue carry a narration. `downloads.format` gains
/// `audio`, so the queue can hold a `.m4b`, an MP3 set or a torrent row without
/// pretending it is an EPUB. The table is rebuilt for the CHECK, as the books
/// rebuilds are.
const MIGRATE_V11_TO_V12: &str = r#"
ALTER TABLE downloads RENAME TO downloads_old;
DROP INDEX IF EXISTS idx_downloads_state;
DROP INDEX IF EXISTS idx_downloads_md5;
CREATE TABLE downloads (
    id          INTEGER PRIMARY KEY,
    md5         TEXT NOT NULL,
    title       TEXT NOT NULL,
    authors     TEXT NOT NULL DEFAULT '[]',
    year        INTEGER,
    format      TEXT NOT NULL CHECK (format IN ('epub', 'pdf', 'audio')),
    source      TEXT NOT NULL DEFAULT '',
    mirror_urls TEXT NOT NULL DEFAULT '[]',
    state       TEXT NOT NULL DEFAULT 'queued'
                CHECK (state IN ('queued', 'running', 'completed', 'failed', 'cancelled')),
    bytes       INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER,
    error       TEXT,
    error_code  TEXT,
    book_id     INTEGER REFERENCES books(id) ON DELETE SET NULL,
    filename    TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    finished_at INTEGER,
    mirror      TEXT,
    phase       TEXT CHECK (phase IS NULL OR phase IN (
                    'queued', 'resolving', 'connecting', 'downloading',
                    'verifying', 'landing', 'preparing'))
);
INSERT INTO downloads (
    id, md5, title, authors, year, format, source, mirror_urls, state,
    bytes, total_bytes, error, error_code, book_id, filename,
    created_at, updated_at, finished_at, mirror, phase
)
SELECT
    id, md5, title, authors, year, format, source, mirror_urls, state,
    bytes, total_bytes, error, error_code, book_id, filename,
    created_at, updated_at, finished_at, mirror, phase
FROM downloads_old;
DROP TABLE downloads_old;
CREATE INDEX idx_downloads_state ON downloads (state, created_at);
CREATE INDEX idx_downloads_md5 ON downloads (md5);
"#;

/// M13 lets a multi-file narration report progress by part. A set row carries
/// which part is in flight and how many the narration has; a single file or a
/// torrent leaves both null, so the queue can keep saying "bytes" for them.
const MIGRATE_V12_TO_V13: &str = r#"
ALTER TABLE downloads ADD COLUMN part_number INTEGER;
ALTER TABLE downloads ADD COLUMN part_count INTEGER;
"#;

/// M14 carries an AudiobookBay jacket from the queued result to the Book it
/// becomes. The download row keeps the image URL while the queue is pending (so
/// an app restart still lands the cover), and `books.cover_source` gains the
/// acquisition provenance so the Flip can name it. The books rebuild mirrors
/// M9; only the two CHECK lists changed.
const MIGRATE_V13_TO_V14: &str = r#"
ALTER TABLE downloads ADD COLUMN cover_url TEXT;

CREATE TABLE books_new (
    id                  INTEGER PRIMARY KEY,
    content_hash        TEXT NOT NULL UNIQUE,
    quick_key           TEXT,
    path                TEXT NOT NULL,
    format              TEXT NOT NULL CHECK (format IN ('epub', 'pdf', 'audio')),
    title               TEXT NOT NULL,
    authors             TEXT NOT NULL DEFAULT '[]',
    series              TEXT,
    language            TEXT,
    description         TEXT,
    publisher           TEXT,
    published_date      TEXT,
    identifier          TEXT,
    page_count          INTEGER CHECK (page_count IS NULL OR page_count >= 0),
    cover_path          TEXT,
    cover_source        TEXT CHECK (cover_source IS NULL OR cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device', 'audiobookbay')),
    added_at            INTEGER NOT NULL,
    shelf_id            INTEGER REFERENCES shelves(id) ON DELETE RESTRICT,
    slot_index          INTEGER CHECK (slot_index IS NULL OR slot_index >= 0),
    file_description    TEXT,
    file_cover_path     TEXT,
    file_cover_source   TEXT CHECK (file_cover_source IS NULL OR file_cover_source IN (
                            'embedded', 'rendered', 'generated',
                            'open_library', 'internet_archive', 'device', 'audiobookbay')),
    spine_style         TEXT CHECK (spine_style IS NULL OR spine_style IN (
                            'art', 'cloth', 'typography')),
    CHECK ((shelf_id IS NULL) = (slot_index IS NULL))
);

INSERT INTO books_new (
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source, spine_style
)
SELECT
    id, content_hash, quick_key, path, format, title, authors, series, language,
    description, publisher, published_date, identifier, page_count, cover_path,
    cover_source, added_at, shelf_id, slot_index,
    file_description, file_cover_path, file_cover_source, spine_style
FROM books;

DROP TABLE books;
ALTER TABLE books_new RENAME TO books;

CREATE INDEX idx_books_shelf_slot ON books (shelf_id, slot_index);
CREATE UNIQUE INDEX idx_books_shelf_slot_unique
    ON books (shelf_id, slot_index)
    WHERE shelf_id IS NOT NULL;
CREATE INDEX idx_books_quick_key ON books (quick_key) WHERE quick_key IS NOT NULL;
CREATE INDEX idx_books_title ON books (title COLLATE NOCASE);
"#;

/// Give the narration its own place, separate from the reader's document.
///
/// Older rows stored the narration's millisecond in the same `locator` field as
/// the reader's CFI, so whichever side moved last erased the other. The exact
/// audio place moves to its own column; a reader locator is left alone and a
/// legacy `audio:<ms>` locator is converted, not kept as a fake text place.
const MIGRATE_V14_TO_V15: &str = r#"
ALTER TABLE reading_state ADD COLUMN audio_position_ms INTEGER;

UPDATE reading_state
   SET audio_position_ms = CAST(substr(locator, 7) AS INTEGER)
 WHERE locator LIKE 'audio:%'
   AND substr(locator, 7) GLOB '[0-9]*';

UPDATE reading_state SET locator = NULL WHERE locator LIKE 'audio:%';
"#;

/// M16 turns `shelves.capacity` (a slot count) into `shelves.width_px` (a width
/// budget). The column add and drop are plain SQL; the per-shelf arithmetic is
/// done in Rust because SQLite cannot correlate a subquery to the updated row
/// (no LATERAL join), and because the spine width the wall draws lives in
/// [`crate::spine_width`], not in SQL.
///
/// A shelf that holds books is set to exactly what those books spend (spine
/// widths plus one gap between each pair), so an existing library loses
/// nothing and gains no room it did not have. An empty shelf keeps the added
/// column's default, because there is nothing for it to be full of.
/// The migration arms are conditional SQL: the phone that ran the pre-rebase
/// 0.1.31 shelf build already carries `width_px` and `book_pose.foot_offset`,
/// and a plain `ADD COLUMN` aborts the upgrade there (`user_version` said 13,
/// the columns said otherwise). Each arm checks `pragma_table_info` and runs
/// only when its column is genuinely missing.
const MIGRATE_V15_TO_V16_ADD: &str = r#"
ALTER TABLE shelves ADD COLUMN width_px INTEGER NOT NULL DEFAULT 640
    CHECK (width_px > 0);
"#;

const MIGRATE_V15_TO_V16_DROP: &str = r#"
ALTER TABLE shelves DROP COLUMN capacity;
"#;

/// A reader-set lean: one signed number per posed book, in a side table.
///
/// `books` has been rebuilt twice (v5 for `cover_source`, v7 for `spine_style`)
/// and each rebuild is a careful `foreign_keys OFF` dance; pose is decoration
/// and must not ride on that table. One row per *posed* book, not per book:
/// absence means `0`, so a library nobody has posed stores nothing and needs no
/// backfill. Positive tips right, matching the shipped planner.
///
/// The batch is additive: `CREATE TABLE IF NOT EXISTS` plus no backfill. It
/// also runs from the shelf-shape convergence, because a released database
/// stamped 9..=15 never crossed the below-nine arm that first created it.
const MIGRATE_V8_TO_V9_POSE: &str = r#"
CREATE TABLE IF NOT EXISTS book_pose (
    book_id     INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    lean_deg    REAL NOT NULL DEFAULT 0
                CHECK (lean_deg >= -10 AND lean_deg <= 10),
    updated_at  INTEGER NOT NULL
);
"#;

/// M12 adds the second pose a reader can set: the foot offset.
///
/// It rides in `book_pose` beside `lean_deg` rather than as a column on
/// `books`. Both are the same kind of value — a nudge the reader made to how
/// one binding sits on its shelf — and `books` has been rebuilt twice (v5,
/// v7); pose must not ride on the table that gets rebuilt. The column is
/// plainly additive: existing rows take the default `0`, so an upgraded
/// library reads every book flush and needs no backfill.
///
/// Numbered 12 because the schema versions are pre-assigned across the shelf
/// tickets: ticket 02 holds 11, so this branch sorts after it and the arm is
/// independent of whatever 11 adds. The bound mirrors
/// [`crate::models::MAX_FOOT_OFFSET_PX`]: no shelf in the app is anywhere near
/// a metre wide, so ±600 scene px is the honest edge of a hand-placed foot.
/// The service refuses beyond it, never clamps.
const MIGRATE_V16_TO_V17: &str = r#"
ALTER TABLE book_pose ADD COLUMN foot_offset REAL NOT NULL DEFAULT 0
    CHECK (foot_offset >= -600 AND foot_offset <= 600);
"#;

/// Bring the database up to [`SCHEMA_VERSION`], or fail if it is newer.
///
/// The migration runs in one transaction, so a failed fresh install leaves no
/// half-built catalog. Reopening an already-migrated database is a no-op.
pub fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

    if version == SCHEMA_VERSION {
        return Ok(());
    }
    if version > SCHEMA_VERSION {
        log_event(
            Level::Error,
            "migrations",
            &format!("database schema {version} is newer than supported {SCHEMA_VERSION}"),
        );
        return Err(Error::UnsupportedSchema {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }

    if version == 0 {
        log_event(
            Level::Info,
            "migrations",
            &format!("created a new schema at version {SCHEMA_VERSION}"),
        );
    } else {
        log_event(
            Level::Info,
            "migrations",
            &format!("upgraded database schema {version} -> {SCHEMA_VERSION}"),
        );
    }

    // SQLite refuses to change foreign-key enforcement inside a transaction, so
    // the books rebuilds (v5 for `cover_source`, v7 for `spine_style`, v14 for
    // the acquisition provenance) happen with enforcement off. Existing child
    // rows are preserved and resolve the new table by name.
    let rebuild_books = version < 14;
    if rebuild_books {
        conn.pragma_update(None, "foreign_keys", "OFF")?;
    }

    let tx = conn.transaction()?;
    if version == 0 {
        tx.execute_batch(SCHEMA_V2)?;
    } else if version == 1 {
        tx.execute_batch(MIGRATE_V1_TO_V2)?;
    }
    if version < 3 {
        tx.execute_batch(MIGRATE_V2_TO_V3)?;
    }
    if version < 4 {
        tx.execute_batch(MIGRATE_V3_TO_V4)?;
    }
    if version < 5 {
        tx.execute_batch(MIGRATE_V4_TO_V5)?;
    }
    if version < 6 {
        tx.execute_batch(MIGRATE_V5_TO_V6)?;
    }
    if version < 7 {
        tx.execute_batch(MIGRATE_V6_TO_V7)?;
    }
    if version < 8 {
        tx.execute_batch(MIGRATE_V7_TO_V8)?;
    }
    if version < 9 {
        tx.execute_batch(MIGRATE_V8_TO_V9)?;
        tx.execute_batch(MIGRATE_V8_TO_V9_POSE)?;
    }
    if version < 10 {
        tx.execute_batch(MIGRATE_V9_TO_V10)?;
    }
    if version < 11 {
        tx.execute_batch(MIGRATE_V10_TO_V11)?;
        tx.execute_batch(SHELF_OBJECT_MIGRATION)?;
    }
    if version < 12 {
        tx.execute_batch(MIGRATE_V11_TO_V12)?;
    }
    if version < 13 {
        tx.execute_batch(MIGRATE_V12_TO_V13)?;
    }
    if version < 14 {
        tx.execute_batch(MIGRATE_V13_TO_V14)?;
    }
    if version < 15 {
        tx.execute_batch(MIGRATE_V14_TO_V15)?;
    }
    if version < SCHEMA_VERSION {
        // Shelf shape (16..20) converges by inspecting the tables, not by
        // trusting `user_version` alone. A released 0.3.x database sits at
        // 15 with no shelf tables at all: the pre-0.4.0 ladder created
        // `book_pose` only below 9 and `shelf_object` only below 11, so
        // the 16..20 arms must create what they alter. The same guards
        // carry a database whose stamp was rewound after a partial run,
        // and the pre-rebase shelf build that already has `width_px`.
        converge_shelf_shape(&tx)?;
    }
    if version < 21 {
        // Data repair, not schema: shelves packed to the prototype's 640 px
        // floor plan split onto new shelves at the drawn board (see
        // `board_fit`), and every shelf's stored width caps at the board.
        board_fit::fit_shelves_to_drawn_board(&tx)?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    if rebuild_books {
        conn.pragma_update(None, "foreign_keys", "ON")?;
    }
    Ok(())
}

/// Whether `table` carries `column`. A missing table reports no columns,
/// which is the answer the convergence below needs: create, then alter.
fn table_has_column(tx: &rusqlite::Transaction<'_>, table: &str, column: &str) -> Result<bool> {
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
        rusqlite::params![table, column],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Whether the `shelf_object` depth CHECK already allows `top`. SQLite
/// stores the CREATE statement verbatim, and `top` appears in it only
/// once the stack rebuild (or a later shape) has run.
fn shelf_object_allows_top(tx: &rusqlite::Transaction<'_>) -> Result<bool> {
    let sql: Option<String> = tx
        .query_row(
            "SELECT sql FROM sqlite_master
             WHERE type = 'table' AND name = 'shelf_object'",
            [],
            |row| row.get(0),
        )
        .ok();
    Ok(sql.is_some_and(|sql| sql.contains("'top'")))
}

/// Whether the anchor unique index already excludes `top` (schema 23).
///
/// Like [`shelf_object_allows_top`], this reads the stored SQL verbatim:
/// the partial index is the only `idx_shelf_object_anchor` whose text
/// mentions `'top'`, and the older rebuilds in `migrations/stack.rs` and
/// above still emit the one-object-per-anchor form, so the check must run
/// after every rebuild in [`converge_shelf_shape`].
fn shelf_object_anchor_excludes_top(tx: &rusqlite::Transaction<'_>) -> Result<bool> {
    let sql: Option<String> = tx
        .query_row(
            "SELECT sql FROM sqlite_master
             WHERE type = 'index' AND name = 'idx_shelf_object_anchor'",
            [],
            |row| row.get(0),
        )
        .ok();
    Ok(sql.is_some_and(|sql| sql.contains("'top'")))
}

/// Whether the `shelf_object` kind CHECK already allows `dragon` (schema 24).
fn shelf_object_allows_dragon(tx: &rusqlite::Transaction<'_>) -> Result<bool> {
    let sql: Option<String> = tx
        .query_row(
            "SELECT sql FROM sqlite_master
             WHERE type = 'table' AND name = 'shelf_object'",
            [],
            |row| row.get(0),
        )
        .ok();
    Ok(sql.is_some_and(|sql| sql.contains("'dragon'")))
}

/// Bring every shelf table (16..24) to its final shape, asking the
/// tables what is already there. Each step is a no-op when a database
/// already carries that step's result, whichever `user_version` it was
/// stamped with, and creates the table it needs when one is absent:
///
/// * `shelves`: `width_px` added when missing, backfilled from the
///   books while `capacity` still stands, then `capacity` dropped —
///   the pre-rebase shelf build and a half-run sixteen both land here.
/// * `book_pose`: created when absent (a released database never
///   crossed the below-nine arm), `foot_offset` added when missing.
/// * `stack_member`: created when absent.
/// * `shelf_object`: created at its first shape when absent, rebuilt
///   for `top` only when its CHECK lacks it (preserving an
///   `after_book_id` a rewound database already carries),
///   `after_book_id` added when missing, rebuilt to the styled
///   twenty shape only when `print_variant` is missing, and
///   `scale_pct` added when missing, the anchor unique index made
///   partial (excluding `top`) when its stored SQL does not already say
///   so, and the kind CHECK rebuilt to accept `dragon` when its stored
///   SQL does not already say so. A database
///   rewound from nineteen or twenty therefore keeps its anchors and
///   styling instead of being rebuilt back to defaults. The scale is
///   added before the index because the styled rebuild creates the table
///   afresh and would drop a column added before it; the index follows
///   the scale for the same reason — every rebuild above recreates the
///   old one-object-per-anchor index, and convergence is what replaces
///   it. The dragon rebuild runs last so it preserves every column and
///   index the steps above established.
fn converge_shelf_shape(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    // Shelves: capacity era to width era, whichever column stands.
    let has_width_px = table_has_column(tx, "shelves", "width_px")?;
    let has_capacity = table_has_column(tx, "shelves", "capacity")?;
    if !has_width_px {
        tx.execute_batch(MIGRATE_V15_TO_V16_ADD)?;
    }
    if has_capacity {
        give_every_shelf_a_width(tx)?;
        tx.execute_batch(MIGRATE_V15_TO_V16_DROP)?;
    }

    // Pose: the table, then its foot column.
    tx.execute_batch(MIGRATE_V8_TO_V9_POSE)?;
    if !table_has_column(tx, "book_pose", "foot_offset")? {
        tx.execute_batch(MIGRATE_V16_TO_V17)?;
    }

    // Objects and stacks: the base table first so the rebuilds below
    // have something to read, then each widening guarded by shape.
    tx.execute_batch(SHELF_OBJECT_MIGRATION)?;
    if shelf_object_allows_top(tx)? {
        tx.execute_batch(STACK_TABLE_MIGRATION)?;
    } else if table_has_column(tx, "shelf_object", "after_book_id")? {
        tx.execute_batch(STACK_TABLE_MIGRATION)?;
        tx.execute_batch(SHELF_OBJECT_TOP_WITH_AFTER_MIGRATION)?;
    } else {
        tx.execute_batch(STACK_MIGRATION)?;
    }
    if !table_has_column(tx, "shelf_object", "after_book_id")? {
        tx.execute_batch(SHELF_OBJECT_AFTER_MIGRATION)?;
    }
    if !table_has_column(tx, "shelf_object", "print_variant")? {
        tx.execute_batch(SHELF_OBJECT_STYLE_MIGRATION)?;
    }
    if !table_has_column(tx, "shelf_object", "scale_pct")? {
        tx.execute_batch(SHELF_OBJECT_SCALE_MIGRATION)?;
    }
    if !shelf_object_anchor_excludes_top(tx)? {
        tx.execute_batch(SHELF_OBJECT_MANY_TOP_MIGRATION)?;
    }
    if !shelf_object_allows_dragon(tx)? {
        tx.execute_batch(SHELF_OBJECT_DRAGON_MIGRATION)?;
    }
    Ok(())
}

/// Set every shelf's `width_px` to exactly what its books spend, so existing
/// libraries migrate full-but-intact: nothing is evicted, and no shelf gains
/// room it did not already have.
///
/// The width of each book is derived from the same identity hash the wall uses
/// ([`crate::spine_width::spine_width_px`]); the gaps come from
/// [`crate::shelf_room`]. Runs between adding `width_px` and dropping
/// `capacity`, while the books' shelf ids are still authoritative.
fn give_every_shelf_a_width(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    let shelves: Vec<i64> = {
        let mut statement = tx.prepare("SELECT id FROM shelves ORDER BY ordinal")?;
        statement
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?
    };

    for shelf_id in shelves {
        let widths: Vec<i64> = {
            let mut statement = tx.prepare(
                "SELECT content_hash, title, authors FROM books
                 WHERE shelf_id = ?1 ORDER BY slot_index, title COLLATE NOCASE, id",
            )?;
            let rows = statement.query_map([shelf_id], |row| {
                let hash: String = row.get(0)?;
                let title: String = row.get(1)?;
                let authors: String = row.get(2)?;
                Ok((hash, title, authors))
            })?;
            let mut widths = Vec::new();
            for row in rows {
                let (hash, title, authors) = row?;
                let authors: Vec<String> = serde_json::from_str(&authors).unwrap_or_default();
                widths.push(crate::spine_width::spine_width_px(&hash, &title, &authors));
            }
            widths
        };

        if !widths.is_empty() {
            let width_px = crate::shelf_room::required_room_px(widths);
            tx.execute(
                "UPDATE shelves SET width_px = ?1 WHERE id = ?2",
                rusqlite::params![width_px, shelf_id],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
