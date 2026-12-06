# Per-book pose in the app: the mechanics

**Status:** design answer — feeds ticket 03 and a new ticket 05
**Question:** the user wants *"it per book in the app also — figure out the
mechanics."*
**Evidence:** the prototype (`.scratch/shelf-scenes/prototype/stack-pose/`), the
shipped row (`src/library/Shelf.tsx`, `src/styles/spines.css`,
`src/library/spine/shelfLeans.ts`), the schema (`core/src/migrations.rs`).

## The headline: half of it already exists

The app **already rotates every spine independently**. `planLeans()` returns a
`Map<bookId, Lean>`, and `poseShelfLeans()` writes a per-element
`--lean`, `transform-origin` and one-sided margin onto each spine. There is no
row-wide transform anywhere.

So "per book" is not a new architecture. It is a change in **who decides**, and
that is the whole difficulty:

| | Today | Wanted |
|---|---|---|
| who sets a book's angle | the row planner, from the book's id | the reader, per book |
| what it means | a lean against a taller neighbour | a pose, in any direction |
| stored? | no — recomputed from `id` every layout | must be stored |
| legal range | one lean per pair, 4–8°, onto a taller neighbour | free, but clamped by neighbours |

That is the real content of the ticket: the rotation is already there, the
**ownership and the persistence** are what change.

## Why "per book" needs almost no new geometry

A spine is a box `w × h` rotated about a foot corner. Per book, the only new
input is one signed number, and the existing machinery absorbs it:

- `--lean` becomes the reader's value rather than `direction * degrees`;
- `transform-origin` picks the foot corner on the lean side, which
  `poseShelfLeans()` already computes;
- the reserved room is `footOut = ceil(h · sin|θ|)`, which the planner already
  computes.

What must change is the **planner's veto rules**. Today they encode "a lean is a
physical accident":

- it needs a neighbour at least `MIN_SUPPORT` (8 px) taller;
- one lean per pair, so a neighbour cannot also lean;
- it refuses when the row cannot afford `footOut`.

A reader-set pose drops all three. A hand-placed book leans because the reader
wants it to, not because a taller book caught it — and a half-empty row of three
books leaning in five directions is a legitimate arrangement. The planner
becomes a **clamp**, not an author.

## The two hard constraints, both measured

### 1. A turned book needs `h · sin θ` of room, and the row has none

At the app's real dimensions — `shelfSpineStyle()` gives width `27 + seed % 8`
(27–34 px) and height `198 + (seed >> 3) % 41` (198–238 px), with a 1 px gap:

| Angle | `footOut` (198–238 px tall) | In units of a spine width |
|---|---|---|
| 2° | 7–9 px | **0.26 spines** |
| 4° | 14–17 px | **0.52 spines** |
| 6° | 21–25 px | **0.78 spines** |
| 8° | 28–34 px | **~1.04 spines** |
| 10° | 35–42 px | **~1.30 spines** |

A full shelf has 12 slots and 1 px gaps — a 12-book row of ~30 px spines is
about 371 px wide. **Any lean costs about a quarter of a book's width in room,
and 8° costs a whole book.** This is the same finding as the misalign
prototype's ~10 px seam, at the app's own spine width.

So the honest rule is the one ticket 01 already reached: **the clamp is the
feature.** A reader can set any angle they like, and the row applies the largest
angle that fits, saying so. On a packed row that is usually a few degrees; to
get a real lean the reader must first make room.

### 2. Turning a book does not make it wider — it makes it *taller*

This is the one that bites, and it is why a naive implementation will look broken:

A spine is 30 × 222. Rotate it 8° about a foot corner and its bounding box
becomes `w·cos θ + h·sin θ` wide — **61 px**, not 30. The painted box roughly
doubles. (At 6° it is 53 px.)

In a flex row this means one of two things happens, and both are wrong:

- the element's **layout** width is unchanged (a transform does not affect
  layout), so neighbours do not move and the painted spine overlaps them — and
  `.v4-books` is `overflow: hidden`, so it is also visible to the case edge;
- if you instead widen the *layout* box to match, the row jumps and every later
  book reflows — which is precisely the C-vs-B trade the spec already settled in
  favour of B.

