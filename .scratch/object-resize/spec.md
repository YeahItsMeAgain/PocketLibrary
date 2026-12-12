# Object resize, multiple objects on a stack, and a seated picture on top

**Status:** ready-for-agent

## Problem Statement

A shelf object keeps the one catalogue size it was placed with. The reader
cannot make a framed picture smaller, a candle bigger, or anything in
between, except by swapping kinds. A stack top holds at most one object,
and only ever one picture really looks at home there: a framed picture
placed on top stands as a flat, upright billboard. Its base is horizontal
while the top book's cover is a yawed plane under the pile's pitched
camera, its seat is the height of the cover's nearest corner and front
lip rather than the surface under the picture, and its shadow hangs
detached over the pile's front face. It reads as pasted on, not standing
on the book.

## Solution

Shelf objects gain a reader-set uniform scale, set PowerPoint-style by
dragging a selected object's corner handles in Edit mode and by a slider
in the depth bar. The scale is stored with the object, survives restart,
move and backup, and spends room at its scaled size when it stands on
the board. A stack top may hold several objects of any kind side by
side, never overlapping. An object on top is seated on the top book's
own cover: its base sits inset on the surface, turned and foreshortened
with that book's yaw, its verticals stay vertical, and a contact shadow
grounds it on the cover.

## User Stories

1. As a reader, I want to resize any shelf object by dragging a corner, so that the picture, plant or candle is the size I want on my shelf.
2. As a reader, I want resize to keep the object's proportions, so that nothing looks stretched.
3. As a reader, I want resizing to work in Edit mode on the selected object, so that it never fights with dragging the object to a new place.
4. As a reader, I want a big object's corner handles to be easy to grab with a finger, so that resizing works by touch.
5. As a reader, I want the size I set to still be there after I close and reopen the app, so that arranging my shelf is permanent.
6. As a reader, I want a resized board object to spend the room its new size takes, so that the shelf's room stays honest.
7. As a reader, I want an object that outgrows the shelf to be refused with the room it needs and has, so that I am never silently squeezed or teleported.
8. As a reader, I want resizing to be undoable like other shelf edits, so that a mistyped drag is recoverable.
9. As a reader, I want to put several things on top of one stack, not just one picture, so that a pile can carry a frame and a candle together.
10. As a reader, I want any kind of object on a stack top, not only pictures, so that dressing a pile is not kind-restricted.
11. As a reader, I want objects on a stack top to sit side by side without painting over each other, so that the pile stays readable.
12. As a reader, I want a full stack top to refuse another object with the numbers, so that I know why it did not land.
13. As a reader, I want a picture on a stack to stand on the top book's cover, turned the way that book lies, so that it looks placed rather than pasted.
14. As a reader, I want the picture's base inset on the cover with cover visible in front of it, so that it does not balance on the front lip.
15. As a reader, I want a contact shadow under objects on a stack, so that they read as resting on the book.
16. As a reader, I want drag and decorate previews to show the same seating the object lands with, so that where I put it is where it stays.
17. As a reader, I want turning the top book of a pile to carry the object on top with it without a jump, so that the object always rides its book.
18. As a reader, I want backup and restore to keep sizes and stack-top groupings, so that a restored library looks like the one I arranged.

## Implementation Decisions

- Object size is a stored uniform scale percentage per shelf object
  (default 100, bounded 40–200), aspect always preserved. It is pose,
  not placement: it never changes a shelf, an anchor, an order or a depth.
- Effective size is catalogue size times scale everywhere room, overlap,
  paint and hit geometry are computed. Board objects spend their scaled
  width; an over-room resize or placement is refused with needed/free
  numbers, as placements are refused today.
- The setter follows the existing single-purpose setter pattern for
  shelf objects, through contract, shell, core service and browser mock,
  including validation, undo and backup/restore. A scale lost on
  backup restore counts as a bug, not a default.
- Resize interaction: in Edit mode the selected object shows a selection
  frame with corner handles of at least 44px touch target. Dragging a
  corner scales about the planted base, live, with a percentage readout;
  one commit on release, cancel restores. A slider in the depth bar
  offers the same scale for precision and as a gesture-free path.
- `top` is the one depth relaxed from one-object-per-anchor: a stack
  top may hold many objects. `behind`, `front` and `board` keep the
  bump rule. Top objects may not overlap each other (2px tolerance,
  matching board paint); a placement or move that overlaps, or that
  does not fit the top book's surface, is refused with the numbers.
  No bump on `top`: the newcomer is refused, never the occupant moved.
- Top seating geometry is derived from the top band's own projection:
  the object's contact point is inset on the cover (at the cover's
  mid-depth, not the front lip), the base direction follows the band's
  projected length direction, width is foreshortened by the band's yaw,
  and vertical edges stay screen-vertical. The along-length position
  stored for existing objects keeps its meaning, so existing top
  objects keep their place along the book and only their seating moves.
- The same seating transform applies in settled paint, drag preview,
  decorate preview and live band-turn preview — one geometry, four
  callers. Hit boxes may stay bounding-box based.
- The detached offset drop shadow is replaced for `top` objects by a
  contact shadow lying on the cover under the base, following the
  base direction.
- Schema: one additive column migration for scale; the anchor unique
  index becomes partial, excluding `top`, in the same or a following
  migration. Backup manifest gains the scale and exempts duplicate
  `top` anchors.

## Testing Decisions

- Good tests assert painted/returned behaviour at existing seams, never
  internals, and expected geometry comes from the cover polygon or
  stated numbers — never recomputed with the code under test.
- E2E at phone size is the primary seam for seating: existing stack and
  shelf-object suites, extended with frame/photo on top at several band
  yaws, asserting base corners and centre lie on the cover polygon,
  preview/landed agreement, and the ride-a-turn invariant. The current
  scalar-seat assertions are replaced, not kept beside the new ones.
- Unit tests for the seating/extent geometry and the object plan at
  yaw extremes, following the existing stack-pose and shelf-object-plan
  suites.
- Core service tests for scale validation, scaled board room/paint
  refusal, multiple-top placement/move refusal and overlap; mock parity
  is covered by the same e2e flows running against the mock seam.
- Migration and backup round-trip tests for scale and multiple tops.
- Visual verification: phone-size screenshots of frame, photo and a
  wide kind on a stack before/after, judged beside a standing book.

## Out of Scope

- Free-form (non-uniform) resizing or rotation of objects by hand.
- Moving an object to a precise depth across the cover (a setback
  control); the inset is fixed at mid-cover.
- Resizing books, stack bands or shelves.
- Pinch-to-resize as the primary gesture (handles and slider cover it).

## Further Notes

Reproduction evidence (2026-12-12): a seeded frame at `top` lands its
box bottom 0.2px from the scalar seat yet paints unrotated at the pile's
edge with no transform, teetering on the front lip — the seat scalar,
not a stored offset, is the bug. Ranked causes: plane mismatch, scalar
seat at the nearest corner, front-lip contact, detached shadow, seat
frozen during live turns.
