# Fix round 2: the prototype feel did not survive the port

The user tested `0.2.1-fix` (versionCode 2001) on a POCO phone and rejected the
shelf scene. Their words, per complaint:

1. **"moving stuff doesn't really work"**
2. **"adding objects puts them beyond the shelf"**
3. **"stacking books doesn't work like the prototype (it doesn't work here at all)"**
4. **"the mechanism of putting objects on different layers (behind, on top) is awkward and laggy"**
5. **"the candle is too chunky"**
6. **"the add an object mechanism is ugly"**
7. **"there is no option to create a new shelf (a simple + button would do)"**
8. **"the lean should be more easily changed when in the shelf view not in the book view"**

The screenshot shows the shelf drawing correctly (6 spines, plant, candle,
skull) with a tray of five chip buttons below it — the tray is the "ugly
mechanism", and the objects ARE standing on the shelf.

**The prototype of record is `.scratch/shelf-alive/prototype/ordered.html` (B)
and `free.html` (C). The spec is `.scratch/shelf-scenes/spec.md`: variant B
(ordered), with variant C's directness.** All tickets read `resolved`, so the
fixes go against the shipped code, not the tickets' prose.

## Units, sizes, and where things live

- Prototype numbers are **scene px** at a ~0.61–0.66 scale; the app is **css px
  with no scale layer**. Convert everything. The strip is `strip.clientWidth`
  (~352 css px at the 390 viewport); a spine is 27–34 css px.
- `OBJECT_SIZES` (`src/library/shelfObjectPlan.ts`) is the app's object table in
  css px; Rust mirrors it in `core/src/models/shelf_object.rs::object_size_px`.
  A change here must change both, plus the contract check
  `scripts/check-contract.mjs` if fields change.
- The e2e suite runs the **mock**, not the wire; a field-name drift between
  mock and wire is invisible to e2e. `scripts/check-contract.mjs` guards the
  shared structs.

## The gesture map (why 1 and 3 read as "doesn't work")

`src/library/useShelfDrag.ts` runs three gestures off one pointer:

- **foot**: press in the bottom 18% sliver (`FOOT_ZONE = 0.18`,
  `src/library/spine/footPaint.ts`) → `footDrag.ts` slides the book's foot.
- **reorder**: long-press (`LONG_PRESS_MS = 380`) + sideways drag → row preview,
  `moveBook`.
- **stack**: long-press + vertical lift ≥ `STACK_LIFT_PX = 40` **and**
  `peakY < sourceTop - 2` (`stackDrag.wantsStack`) → `planStackDrop` decides
  form / add / lift / reorder.

