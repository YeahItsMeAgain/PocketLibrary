# Capacity is room, and the reader makes shelves

**Status:** decision — closes the blocker on ticket 03
**Taken:** 2026-12-06, by the user: *"the capacity should be how much room we have,
the user should be able to create shelves and move books between them."*

## The decision

`capacity` stops being a slot count and becomes a **width budget**: how much shelf
there is to fill. A shelf is full when it has no room left, not when it has N
books.

That is the model a real bookcase already has, and it is what the prototypes were
doing all along — B measured 558/560 px, not 12/12 slots.

Three consequences, all of them required by the sentence above:

1. **A stack costs its real width**, not a slot. A pile is ~200–240 px of shelf, so
   it occupies the room seven thin spines would. Nothing special is needed: it is
   the same budget, spent in one go.
2. **The reader can create shelves.** Today `shelves` is seeded with one row and
   `set_shelf_capacity` updates *every* shelf at once. That is a global setting
   pretending to be a per-shelf property.
3. **Books move between shelves by room**, refusing honestly when the target has
   none left.

## What this costs in the schema

`shelves.capacity` is a count today: `INTEGER NOT NULL DEFAULT 12 CHECK (> 0)`,
written to every row by `set_shelf_capacity`. Turn it into a width:

```sql
-- v9
ALTER TABLE shelves ADD COLUMN width_px INTEGER NOT NULL DEFAULT 640
    CHECK (width_px > 0);
-- capacity becomes derived, not stored: the reader no longer sets a count.
ALTER TABLE shelves DROP COLUMN capacity;
```

Notes that matter:

- **`DROP COLUMN` is supported** on the SQLite the app ships, but a *books* rebuild
  is not needed here — the column is only on `shelves`, which nothing cascades
  from. Do **not** rebuild `books` for this.
- A default `width_px` of ~640 is roughly a dozen thin spines with room to lean.
  It is a **floor plan**, not a limit, and the reader can change it per shelf.
- Keep `shelves.ordinal UNIQUE` — shelf order is still the wall's order.

### Storing the pose

Stack pose and per-book lean already need somewhere to live
(`book_pose`, `issues/05-per-book-pose.md`). A stack is the same shape:

```sql
CREATE TABLE stack_member (
    book_id   INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    stack_id  INTEGER NOT NULL,          -- the bottom book's id
    position  INTEGER NOT NULL,          -- 0 = on the shelf, ascending
    yaw_deg   REAL NOT NULL DEFAULT 0,
    dx_px     REAL NOT NULL DEFAULT 0,
    dz_px     REAL NOT NULL DEFAULT 0
);
```

`position` makes the bottom-first order a stored fact rather than a DOM trick —
that was the prototype's most expensive bug (ticket 03's notes).

## The part that is easy to get wrong

**A full row cannot simply shrink to fit.** `.spine` is `flex: 0 1 var(--w)`, so
spines *do* compress — and `tests/e2e/shelf-lean.spec.ts` already asserts a spine
**keeps its declared width**. At the phone viewport (390 × 844) the row is ~352 px
and twelve 27–34 px spines need 335–419 px, so a 12-book shelf is already at or
past its limit.

So the honest rule is the one the whole spec has been circling:

> A shelf that is out of room **refuses**. It never squeezes books, and it never
> silently drops one.

Refusal text must say how much room is needed and what is free, because "full"
without a number is what made the old behaviour feel arbitrary.

## Migration

> **Correction (2026-12-06).** The SQL sketch below is wrong on two counts: there
> is no `width_of()` function, and SQLite cannot correlate a `FROM` subquery to
> the outer `shelves.id`. Compute each shelf's width in Rust from the same FNV-1a
> / `27 + seed % 8` rule the UI uses, then write `width_px`. The rest of the plan
> below holds.

Existing libraries cannot lose books, so:

1. Add `width_px` with a default.
2. For each shelf, set `width_px = (books on it × widest spine on it) + gaps`,
   **rounded up**. Every existing shelf is therefore exactly full — nothing is
   evicted and nothing is silently given space it did not have.
3. Drop `capacity`. Keep the `shelf_capacity` setting row (harmless, and reverting
   is easier if it is still there).

There is no re-layout step: books keep their `slot_index` and their order. Only the
meaning of "full" changes.

## Create and move

New API surface, matching the existing shapes in `core/src/api.rs`:

```rust
pub fn create_shelf(&self, width_px: i64) -> ApiResult<Shelf>;      // append at ordinal max+1
pub fn set_shelf_width(&self, shelf_id: i64, width_px: i64) -> ApiResult<i64>;
pub fn shelf_room(&self, shelf_id: i64) -> ApiResult<Room>;          // used_px, free_px
```

- `create_shelf` appends; the wall is a finite ordered space (ADR 0003), so new
  shelves go at the bottom of the wall, not the top.
- `set_shelf_width` replaces `set_shelf_capacity`'s global sweep. Shrinking a shelf
  below what it holds must **refuse**, naming the overflow — same rule as a move.
- `move_book` already exists and already keeps both shelves contiguous. Its
  capacity check (`targetCount >= targetShelf.capacity` in
  `src/library/useShelfDrag.ts:235`) becomes a room check.

## Out of scope

- Auto-arranging books into shelves by size. ADR 0003 rejects automatic reflow.
- A visual shelf-building tool (drag a shelf taller/wider). The number is enough
  for this pass.
- Changing what a spine is. Widths stay 27–34 px.

## Tests

- **Room, not count.** A shelf with room for 6 thin spines accepts a 7th if the
  first six are thin; the same shelf refuses when they are wide.
- **A stack spends its width.** Placing a 210 px pile on a 640 px shelf leaves
  ~430 px, and the next book uses it.
- **Shrink refuses.** Setting a shelf narrower than its contents fails and changes
  nothing.
- **No squeeze.** After any accepted move, every spine's `offsetWidth` equals its
  declared width — the existing lean assertion, applied to capacity.
- **Migration is full-but-intact.** An old 12-book shelf comes back with all 12
  books, in order, and `free_px` of 0.
- **Create then move.** A new shelf is appended last, accepts a book, and the
  source shelf compacts.
