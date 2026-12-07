# 03: Stacks — books lying flat, and objects on top

**Status:** resolved — merged as `feat/shelf-scenes-03` (schema 13)
**Blocked by:** nothing. 01, 02, 04, 05, 06 have merged; this is the last ticket.

> **Read `../stack-pose.md` first.** The user's own photos of a real stacked pile
> show that **stack angle** is a **camera** problem before it is an
> interaction problem. At the shelf's current straight-on camera (φ = 0) the top
> cover has zero visible area and a depth shift moves zero pixels, so the thing
> the photos are about cannot be drawn at all. Three coherent answers are laid
> out there with measured costs. Pick one before implementing anything about how
> a pile is *posed*; the width/capacity question below is independent and can
> proceed either way.
>
> **Decided 2026-12-06: stack pitch 10°, uprights 0°.** The two have their own
> cameras, so the uprights pay **0 px** — there is no trade-off. At 10° the pile
> shows 21.9 px of visible cover. Per-band yaw is stored per book; the reference
> row is 18 / −9 / 18. Build to these values. (The earlier "22° for the whole
> case" recommendation is superseded: it existed only because one camera was
> forced on both the pile and the uprights.)

## What to build

Books lying flat in a pile, occupying the row as one width, with objects allowed
to rest on top. This is the largest piece and it changes what `capacity` means.

## The shape (from prototype B)

### What a pile can be posed with, and what it cannot

Measured, not assumed (see `../stack-pose.md`). A lying book is a box
`L × T × D`; the three moves the user's photos show behave very differently on
the shelf's current camera:

| Move | At φ = 0 | Needs |
|---|---|---|
| turn in the shelf plane (yaw) | an end sliver at φ = 0, and it **grows the visible cover** at φ > 0 | nothing new |
| slide along the shelf (x) | shows fully | nothing new |
| shift toward the room (depth) | **0.00 css px** | φ > 0 |
| the top **cover** (top face) | **zero area** | φ > 0 |

The pile and the uprights have **separate cameras** (decided), so the stack's
pitch is free to be whatever makes the pile read — 10° — and the uprights stay at
0° and pay nothing. Do **not** quote `D · sin φ` as a cover unless the book is
square; a turned book shows more.

**Pose is per book, per stack** (user's correction, from their own photo: top and
bottom the same angle, middle opposite). A band stores `pose = {yaw, dx, dz}`.
The pitch is **not** per book — it is the camera, one per shelf view, because two
pitches in a frame means two rooms. Pillars to measure:

- the pile must be painted **bottom-first by height**, not by depth: from above,
  a higher book always covers a lower one;
- what sells "hand-placed" is **neighbour disagreement** (the photo is ~27°); all
  bands at one yaw reads as a single slab that slid;
- a label on a yawed band must be **rotated onto the band's axis** and clipped,
  and the clip belongs on an untransformed parent.

So a stack can be staggered and turned today, but it will read as overlapping
bands, never as a pile seen from above. Do not specify a target appearance until
the camera question is answered.

- A stack is an ordered list of books lying flat. Prototype B stores it
  **bottom-first**: `books[0]` is the book on the shelf, `books[last]` is the top
  book, and the top book's cover is the surface an object rests on. Its DOM is
  `column-reverse`, which is a long-standing source of index bugs — read the
  warning in `docs/agents/prototype-testing.md` before writing any index code.
- A stack's **width** is its widest book's *length* (~204–220 scene px for the
  books in the scene), not a single spine. **This is the point that broke the
  prototype's planner**: a stack is roughly 7× a standing book's width, so
  forming one on a nearly-full shelf must be shown as a refusal rather than
  silently overflowing.
- A stack's **height** is the sum of the lying books' widths plus the cover; it
  stops at the shelf head and never auto-stacks.
- A band dragged out of a pile becomes a standing book again, or its own run.
- Dragging a band sideways *inside* its pile places it (overhang allowed against
  real neighbours); dragging it up/down reorders it. One lean per pile, and the
  overhang may cross the pile's nominal box only into genuinely free board.

## The build plan, now that everything it needs exists

1. **Storage first** (schema 12): `stack_member(book_id PK, stack_id, position,
   yaw_deg, dx_px, dz_px)` plus a `stack_id` notion for `slot_index`. Copy
   `core/src/service/pose.rs` for the side-table wiring.
2. **Pure geometry, no DOM**: a module that takes a list of bands
   `{width, thickness, depth, yaw, dx, dz}` and returns the projected polygons
   (port `project`/`yawNormal` from `two-pitch.html`) plus a bottom-first paint
   order. Unit-test it without a browser: the projection, the visible-face test
   (`n · eye > 0`), the paint order, and the footprint (the union of the layers'
   x-extents — `s.x`/`s.w` are not the footprint).
3. **Render**: a stack layer inside `.v4-cavity` above the board and under the
   front-object layer, drawing SVG polygons. Uprights stay flat DOM spines.
4. **The gesture**: a deliberate vertical lift forms a stack; a sideways drag
   only reorders. Refuse with numbers when the pile's footprint plus the row
   does not fit the shelf's `widthPx`.
5. **On-top objects**: enable ticket 02's disabled option once a stack exists,
   and seat the object on the painted top face, not the declared box.

## Decision: capacity is room, not slots

Answered 2026-12-06 by the user: *"the capacity should be how much room we have,
the user should be able to create shelves and move books between them."*
Full analysis in `../capacity.md`. The points that change this ticket:

- `shelves.capacity` (a count) becomes `shelves.width_px` (a width budget). A
  shelf is full when no room is left, not when it holds N books.
- **A stack simply spends its width** — ~200–240 px — so a pile costs about seven
  thin spines and nothing special is needed to model it. That was the whole
  question this ticket was blocked on.