The row is **packed**: on a full shelf a foot drag is almost always refused
(0–1 px of seam; see issues/01's "What it actually delivered"). The user never
sees the foot move, so 1 reads as broken.

`planStackDrop`'s `form` requires `stackIntent && target && sameShelf`; a
sideways drag (`stackIntent === false`) returns `NONE`, never `form`. So
stacking on the phone **requires the 380 ms hold plus a 40 px vertical lift**.
The prototype's feel was grab-and-lay: pick a book up, put it on another, done.
That gesture cost is 3's real complaint.

Object drag (`ShelfObjects.tsx`) lifts only after `LIFT_HOLD_MS = 380` hold;
before that the finger does nothing. That delay is 4's "laggy".

## The band gap (ticket 03's own words)

`poseStackBand` is wired through the API, mock and Tauri but **has no UI
caller** — a sideways drag inside a pile's span reorders. `planStackDrop`'s
band branch returns `{ action: "reorder" }` whenever the finger stays inside
the pile's span; that branch must decide place-vs-reorder from travel
direction. The limits `pose_stack_band` enforces: yaw ±45°, dx ±80 px, dz
±160 px.

## On-top objects, seated, not floating

`depthPlan` (`src/library/shelfObjectPlan.ts:172`) withholds `top` unless the
anchor is a `stackBases` member. The skull test (`tests/e2e/shelf-stacks.spec.ts:468`)
asserts chin-on-painted-top-face. Keep that; the fix for 4 is the **control's
latency and reach**, not the seating.

## The depth fan (`useShelfObjectDrag`)

- Fan boxes are 44×44, placed within reach of the grab point (`planDepthFan`),
  beside the anchor, never over it.
- `depthPlan` offers only depths the shelf can honour; a withheld option's
  reason is said once, inline.
- The anchor and horizontal offset are frozen at pickup.
- Ticket 02's numbers: reach budget ~60px from grab to nearest option edge;
  each option ≥ 44×44; preview and drop must agree including horizontal
  position.

## Rules for this round

- **A stack plan must not fire on a sideways drag** (`a-stack-plan-must-not-fire`
  memory): lowering onto a neighbour forms/adds; a sideways nudge reorders.
  Any new stacking affordance must keep that guarantee, plus the
  `stack_needs_one_shelf` and footprint-refusal tests
  (`tests/e2e/shelf-stacks.spec.ts:178,195`).
- **The prototype's renderer is the source** (`stack-pose` memory): do not
  rebuild the pile renderer to change its feel. The fix is the gesture and the
  per-band pose, not the projection.
- **The fan's structure stays**: reachable, honest options, no covering the
  anchor, preview = drop. Change latency and reach, not the contract.
- **A leaning book is never nudged**, and a stack plan must never fire on a
  sideways drag. Those two guarantees are tested; keep them green.
- **The mock must stay in sync with the wire** (`shelfobject-s-wire-field`
  memory): any seam-shape change updates `types.ts`, the mock, the Tauri
  bridge and the contract check together.

## Build environment

- `./scripts/check.sh` is the gate. It is slow: run a stage, not the whole
  gate, while iterating.
- `CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target/core` for core builds
  (shared cache).
- `src-tauri` cannot compile on this machine (missing `gio-2.0`); its command
  layer is hand-checked by `npm run check:contract` and the e2e suite.
- CI serif is narrower than the dev machine, so spine-fit gates bind only in
  CI; do not chase a width failure that reproduces only under
  `FONTCONFIG_FILE`.
<<<<<<< HEAD

## Fix-round-2 results — agent B (fix/shelf-objects-ux)

Complaints 2, 4, 5, 6. Worktree `/mnt/ssd2/Projects/PocketLibrary-fixB`,
branch `fix/shelf-objects-ux`.

### Complaint 2 — objects beyond the shelf (root cause)

`placeShelfObject(shelf.id, kind, "board", null, 0)` and the mock/core `x=0`
for board objects are correct: every kind's painted box starts on the strip.
The overflow came from **row packing**: a `board` object is a flex item of
`.v4-books`, so a lean's reserved margin can push its slot past the strip's
right edge. `poseShelfLeans` (`src/library/spine/shelfLeans.ts`) budgeted its
`footOut` margins against `strip.clientWidth` counting **only** `.spine`
children; a 128 px skull never entered the budget, and the reserved 26+23 px
margins landed on top of its flex slot (measured: layout spend 185 spine +
62 margins + 5 gaps + 129 object = 381 > 352; painted right edge 396 vs strip
right 371, 25 px out).

Fix: `poseShelfLeans` now subtracts every `:scope > .v4-board-object`'s
`offsetWidth` from `availableWidth`, and stores the same number in `lastRows`
so a later pose request replays the clamp the shelf actually ran. Guard test:
each of the five kinds is placed on a 6-book row and its painted box is
asserted inside the strip's client rect (`tests/e2e/shelf-objects.spec.ts`).

### Complaint 4 — depth control latency

`LIFT_HOLD_MS = 380` removed. On `pointerdown` the gesture lifts immediately:
anchor and offset frozen at pickup as before, the fan opens at the grab point
in the same tick, and the preview renders at the object's own depth. A release
with no travel (> 8 px) puts the object back on its own depth and commits
nothing. Fan contract unchanged: 44×44 options, beside the anchor, never over
it, only honourable depths offered.

### Complaint 5 — the chunky candle

free.html's candle is `w:46, h:143.75` scene px, drawn from a 32 × 100 SVG
viewBox (`svgCandle()`, free.html:1700). free.html's own scale rule is
`fitCase()`: `avail = min(586, max(320, clientWidth - 32))`, `s = avail/586`
(free.html:1999) — at the app's 390 viewport that is **0.6109**, not 0.66.
Honest conversion: **28 × 88 css px** (46×0.6109, 143.75×0.6109; 32:100 aspect
preserved exactly). `OBJECT_SIZES.candle` is now 28×88, `candleSVG()` is
copied from free.html's paths at the 32×100 viewBox, `sogWax` stops are
free.html's own (`caWax`), the flame pivot is 22.9% and the glow box is
resized to the free.html proportions (90×110).

**Discrepancies in the other kinds (reported, not changed):** free.html and
ordered.html agree with the app's plant 72×212, skull 128×128, car 74×36 and
frame 70×85 (medium) — converted at 0.6109 they would be 44×129, 78×78,
45×22 and 43×52. The app ships the raw scene numbers as css px everywhere
(the standing-book equivalence, 228 scene ≈ 198–238 css). Only the candle
differs between B (50×176) and C (46×143.75), so only it was converted.

**For the integrator — `core/src/models/shelf_object.rs::object_size_px`:**
`Candle => width: 28, height: 88` (was 50, 176). No other kind changes.

### Complaint 6 — the ugly add mechanism

The labelled chip row is replaced by free.html's add control: one brass
**Add object ▾** button (`data-testid="add-object-button"`) opening an
icon-styled `role="menu"` panel (free.html:128–158 treatment: 168 px panel,
diamond `i` icons, hover wash). Items keep
`data-testid={add-object-${kind}}` and their aria-labels; a pick closes the
menu and adds to the chosen shelf. The shelf `<select>`
(`data-testid="add-object-shelf"`) stays beside the button for multi-shelf
libraries; the tray row is right-aligned like the prototype's tools row.

### Seams touched outside my slice (all inside the granted spine.ts fix scope)

- `src/library/spine/shelfLeans.ts`: the row-packing fix above (user-granted).
- `src/library/ShelfObjects.tsx:236`: the depth plan now counts piles
  (`.v4-stack-item`) in `bookWidths`, so a `board` option is not offered that
  the drop would refuse on a shelf with a pile. Mock/core already count piles
  (`rowWidths` / `row_item_widths_excluding`); only the UI side lagged.

### Verification

- `tests/e2e/shelf-objects.spec.ts` (10 tests) + probe spec: 15 passed
  (21.6 s, ports 1430/1431). Probe re-run measured skull right edge 362 vs
  strip right 371 (was 396).
- `tests/e2e/shelf-stacks.spec.ts` 11 passed; `shelf-lean` + `shelf-foot` +
  `spine-move-stability` passed (second run green after a port clash with a
  neighbour's dev server on the first); `shelf-pose` 9 passed;
  `shelf-room` + `one-position` 9 passed.
- `npm run test:unit` 260/260 (new candle conversion test included).
- `npx tsc --noEmit`, `npm run build`, `check-contract`, `check-docs`,
  `check-guards`, `check-structure` all green.
- core `shelf_objects` (9), `placement` (9), `stacks` (13) and lib (358)
  tests green with `CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target/core`.
=======
>>>>>>> b006abf (fix(shelf): add a shelf from the wall, and lean a book while holding it)
