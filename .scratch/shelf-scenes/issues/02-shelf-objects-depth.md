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

## The defects to fix (measured on the prototype, do not copy B)

The prototype's depth control is "still not perfect and a bit hard to use". These
are the measurements, taken at 390 viewport on `ordered.html` by dragging the
candle (a front object on a 6-book run):

**1. The control is far from the finger.** The control sits in the strip above
the case; the grabbed candle is inside it. Travel from the grab point to the
nearest edge of each option:

| Option | Box | Travel from grab |
|---|---|---|
| Behind | 76.7 × 24 at 13,298 | **127.7 px** |
| In front | 76.7 × 24 at 93,298 | **127.4 px** |
| On top | 76.7 × 24 at 172,298 | **147.4 px** |

A quarter of the phone's width, held one-handed, over a control 24px tall. The
options are also only **76.7 × 24** — under the 44px minimum on one axis.

**2. The choice can be silently ignored.** "On top" renders with
`text-decoration: line-through` and `.off{opacity:.28}` when the anchor is a run
rather than a stack — but the reader can still travel to it and tap. Measured: a
full drag to the disabled "On top" option leaves the plan at
`attach/front`, and the drop commits **front** with no toast, no hint, and no
explanation. The reader's last deliberate action did nothing and said nothing.
The control was `147px` away, so this is a long trip to a dead end.

**3. The target group can change while travelling.** While the finger is over
the shelf the plan looks only at what is under it (`targetGid g104, run`). The
control's keep-alive corridor keeps the *chosen group* alive, but not the choice:
the plan's `x` moved from `24` at the grab to `75` at the control, so the
object's eventual horizontal position is decided at the far end of the trip
rather than where it was picked up.

What is already right and must be kept: no option's box overlaps a book (measured
0 overlaps across all three), and choosing an enabled option commits what it says
("Behind" → `back=true`, front cleared).

Requirements for the replacement:

- Reachable without the finger leaving the case: every option within the travel
  the hand already has while holding the object. Treat ~60px as the budget, not
  127px.
- Each option's touch target at least 44 × 44 px at phone scale.
- **Never offer an option that cannot be honoured.** If `on-top` needs a stack and
  the anchor is a run, do not draw a struck-through dead option to travel to;
  either omit it or show why inline, once, where the reader already is.
- It must never cover the anchor it is describing. If it must overlay the shelf,
  show the target some other way (its outline, a reserved strip) rather than
  covering it.
- The preview and the drop must agree, including the horizontal position: what
  the reader saw at pickup should not be re-decided by a trip to a control.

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
