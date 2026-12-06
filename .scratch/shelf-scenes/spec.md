# Shelf scenes: an ordered row you can place by hand

**Status:** ready-for-agent
**Decision:** variant **B (ordered)**, with variant **C's directness** stolen into it.
**Prototype of record:** `.scratch/shelf-alive/prototype/ordered.html` (B) and
`.scratch/shelf-alive/prototype/free.html` (C). B is the model; C is the feel.

## The question this settles

Two prototypes were built to answer one question: when a shelf can hold lying
stacks and small objects, does it feel better as an **ordered sequence** (B) or a
**free surface** (C)?

The answer is **B, with C's directness**. This document says what that means, what
the prototypes proved, and what has to change in the real app.

## Why B

B's cost was known and real: at `558/560 px` the shelf has 2 px of slack, so
moving one book right reflows its neighbours left. C had no such cost — moving
the plant moved only the plant.

B wins anyway, on three independent counts:

1. **Depth is structural, not accidental.** A B group holds exactly one `top`,
   one `front` and one `back`. "This candle is in front of this run" is a fact of
   the model. C's depth is a per-item flag with an overlap rule and no named
   slots, which is why the user found it "hard to use" even while preferring B's.
2. **The lean spec assumes a contiguous row.** `planLeans()` walks a strip of
   spines left to right and lets a book tip onto an adjacent neighbour at least
   8px taller. That is B's shape. In C, where gaps are arbitrary, "adjacent" is a
   weaker idea and the shipped lean work would need reworking.
3. **The case is furniture.** ADR 0003 says a shelf is a fixed board and the
   user places books deliberately. A packed, bounded row is the honest rendering
   of that. C's free surface behaves like a canvas, which is a different product.

## What "C's directness" means, concretely

The one thing C did better was that the thing you touched went where you put it,
with no reflow arguing back. B can have that **inside** the ordered row without
giving up the ordering:

> **A book's foot can be moved freely along the board within its own slot.**

That is **pose-by-hand** for *standing* books, and it is **not** the
"misalignment" the user means — they mean the stacked one. See "Two different
words" below. It changes a book's *pose*, never its *index*: the row stays
ordered, packed and contiguous, but no longer reads as a diagram of identical
uprights.

Three gestures, all pose-only:

| Gesture | Changes | Never changes |
|---|---|---|
| Drag a book's **body** sideways past a neighbour | its index (today's reorder) | its pose |
| Drag a book's **foot** sideways | its `footOffset` | its index |
| Scatter / lean onto a taller neighbour | its `lean` | its index, width, height |

The row is still an ordered list. You just stop being forced upright and flush.

## What the prototypes established

### Two different words, and only one of them was being built

These were being used interchangeably. They are not the same feature, and the
user meant the second one:

| Name | Books are | The change | Blocked by |
|---|---|---|---|
| **pose-by-hand** | **standing**, upright | foot slides along the board (`foot_offset`), or a lean (`book_pose.lean_deg`) | the ~10 px seam; `h·sin θ` of room |
| **stack angle** | **lying in a pile** | each band's `yaw`, `dx`, `dz`, and the camera's `pitch` | a camera that can see covers at all |

Collapsing them into "misalignment" produced real waste: the misalign prototype,
ticket 01, ticket 05 and the per-book-lean page are all about *standing* books,
while the photos the user sent were about *stacked* ones. Keep the two names
apart everywhere.

### Stack angle is a camera problem, not a drag problem

The user's two photos of one real stacked pile — one shot from above, one almost
level — are the clearest statement of the limit. The books did not move; only the
camera did. At the shelf's current straight-on camera:

- a **turn** in the shelf plane survives as a `D·sin θ` end sliver
  (**12.6 css px** at 8° on a 146 px-deep book);
- a **slide** along the shelf survives fully;
- a **depth** shift moves exactly **0.00 css px**;
- the **top cover** — the subject of the photo — has **zero area**.

That is the problem the photos posed, and it is now answered: **the pile and the
uprights get separate cameras** (user decision, `stack-pose.md`). The pile is
pitched **10°**, the uprights stay at **0°** and pay nothing, so there is no
trade-off to weigh. The foot-placement prototype below is yaw-and-slide and was
never affected by any of this.

### The room a pose drag actually has is the verdict on it

The **pose-by-hand** prototype (`misalign.html` — a standing row, *not* stacks)
tried the "steal C's directness" idea on a packed row and measured the seam each
book sits in, at 390 viewport (scale 0.6607):

