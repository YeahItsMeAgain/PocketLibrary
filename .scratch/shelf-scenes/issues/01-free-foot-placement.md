# 01: Free foot placement (pose, not order)

**Status:** ready-for-agent
**Blocked by:** None (leans and wear already ship)

## What to build

A book's foot can be dragged sideways along the board so the reader can
deliberately misalign the row. This is the "directness" stolen from variant C:
the thing you touch goes where you put it — but it changes the book's **pose**,
never its **index**.

Add to the book row:

- `foot_offset`: an optional signed value in scene px, stored per book, default
  `0`. Positive moves the book right along the board.
- A drag on a book's **foot** (the bottom ~18% of the spine) changes
  `foot_offset` and does not reorder. A drag on the **body** reorders, exactly as
  it does today. The split must be forgiving: the prototype's split gesture is
  precedent (`ordered.html`, band placement).
- Clamp the offset so the book cannot leave the shelf and cannot cross its
  immediate neighbour by more than a hair (the lean already reserves
  `footOut`; `foot_offset` composes with it, they are not the same number).
- Refuse honestly when an offset does not fit, with a reason, rather than
  squeezing the book.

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
