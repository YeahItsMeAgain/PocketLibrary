# 01: Free foot placement (pose, not order)

**Status:** resolved — merged as `feat/shelf-scenes-01`
**Blocked by:** None (leans and wear already ship)

## What to build

A book's foot can be dragged sideways along the board so the reader can
deliberately misalign the row. This is the "directness" stolen from variant C:
the thing you touch goes where you put it — but it changes the book's **pose**,
never its **index**.

**Read the spec section "The room a pose drag actually has" before starting.**
On a packed row a middle book has about **10 css px** of seam, so this is a
nudge, not free composition. Build it to be honest about that: the clamp is the
feature, not an obstacle.

Add to the book row:

- `foot_offset`: an optional signed value in scene px, stored per book, default
  `0`. Positive moves the book right along the board.
- A drag on a book's **foot** (the bottom ~18% of the spine) changes
  `foot_offset` and does not reorder. A drag on the **body** reorders, exactly as
  it does today. The split must be forgiving: the prototype's split gesture is
  precedent (`ordered.html`, band placement).
- Clamp the offset so the book cannot leave the shelf and cannot cross its
  immediate neighbour's **painted** box (a rotated neighbour's bounding box, not
  its layout box — the prototype found this the hard way).
- `foot_offset` and the lean's `footOut` share the same space. A book that leans
  has already spent its seam: either it cannot also be nudged, or the offset
  applies to the un-leaned foot position and the lean is re-planned after. Pick
  one, state it, and make the preview match.
- Refuse honestly when an offset does not fit, with a reason, rather than
  squeezing the book. A middle book in a flush row legitimately has ~±15 scene px
  of travel; do not fake more by letting it overlap.
- If the reader wants more travel than the seam allows, the honest answer is
  "move a book or widen a gap", and the UI should say so rather than silently
  stopping.

## Corrections from the code (2026-12-06)

These were measured against the real app, not the prototype. They win over the
prose above where they differ.

- **`foot_offset` must not be a margin.** `poseShelfLeans()` clears
  `marginLeft`/`marginRight` before every re-plan (`shelfLeans.ts:37-42`), so a
  margin-based offset is silently wiped on the next resize. Compose it into the
  spine's paint transform instead — the lean is already `rotate(var(--lean))` on
  `.spine` (`spines.css:49`), so the offset is a `translateX` in that same
  transform.
- **There is no foot/body split today.** `startPress` arms one long-press timer
  anywhere in the spine (`useShelfDrag.ts:487-543`). The split is new work, and
  the foot zone must be measured on the element's own box
  (`ownRect`/`measureWithoutTransform`, `:96-98`), not `getBoundingClientRect`,
  so a leaning book's zone stays its own.
- **`shelfGeometry.slots[].center` is layout-only** (`shelfGeometry.ts:69-72`)
  and deliberately ignores lean/FLIP transforms. The clamp needs *painted*
  neighbour boxes, which that geometry does not give. Measure them separately;
  do not change `shelfGeometry.ts`.
- **The drag ghost resets `--lean` to `0deg`** (`LibraryWall.tsx:731-733`). If the
  ghost is to show the book's own pose it needs the lean and the offset too,
  while still painting inside its own ghost box.

## Constraints

- `slot_index`, `capacity`, width and height are untouched by a pose drag.
- The order of books on the shelf is unchanged by a pose drag. A test must assert
  both the stored `slot_index` and the visual left-to-right order.
- `foot_offset` must survive app restart (it is stored, unlike the lean, which is
  computed from the row). Decide where it lives: see ticket 04.
- Reduced motion: the foot drag itself must not animate; a re-settle may.
- The lifted ghost is a copy of the book: it must show the book's own pose, and
  it must paint inside its ghost box (see the ghost findings in
  `docs/agents/shelf-object-art.md`).

## Verification

- Unit: a pure `clampFootOffset(book, neighbours, shelfW)` with cases for each
  edge — first book, last book, a very wide neighbour, a very narrow shelf.
- E2E at 390 viewport: drag a foot right; assert `slot_index` unchanged, order
  unchanged, `minGap >= 0.9` against both neighbours, and the book's lowest
  pixel within 1.5px of the board line.
- A 30-seed sweep of random foot offsets asserts no overlap and no book off the
  shelf.

## Notes

The prototype that proves the feel is `misalign.html` (built alongside this
spec). Read its report before starting; if it found a geometry problem this
ticket does not mention, update the ticket rather than working around it.


## What it actually delivered, measured

The ticket predicted ~±15 scene px of seam on a packed row, quoting the
prototype. The shipped row is different, and the difference is the finding:

| Row | Gap | Seam on a middle book |
|---|---|---|
| prototype, 390 viewport | authored 10–30 | ~10 css px |
| shipped `.v4-books` | **1 px** (`gap: 1px`) | **0–1 px** |
| shipped, 4 books on the 352 px strip | 1 px | ~64 px (free room at the end) |

So on a *packed* shelf a foot nudge is almost always a refusal, and the honest
message is the one the ticket asked for: move a book or make room. That is
correct, not a bug — a full shelf has no seam — but it means the hand-placed
look on a full shelf comes from the **scatter** (the lean planner) and from
stacks (ticket 03), not from nudging.

Raised rule the ticket did not fix: **a leaning book is never nudged** ("a
leaning book has already spent its seam"), and the row-wide settle scales every
stored offset by one common factor so a reflow can never overflow.

The `.spine` transform is now
`translateX(var(--foot)) rotate(var(--lean))` — one composition point in
`src/library/spine/footPaint.ts`, because the planner clears transforms and
margins on every re-plan and a separate offset would be wiped.
