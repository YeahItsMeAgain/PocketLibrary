# 06: Shelves are room — create them, and move books by width

**Status:** resolved — merged as `feat/shelf-scenes-06` (schema 9)
**Decision:** `../capacity.md`
**Blocked by:** nothing. Do this **before** ticket 03.

## What to build

A shelf stops holding "12 books" and starts holding a **width**. The reader can add
shelves, and books move between them by room.

Today `set_shelf_capacity` writes the same `capacity` to *every* shelf — a global
setting pretending to be a per-shelf property — and a shelf is seeded once at
migration time with no way to add another.

## The schema

```sql
-- v9, additive then subtractive on `shelves` ONLY
ALTER TABLE shelves ADD COLUMN width_px INTEGER NOT NULL DEFAULT 640
    CHECK (width_px > 0);
ALTER TABLE shelves DROP COLUMN capacity;
```

Verified on the shipped SQLite (3.46, bundled): both statements succeed against the
v8 `shelves` table. **Do not rebuild `books`** — nothing cascades from this column,
and the two previous rebuilds (v5, v7) were for `books` and were delicate.

Keep `shelves.ordinal UNIQUE`: the wall is a finite ordered space (ADR 0003), so a
new shelf appends at the end.

## Migration

> **Correction (2026-12-06, from a survey of the real code).** The SQL originally
> sketched here is not valid SQLite: `width_of(book)` is a pseudo-function and a
> `FROM` subquery cannot correlate to the outer `shelves.id` (SQLite has no
> LATERAL). Do the arithmetic **in Rust**: for each shelf, select its books,
> compute each spine width in Rust, then `UPDATE shelves SET width_px = ?`.

For each shelf, before dropping the column: `width_px = Σ spineWidth(book) +
(books - 1)` gaps, floored at 1.

The width a book occupies is the one the UI already draws: 27–34 px derived from
its seed in `src/library/spine.ts:shelfSpineStyle()` — FNV-1a over
`contentHash || title|authors`, then `27 + (seed % 8)`. **No Rust code computes a
spine width today**, so this formula has to be ported (u32 wrapping multiply, not
`Math.imul`; unsigned shift). Pin the port with a test whose expected values come
from the TypeScript, not from a second copy of the same arithmetic — otherwise an
old shelf's "full" will not match what the row draws.

Result: every existing shelf comes back **exactly full**, with all its books, in
order. Checked on a 12-book shelf: 358 px of spines + 11 gaps → `width_px` 369,
free 0, books still 12.

## API

```rust
pub fn create_shelf(&self, width_px: i64) -> ApiResult<Shelf>;     // ordinal = max + 1
pub fn set_shelf_width(&self, shelf_id: i64, width_px: i64) -> ApiResult<i64>;
pub fn shelf_room(&self, shelf_id: i64) -> ApiResult<Room>;         // used_px, free_px
```

- `set_shelf_width` **refuses** when the new width is smaller than what the shelf
  already holds, naming used and requested. It never evicts.
- `move_book` exists and already keeps both shelves contiguous; its capacity test
  (`src/library/useShelfDrag.ts:235`, `core/src/service/catalog.rs`) becomes a room
  test.
- `set_shelf_capacity` is removed. Anything still calling it is a bug.

## The rule that must hold

**A shelf with no room refuses; it never squeezes and never drops.**

`.spine` is `flex: 0 1 var(--w)`, so spines *do* compress — and
`tests/e2e/shelf-lean.spec.ts:343` already asserts every spine keeps its declared
`offsetWidth`. At 390 × 844 the row is ~352 px and twelve spines need 335–419 px,
so a 12-book shelf is already at the edge. Compression is not the way out.

Refusals must carry numbers ("needs 34 px, 12 px free"), because a bare "full" is
what made the old behaviour feel arbitrary.

## Verification

- **Room, not count.** A shelf accepts a 7th thin book when the first six are thin,
  and refuses the same 7th when they are wide.
- **A stack spends its width.** A ~210 px pile on a 640 px shelf leaves ~430 px.
- **Shrink refuses**, changing nothing, and names the overflow.
- **No squeeze.** After any accepted move, every spine's `offsetWidth` equals its
  declared width.
- **Migration.** A 12-book shelf returns with 12 books, same order, `free_px` 0.
- **Create then move.** A new shelf appends last, takes a book, and the source
  compacts.
- Unit: the room calculation is a pure function — test it without a browser.

## Notes

- `shelf_capacity` in `settings` is left in place by the migration. It is dead but
  harmless, and keeping it makes a revert trivial. Do not read it.
- This deliberately does not add a visual shelf editor. A number is enough.
- Ticket 03 (stacks) depends on this: a stack's width is what a shelf spends.