**The mechanism that works:** keep layout untouched and reserve the space with a
**one-sided margin**, exactly as `poseShelfLeans()` does today. `margin-right:
footOut` for a right lean, `margin-left` for a left one. The margin is layout, so
the row reflows predictably; the rotation is paint, so the box stays the
declared size. This is already the shipped pattern — do not invent a second one.

The consequence to accept: **a leaned book's margin pushes its neighbours
along.** That is correct (the wedge is real) but it means a per-book pose can
change the row's fit, and on a full row it will refuse. That refusal is the
honest behaviour.

## The data model

One number per book, and the app has an established pattern for exactly this:
a small side table keyed by `book_id` with `ON DELETE CASCADE`, like
`reading_state` and `book_enrichment`.

```sql
CREATE TABLE book_pose (
    book_id  INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    lean_deg REAL NOT NULL DEFAULT 0
             CHECK (lean_deg >= -MAX AND lean_deg <= MAX),
    updated_at INTEGER NOT NULL
);
```

- **A side table, not columns on `books`.** `books` has been rebuilt twice
  already (v5 for `cover_source`, v7 for `spine_style`) and each rebuild is a
  careful `foreign_keys OFF` dance. Pose is decoration; it does not belong in the
  table that gets rebuilt.
- **One row per posed book, not per book.** Absence means `0`, so a library that
  never touches pose stores nothing and needs no backfill.
- **Migration is trivial and additive**: `CREATE TABLE IF NOT EXISTS`, bump
  `SCHEMA_VERSION` to 9. No `books` rebuild, no data movement, no risk to
  existing rows — unlike the `capacity` question in ticket 03.
- **Signing matches the shipped planner**: positive = tips right, negative =
  left, so the existing `direction` logic maps onto it directly.

Whether this later absorbs stack pose (`dx`, `dz`, `yaw` per band) is a question
for ticket 03; the table shape (`book_id` + pose columns) is the same either way,
which is an argument for putting it in a side table now.

## Mechanics, concretely

Rendering, per spine, on every layout:

1. Read `lean_deg` (default `0`).
2. `footOut = ceil(h · sin(|lean_deg|))` using the spine's *measured* height.
3. Ask the row whether `footOut` fits: subtract everything else already
   reserved, compare against `clientWidth`, refuse the remainder honestly.
4. Apply `--lean`, `transform-origin` on the foot corner of the lean's side, and
   the one-sided margin — all three already written by `poseShelfLeans()`.
5. Do it **after** layout and **before** paint, with transitions suspended, as
   `poseShelfLeans()` does. Re-planning must never animate the row.

Clamping on input, not on render: the drag sets `lean_deg`, the row replies with
the largest legal value, and the UI says why when it is less than asked. Never
silently render a smaller angle than stored — that produces a book that "springs
back" between visits.

## What to verify (these are the bugs waiting)

- **The box does not grow.** After posing, `offsetWidth` of every spine is
  unchanged; only margins and paint differ. Assert it, because clamping the
  layout box is the tempting wrong fix.
- **The foot stays on the board.** Lowest painted pixel within 1.5 px of the
  board line; no corner dips below it. This is already in the lean spec.
- **No paint over a neighbour.** Nearest-neighbour minimum gap ≥ 0.9 px across a
  30-seed sweep, including two adjacent books leaning *toward* each other (which
  must refuse — their heads would cross).
- **A pack of 12 at 0° is byte-identical to today.** The pose layer must be a
  no-op on a library nobody has posed. Compare rendered width of the row.
- **Round-trip.** Positively signed degrees survive a reload unchanged, and a
  book moved to another shelf keeps its pose (it is a property of the binding,
  exactly like width and wear — `shelfSpineStyle()` already comments on this).
- **Reduced motion.** No transition on the pose write.

## Why this is a separate ticket from 01 and 03

- **Ticket 01** (free foot placement) moves a book sideways; that is `x`, and it
  is blocked by the ~10 px seam.
- **This** rotates a book; that is `θ`, and it is blocked by `h · sin θ` instead.
- **Ticket 03** (stacks) needs pitch, which is a camera. A per-book *lean* needs
  no camera change at all — it works at φ = 0, because a rotation in the shelf's
  own plane is exactly what that camera can draw.

So per-book lean can ship **now**, independently, and it is the cheapest piece of
the whole "place it by hand" idea. It should be ticket 05, and it should be done
before the camera question is settled.