| Preset | Room on each side of a middle book |
|---|---|
| Flush | **10.6 css px** |
| Scatter | **8.1 css px** |
| Hand-placed (authored seams 10–30) | 3.9 – 25.2 css px |

A packed row leaves a book about **10 px to move** before it touches a
neighbour. So free foot placement is not a new degree of freedom on a full
shelf — it is a ~10 px nudge. The prototype also found the honest consequence:
a drag clamps against the neighbours' *painted* boxes, so a middle book in a
flush row moves ±15 scene px and the gesture feels strongest exactly where the
seams were already wide.

This does not kill the idea, but it changes what ticket 01 is for:

- It is a **hand-placed nudge**, not free composition. The row remains packed;
  the reader gets to break the machining, not to arrange a canvas.
- To get real travel the reader must first make room — which in B means moving
  a book to another shelf, or widening a gap. That is a deliberate act, and the
  drag should refuse (with a reason) rather than squeeze.
- The lean's `footOut` and the foot offset **compete for the same space**. A book
  that leans has already spent its seam; it cannot also be nudged.

### The 4° wedge is invisible, and the shipped app uses 4°

The prototype measured the reserved strip under a leaning book at phone scale:

| Angle | `footOut` (228px book) | Strip on screen | Reads as |
|---|---|---|---|
| 4° | 16 scene px | **10.6 css px** | a slightly wider gap |
| 8° | 32 scene px | **21.1 css px** | required space |

At 4° the strip is too narrow to read as anything but a gap. **The shipped
`leanDegrees` is `4 + ((id * 7) % 5)`**, so roughly a fifth of leaning books in
the real app lean at 4° and their honest wedge looks like a spacing bug.

Either raise the minimum angle so the smallest lean still communicates, or stop
drawing the wedge and accept that a 4° lean is a pose with no reserved space. Do
not leave a 10.6 px dotted rule that reads as neither.

- **A rigid spine that leans must push its foot out** by `height × sin(angle)`.
  At 8° a 228 px book moves its foot ~32 px. A naive per-book lean therefore
  either paints across the neighbour (the Ready Player One / Rock Paper Scissors
  bug) or leaves a wedge. There is no third geometry.
- **So a lean is only legal onto a neighbour at least 8 px taller**, and only
  when the row can afford the foot-out margin. Too narrow → fewer leans, never
  narrower books.
- **The stacking bug**: `above` fired on any pointer inside a spine's middle.
  A stack's width is the book's *length* (~241 px), so one sideways drag
  inflated the row from 558 to ~740 and the preview refused with
  `needs 740 / room 560`. Fixed: stacking now needs a deliberate vertical lift.
- **The drag ghost is a clone** and inherits the live element's absolute
  offsets, so it must be neutralised or the art paints outside the ghost box —
  which the user described as "I'm only moving a silhouette".
- **Object art sits on a case of luminance 22–42.** A near-black body at ~20 is
  invisible; the form has to live in bright speculars, and a drag lift must be a
  `drop-shadow`, never an outline (an outline is a rectangle and reads as a
  selection box).

## What the app has today

The real app is narrower than the prototypes, and this spec must not pretend
otherwise:

| | Prototype | Real app |
|---|---|---|
| Within-shelf order | `groups` array, reorderable | `books.slot_index` (`UNIQUE(shelf_id, slot_index)`) |
| Books per shelf | unbounded, width-limited | **`shelves.capacity` slots — becomes a width; see ticket 06** |
| Lying stacks | first-class `stack` group | **not modelled** |
| Shelf objects | first-class `object` group + `top`/`front`/`back` slots | **not modelled** |
| Leans + wear | prototype only | **shipped** (`planLeans`, `poseShelfLeans`, `spineWear`) |

So this feature is **not** "port the prototype". It is three separable layers,
in dependency order. The user asked for the third one — the stack — so all three
ship; the order only says what can land first.

## The three layers

### Layer 1 — Pose (leans, wear, free foot placement)

Everything here is decoration plus one new stored value.

- **Leans and wear already ship.** No work; this spec depends on them.
- **Free foot placement is new.** A book gains an optional `foot_offset`:
  a signed distance in scene px from its slot's natural left edge, clamped so the
  book cannot leave the shelf or cross its immediate neighbour.
- Foot placement changes no width, no height, no `slot_index`, and no hit area
  beyond the book's own drawn box.

This is the layer that delivers the user's request, and it is additive: it can
ship without any of Layer 2 or 3.

### Layer 2 — Depth (objects in front / behind / on top)

