# 02: Shelf objects with a reachable depth control

**Status:** ready-for-agent
**Blocked by:** 01 (shares the pose/clamp seam and the board-line work)

## What to build

Objects standing on the shelf — plant, candle, frame, skull, car — with the depth
mechanism from variant B, whose **usability defects are fixed** rather than
copied.

## The mechanism to keep (B's)

- An object has a `depth`: `behind` / `board` / `front`.
- A `front` object is anchored to a group (a run) and carries an `x` offset, so
  it overlaps that run without taking width from the row.
- A `behind` object is likewise anchored and sits behind the run.
- One object per anchor per depth. Attaching a second bumps the first out to its
  own board position rather than silently replacing it.
- Objects on the board take real width. Objects in front take none.

## The defects to fix (measured, do not copy B)

The prototype's depth control is "still not perfect and a bit hard to use". The
prototype agent measured the specifics; read
`/tmp/opencode/fix1205/w-lean/REPORT.md` and transcribe the numbers here before
starting. The known shapes of the problem:

- The control appears **away from the finger**, so the reader has to travel to it
  while still holding the object.
- The control **floats over the books it is describing**, so the thing it is
  choosing between is covered by the thing doing the choosing.
- A finger that is **over a book** is not over the control, so the target changes
  under the hand at the moment it matters.

Requirements for the replacement:

- Reachable without the finger leaving the case: the choose-depth affordance must
  be within the travel the hand already has while holding the object.
- It must never cover the anchor it is describing. If it must overlay the shelf,
  show the target some other way (its outline, a reserved strip) rather than
  covering it.
- Each option's touch target is at least 44×44 px at phone scale.
- The preview and the drop must agree: if the control says "in front", the drop
  is in front.

## Constraints

- Do not invent a new data model for depth beyond what B proves.
- `on-top` stays **disabled** until ticket 03 (stacks) exists. Do not ship a
  'top' option that silently becomes 'front'.
- Objects never take the row past 560 scene px when on the board; when the board
  is full the honest answers are "refuse" or "put it in front", and the reader
  must see which one happened.

## Verification

- E2E: for each depth, the control's option is reachable by a real CDP touch from
  the shelf; measure the distance from the grab point to the nearest option edge
  and assert it is under the reach budget the ticket records.
- E2E: with the control open, no option's box intersects the anchor's box.
- E2E: the preview layer matches the committed layer for all three depths.
- Refusal: a board object on a full shelf refuses with a reason and does not
  silently become a front object.

## Notes

The prototype's `.obj-glow` on the candle is `pointer-events: none` and must stay
so: a glow that takes pointer events extends the hit target invisibly.
