# 05: Per-book pose — a reader-set lean

**Status:** resolved — merged as `feat/shelf-scenes-05` (schema 10)
**Blocked by:** nothing. Ships independently of 01, 02 and 03.
**Mechanics:** read `../per-book-pose.md` first. It has the numbers this ticket
depends on.

## What to build

A book can be given its own angle, stored, and kept. Today the row planner
decides every lean from the book's id; after this the reader decides and the row
only clamps.

The rotation already exists. `planLeans()` returns a `Map<bookId, Lean>` and
`poseShelfLeans()` writes `--lean`, `transform-origin` and a one-sided margin
onto each spine. **Nothing about the row's architecture changes** — what changes
is who sets the number and that it is persisted.

## The shape

- `book_pose(book_id, lean_deg, updated_at)` — a side table, not columns on
  `books`. `books` has been rebuilt twice already (v5, v7) and pose must not ride
  on that. Absence of a row means `0`, so an unposed library stores nothing.
- `lean_deg` is signed: **positive tips right**, matching `Lean.direction`.
- Range: reject anything beyond a fixed maximum rather than clamping silently.
  (Pick the maximum from `../per-book-pose.md`; 8° already costs a whole spine
  of room, so a limit near ±8–10° is defensible.)
- Migration: `CREATE TABLE IF NOT EXISTS`, bump `SCHEMA_VERSION` to 9. Additive,
  no rebuild, no backfill.

## Corrections from the code (2026-12-06)

- **`skipNext = true`** (`dressing.ts:95-96`) is what forbids inward pairs today,
  and `tests/unit/shelf-dressing.test.ts:78-86` pins it. Rewrite that test to the
  clearance rule; do not delete it.
- **The computed angle must stay the default.** `leanDegrees(id) = 4 + ((id * 7) % 5)`
  and `tests/e2e/shelf-lean.spec.ts:347-359` asserts exactly that for every
  leaning book. A reader-set angle is an override, not a replacement: an unposed
  row must still scatter as it does today.
- **There is no UI affordance for an angle.** The detail panel is already near
  the structure budget; add the smallest honest control (a lean input in the
  detail panel or the per-book edit form) and one `platform.setBookLean`. Do not
  put a gesture on the spine — ticket 01 is splitting that pointer gesture.
- **Three mirrors for the version:** `core/src/lib.rs`, the mock's
  `MOCK_APP_INFO.schemaVersion`, and `tests/e2e/smoke.spec.ts:18`, or the docs
  gate and the smoke test fail.
- **Prefer not to change `Book`'s shape at all.** `book_from_row` is positional
  against `BOOK_COLUMNS`, and `core/tests/command_api.rs:69-96` builds a `Book`
  literal. Read the pose separately and merge it in the API layer.
- **Backup:** `core/src/backup.rs` round-trips library state; a posed book must
  survive it. Check and test.

## Turning the planner into a clamp

The veto rules in `planLeans()` encode "a lean is a physical accident":

- needs a neighbour ≥ `MIN_SUPPORT` (8 px) taller;
- one lean per pair;
- refuses when the row cannot afford `footOut`.

**A reader-set pose drops all three.** A hand-placed book leans because the
reader wants it to. The planner's job becomes: given the stored angle and the
row's real slack, apply the largest angle that fits, and say so when it is less.

### Two books leaning toward each other are legal, but cost double

An earlier draft of this ticket said they must always refuse. **That is wrong,
and the prototype disproves it**: a 6-book row with four inward-leaning adjacent
pairs fits with **0.00 px of painted overlap**.

The geometry: a book leaning right pivots on its right foot and throws its head
right; its neighbour leaning left throws its head left. Both heads end up in the
**same** inter-book gap. So the pair is legal *if and only if* that one gap can
hold **both** `footOut`s — the cost doubles, it does not become infinite.

What must still refuse is a pair whose combined heads exceed the gap between
them, and any pair where one head would pass *through* the other's body. Encode
it as room, not as a prohibition: give the gap the sum of the two reserves and
let the clamp decide, rather than banning the arrangement.

## The constraint that will bite

A turned spine's painted box grows from `w` to `w·cos θ + h·sin θ` — a 30 × 222
spine at 8° is **61 px wide**, not 30. Do **not** widen the layout box to match:
that reflows the row and is exactly the C-vs-B trade already settled in favour of
B.

Keep layout untouched and reserve the room with a **one-sided margin**, which is
what `poseShelfLeans()` already does. The margin is layout (predictable reflow);
the rotation is paint (box stays declared size).

Consequence to accept and test: a posed book pushes its neighbours along, so a
pose can change whether the row fits. On a full row it must refuse, and the
refusal must say "move a book or make room", not fail silently.

## Verification

- **The layout box does not grow.** After posing, every spine's `offsetWidth` is
  unchanged. Only margins and paint differ. Clamping the layout box is the
  tempting wrong fix — assert against it.
- **A no-op library is byte-identical.** 12 books at 0° render the same row width
  as today.
- **Foot on the board.** Lowest painted pixel within 1.5 px of the board line; no
  corner dips below it.
- **No paint over a neighbour.** `minGap >= 0.9` across a 30-seed sweep,
  *including two adjacent books leaning toward each other* — these are legal
  when the shared gap holds both wedges, so assert clearance, not refusal.
- **Round-trip.** A signed angle survives reload, and moving the book to another
  shelf keeps its pose — it is a property of the binding, like width and wear.
- **Refusal is honest.** When the row cannot afford `footOut`, the reader is told
  how much it could afford rather than the book springing back on the next visit.
- **Reduced motion.** No transition on the pose write.
- Unit: the clamp is a pure function of `(lean_deg, spine height, row slack)`;
  test it without a browser.
- **Clamp the whole row, not just the book being dragged.** A per-book clamp lets
  a stored preset overflow the case while each book looks individually legal —
  the prototype did exactly this (row used 416 of 376 px). Scale every lean by
  one common factor until the row fits.

## Notes

- **Do not silently store an angle and render a smaller one.** That produces a
  book that changes pose between visits, which reads as a bug forever.
- This is a per-book *lean*, in the shelf's own plane, so it needs **no camera
  change** — unlike stacks (ticket 03), which cannot exist at the current pitch.
  That is why this can ship now.
- Prior art: `poseShelfLeans()` (suspends transitions, commits the cleared row
  before measuring, restores transitions), `tests/e2e/shelf-lean.spec.ts`
  (geometry, `minGap`), `tests/unit/shelf-dressing.test.ts` (pure planner).
- The lean/wear rules are in `.scratch/shelf-lean-wear/spec.md`; read it before
  touching `planLeans`.