The mechanism B already proved, but with its usability defects fixed:

- An object is a shelf-scoped entity with a **depth** (`behind` / `board` /
  `front`) and, when `front`, an anchor to the group it overlaps and an `x`.
- On-top requires an anchor to a **stack** (Layer 3), so `on-top` is additive
  to Layer 3 and must remain disabled until stacks exist.
- The prototype's defect, measured: the depth control appears some distance from
  the finger and floats over the books it is choosing between, so a finger that
  is over a book is not over the control. The replacement must be reachable
  without leaving the shelf and must never cover the target it is describing.

### Layer 3 — Stacks (books lying flat) and on-top objects

The largest piece and the least certain, and now fully decided:

- **Capacity is room** (`capacity.md`, ticket 06), scheduled *before* this, so a
  stack simply spends its width.
- **The camera is split** (`stack-pose.md`): the pile is pitched **10°**, the
  uprights stay at **0°**. Because the uprights are not pitched they pay nothing,
  which retires the old "22° for the whole case" trade-off.
- Per-band yaw is stored per book; the reference row is 18 / −9 / 18.

- A stack is an ordered list of books lying flat, occupying the row as one
  width. A stack's height is limited by the shelf head.
- Objects may rest `on-top` of a stack.
- `slot_index` cannot express this; stack membership and per-band pose live in
  `stack_member(book_id, stack_id, position, yaw_deg, dx_px, dz_px)`, so
  bottom-first order is a stored fact rather than a DOM convention.

### Units: the prototypes are scene px, the app is css px

Every number quoted from the prototypes (560 px board, ×0.61–0.64 scale, ~228 px
spine, ~241 px book length) is in **scene units**. The real app has **no scale
layer**: a spine is 27–34 css px wide inside a strip of `strip.clientWidth`
(~352 css px at the 390 viewport). Translate before building — a "560 px board"
is the strip's measured width, and a nudge measured as 15 scene px is about 10
css px. Tickets 02 and 03 are the ones this bites.

## Out of scope

- A free-surface model (C). Rejected: see "Why B".
- Automatic sorting or reflow. Rejected by ADR 0003.
- Leaning onto the shelf wall or a pilaster. Not requested; would still show a
  wedge.
- Per-shelf decoration settings. The shelf always looks dressed.
- Generated spine art. The existing art is aged, not replaced.

## Testing decisions

Assert what the reader can observe, at true phone size (390 viewport, the case
scales ~0.61–0.64):

- **Pose never reorders.** After any foot drag, every book's `slot_index` is
  unchanged and the row's left-to-right order is unchanged.
- **No overlap.** No book's painted box overlaps a neighbour (`minGap >= 0.9`),
  across a 30-seed sweep of placements.
- **Foot stays on the board.** A book's lowest painted pixel is within 1.5 px of
  the board line; no corner dips below it.
- **Refusal is honest.** When a pose or a lean does not fit, the row refuses and
  says why; it never silently squeezes a book.
- **The ghost is faithful.** A dragged book paints inside its ghost box, holds
  the grabbed point, and keeps its lift.
- **Depth targets are hit-testable.** Every depth option is reachable by a touch
  from the shelf without the finger leaving the case, and no option overlaps the
  books it is describing. (The prototype's control was 127–147 px from the grab
  point and 76.7 × 24 px; the budget is ~60 px travel and 44 × 44 targets.)

Prior art: `tests/e2e/shelf-lean.spec.ts` (geometry, `minGap`), 
`tests/unit/shelf-dressing.test.ts` (pure planner), `tests/e2e/rearrange.spec.ts`
(order stability), and the prototype's `harness/run.mjs` + `fuzz.mjs`.

## Further notes

- The prototypes are kept as a primary source, not merged as code: they answer a
  look-and-feel question, and their code is throwaway vanilla JS. The exception
  worth reusing is the pile renderer's *projection*, not its DOM: `project()`,
  `yawNormal()` and the bottom-first paint order in
  `prototype/stack-pose/two-pitch.html` are ~60 lines of real geometry that two
  earlier rewrites got wrong more than once (see the memory notes on the stack
  renderer). Port the algorithm, not the page.
- Every prototype finding that cost work is recorded in
  `docs/agents/prototype-testing.md` and `docs/agents/shelf-object-art.md`.
- The lean geometry warning is in the `shelf-lean-wear` spec: read it before
  changing `planLeans` or `--lean`.

## Comments

- 2026-12-05: Decision taken by the user — "we should steal c directness and do
  b". This spec is written from that decision.