- **Books are never squeezed to fit.** At the phone viewport the row is ~352 px
  and twelve spines need 335–419 px, so `.spine`'s `flex: 0 1` compression is the
  wrong answer; an out-of-room shelf refuses and says by how much.
- Stack membership and per-band pose live in `stack_member` (`position`, `yaw_deg`,
  `dx_px`, `dz_px`), so bottom-first order is stored rather than implied by DOM
  order — the prototype's most expensive bug.

Capacity is therefore **not** a blocker any more. What remains here is the drawing
and interaction work below.

## Corrections from the code (2026-12-06)

- **The app has no camera.** The only transform on a shelf is
  `rotate(var(--lean))` (`src/styles/spines.css:49`); there is no
  `rotateX`, no `perspective`, no scale layer. A 10° pitched pile is therefore a
  **new renderer**, not a tweak: plan for a stack to be drawn as its own
  projection (SVG polygons, as the prototype does) laid over the board, while the
  uprights stay the flat DOM spines they are today. That split is the whole point
  of the separate-camera decision.
- **Port the geometry, not the page.** `prototype/stack-pose/two-pitch.html` has
  `project()` (~:159), `yawNormal()` (~:152) and a bottom-first paint order inside
  `place()` (~:189). Those ~60 lines are the part two rewrites lost. The
  projection is orthographic: `screenY = -(y·cos φ) + (z·sin φ)`,
  `depth = y·sin φ + z·cos φ`, and a face is drawn only when
  `n · eye > 0`, sorted by mean depth. Reuse the maths; do not rebuild the look
  from scratch.
- **Units.** The prototype's `PILE` books are ~210–218 wide × 28–34 thick ×
  146–150 deep in **scene px**. The app's spine is 27–34 css px wide and the
  strip is ~352 css px at 390. A pile ~7 spines wide is therefore ~200 css px of
  shelf, not 560. Convert every number before using it in the app.
- **`slot_index` cannot hold a stack**, and the migration for it is ticket 06's
  `width_px` plus this ticket's `stack_member` table
  (`book_id PK, stack_id, position, yaw_deg, dx_px, dz_px`). Bottom-first order
  is `position`, not DOM order — the prototype's most expensive bug.
- **Forming a stack needs a deliberate gesture.** A sideways drag must never
  stack a book; the prototype silently stacked on a 24 px nudge and inflated the
  row to 740 px. Require a vertical lift and show the refusal with numbers.
- **`on-top` objects are blocked in two places now**, not one: the
  `shelf_object.depth` CHECK rejects `'on-top'` in SQL, and
  `shelfObjectPlan.depthPlan` withholds it with a reason. Enabling on-top means
  a migration that extends the CHECK *and* the plan change, together — offering
  an option the database refuses is the same dead-end the prototype had. The
  object's chin must touch the pile's painted top face, not its declared box
  (the skull floated ~11.8 scene px until its viewBox matched its ink bbox).
- **`.v4-cavity` is `height: 264px; overflow: hidden`** (`wall.css:195`). A
  pitched pile is taller on screen than the sum of its band thicknesses. The
  tallest legal pile must fit inside that box, or the case has to change
  deliberately — and `SHELF_UNIT_PX = 358` (`src/library/window.ts`) drives the
  windowing arithmetic, so a taller shelf is not a one-line change.

## Constraints

- No book is ever auto-stacked. A stack only exists because the reader made it.
- Forming a stack on a full shelf refuses with a reason; it never overflows the
  row or squeezes a stack.
- `on-top` objects become available only in this ticket; ticket 02 must have left
  it disabled.
- A stack's top surface is what an object rests on: the object's drawn chin must
  touch that surface at every zoom. The prototype's skull floated ~11.8 scene px
  until the sprite's viewBox was matched to its ink bbox — check the object's
  painted bottom, not its declared box.

## Verification

- Unit: stack width/height from contents; index conversion round-trips
  (`bottom-first` in both directions) — the prototype shipped a one-directional
  test that passed while the mirror was broken.
- E2E: form a stack from two adjacent books; assert the row's total width shrank
  by less than the two spines combined (it grew) and that the result either fits
  or refuses with a reason.
- E2E: an object's painted bottom is within 1.5px of the stack's top face at both
  phone and desktop scale.
- E2E: drag a band out and back; the pile order is preserved.

## Notes

The prototype's reorder bug — a 24px nudge silently stacking a book — was caused
by a stack plan firing on a horizontal drag. Anything that forms a stack must
require a deliberate gesture, and a sideways drag must never do it.


## What shipped, and the one gap

Five of the ticket's steps are built and tested: schema 13 storage, the pure
projection, the pitched renderer, the deliberate-lift gesture, and on-top
objects seated on the painted top face.

**Not built: the reader cannot turn or slide a single band by hand.** The
ticket asks that "dragging a band sideways *inside* its pile places it
(overhang allowed against real neighbours)". Today a sideways drag inside the
pile's span reorders instead, so `poseStackBand` — which exists and is wired
through the API, the mock and Tauri — has no UI caller. A band's yaw/dx is
whatever `defaultYawDeg(position)` gave it when it was laid down (18 / −9 / 18).

A pile therefore reads as hand-placed from its defaults, but a reader who wants
to change one band's angle has no way to. Shipping the rest is deliberate: the
gesture needs its own overhang rules against real neighbours, and inventing
them at the end of a batch would have risked the four bugs the review had just
found.

If this is picked up: `stackDrag.planStackDrop` returns `reorder` for a band
that stays inside its span; that branch must first decide whether the sideways
travel is a *place* (store `dx`, allow overhang into genuinely free board) or a
*reorder* (vertical travel), and `core/src/service/stack.rs::pose_stack_band`
already enforces the ±45° / ±80 px / ±160 px limits.
