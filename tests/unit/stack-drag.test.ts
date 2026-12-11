import assert from "node:assert/strict";
import { test } from "node:test";

import {
  BAND_AXIS_LOCK_PX,
  STACK_DWELL_MS,
  STACK_DX_LIMIT_PX,
  STACK_INTENT,
  STACK_LIFT_PX,
  STACK_TRAVEL_PX,
  bandAxisForTravel,
  bandPoseForAxis,
  bandPositionAt,
  inStackZone,
  stackZoneTarget,
  targetAcceptsRelease,
  itemAtX,
  noteDwell,
  dwellSatisfied,
  peakLiftPx,
  planStackDrop,
  stackIntentFor,
  wantsStack,
  type RowItem,
} from "../../src/library/stackDrag.ts";

/**
 * The gesture's decisions, without a browser. The prototype stacked a book on
 * a 24 px sideways nudge; these tests pin the rules that stop that happening.
 */

function item(
  kind: "spine" | "stack",
  bookId: number,
  left: number,
  width: number,
): RowItem {
  return {
    kind,
    bookId,
    stackId: kind === "stack" ? bookId : null,
    left,
    right: left + width,
  };
}

test("a sideways nudge is never a stack gesture", () => {
  // The finger moved sideways at the same height: peak lift is zero.
  const sourceTop = 200;
  assert.equal(peakLiftPx(300, 300), 0);
  assert.equal(wantsStack(300, 300, sourceTop), false);
  // A small jitter still is not a lift.
  assert.equal(
    wantsStack(300, 300 - (STACK_LIFT_PX - 1), sourceTop),
    false,
  );
});

test("a 24px rise is a lift even inside the source book's own height", () => {
  // Device testing killed the clear-the-head rule: a natural pickup travels
  // sideways before it clears a 200px source, so stacks almost never formed.
  // The release zone, not head clearance, now keeps reorders honest (a
  // low release beside the target still reorders in the e2e specs).
  const sourceTop = 220;
  const start = 300;
  const peak = 300 - STACK_LIFT_PX;
  assert.equal(peak, 276);
  assert.ok(peak > sourceTop, "still inside the source's own height");
  assert.equal(wantsStack(start, peak, sourceTop), true);
  assert.equal(STACK_LIFT_PX, 24);
});

test("the lift is the peak, not the finger's final height", () => {
  // Pick a book up clear of its head, then lower it onto the target: the last
  // y is near the start, but the gesture is still a deliberate lift.
  const sourceTop = 200;
  const start = 300;
  const peak = sourceTop - 30;
  assert.ok(wantsStack(start, peak, sourceTop));
  assert.equal(peakLiftPx(start, 300), 0, "a press with no rise is no lift");
  // A rise only ever counts upward.
  assert.equal(peakLiftPx(300, 360), 0);
});

test("a lifted book dropped on another book forms a pile of that base", () => {
  const plan = planStackDrop({
    source: { kind: "book", bookId: 1 },
    target: item("spine", 2, 100, 30),
    stackIntent: "lift",
    withinSourceSpan: false,
    position: 0,
    sameShelf: true,
  });
  assert.deepEqual(plan, { action: "form", baseBookId: 2 });
});

test("a lifted book dropped on a pile joins at the seam under the finger", () => {
  const plan = planStackDrop({
    source: { kind: "book", bookId: 1 },
    target: item("stack", 9, 200, 210),
    stackIntent: true,
    withinSourceSpan: false,
    position: 2,
    sameShelf: true,
  });
  assert.deepEqual(plan, { action: "add", stackId: 9, position: 2 });
});

test("a lifted book over nothing, over itself, or on another shelf only moves", () => {
  const base = {
    source: { kind: "book", bookId: 1 } as const,
    stackIntent: "lift",
    withinSourceSpan: false,
    position: 0,
    sameShelf: true,
  } as const;
  assert.deepEqual(planStackDrop({ ...base, target: null }), { action: "none" });
  assert.deepEqual(
    planStackDrop({ ...base, target: item("spine", 1, 100, 30) }),
    { action: "none" },
    "a book cannot be stacked on itself",
  );
  assert.deepEqual(
    planStackDrop({ ...base, target: item("spine", 2, 100, 30), sameShelf: false }),
    { action: "none" },
    "a pile is books on one shelf; a cross-shelf drop is an ordinary move",
  );
  assert.deepEqual(
    planStackDrop({ ...base, target: item("spine", 2, 100, 30), stackIntent: "none" }),
    { action: "none" },
    "no lift, no stack",
  );
});

test("a release on a neighbour's upper half forms without a lift", () => {
  // Grab-and-lay: no hold, no 40px rise, but the finger came down on the
  // target's head. Books stand 198–238px, so the halves are ~100px each.
  const target = {
    ...item("spine", 2, 100, 30),
    top: 300,
    height: 210,
  };
  const base = {
    source: { kind: "book", bookId: 1 } as const,
    stackIntent: "droppedOn" as const,
    withinSourceSpan: false,
    position: 0,
    sameShelf: true,
  };
  // Above the two-thirds line (300 + 140): onto the book.
  assert.deepEqual(
    planStackDrop({ ...base, target, clientY: 380 }),
    { action: "form", baseBookId: 2 },
  );
  // At the old midline (300 + 105): comfortably in the upper two-thirds.
  assert.deepEqual(
    planStackDrop({ ...base, target, clientY: 405 }),
    { action: "form", baseBookId: 2 },
  );
  // In the lower third: beside the book, an ordinary reorder — never a pile.
  assert.deepEqual(
    planStackDrop({ ...base, target, clientY: 480 }),
    { action: "none" },
  );
});

test("targetAcceptsRelease: upright upper two-thirds, pile anywhere", () => {
  const spine = { ...item("spine", 2, 100, 30), top: 100, height: 210 };
  assert.equal(targetAcceptsRelease(spine, 90), true, "above the head");
  assert.equal(targetAcceptsRelease(spine, 200), true, "upper two-thirds");
  assert.equal(targetAcceptsRelease(spine, 240), true, "at the two-thirds line");
  assert.equal(targetAcceptsRelease(spine, 241), false, "lower third is beside");
  const pile = { ...item("stack", 9, 200, 210), top: 300, height: 120 };
  assert.equal(targetAcceptsRelease(pile, 410), true, "anywhere on the pile");
  assert.equal(targetAcceptsRelease(pile, 430), true, "just below the pile foot");
  assert.equal(targetAcceptsRelease(pile, 500), false, "well below");
  assert.equal(targetAcceptsRelease(item("spine", 2, 100, 30), 10), false, "no geometry");
});

test("inStackZone expands the box sideways by 20px a side", () => {
  const spine = { ...item("spine", 2, 100, 30), top: 100, height: 210 };
  assert.equal(inStackZone(spine, 85, 150), true, "15px off the left edge");
  assert.equal(inStackZone(spine, 145, 150), true, "15px off the right edge");
  assert.equal(inStackZone(spine, 79, 150), false, "past the expansion");
  assert.equal(inStackZone(spine, 115, 280), false, "lower third, centred");
  const row = [spine, { ...item("stack", 9, 200, 210), top: 300, height: 120 }];
  assert.equal(stackZoneTarget(row, 145, 150)?.bookId, 2);
  assert.equal(stackZoneTarget(row, 500, 150), null, "nowhere near either");
});

test("a dwelled-over target is lift intent even with no rise", () => {
  const target = { ...item("spine", 2, 100, 30), top: 300, height: 210 };
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 380,
      sourceTop: 320,
      releaseY: 380,
      target,
      direct: true,
      dwelled: true,
    }),
    STACK_INTENT.lift,
  );
});

test("dwell matures only after STACK_DWELL_MS over one target", () => {
  const target = { ...item("spine", 2, 100, 30), top: 300, height: 210 };
  const state = { dwellKey: null, dwellSince: 0 };
  // First sighting starts the clock; one ms short is still short, the
  // dwell itself matures.
  assert.equal(noteDwell(state, target, 1_000), false);
  assert.equal(noteDwell(state, target, 1_000 + STACK_DWELL_MS - 1), false);
  assert.equal(dwellSatisfied(state, target, 1_000 + STACK_DWELL_MS - 1), false);
  assert.equal(noteDwell(state, target, 1_000 + STACK_DWELL_MS), true);
  assert.equal(dwellSatisfied(state, target, 1_000 + STACK_DWELL_MS), true);
  // Moving to another target (or off the row) restarts the clock.
  const other = { ...item("spine", 3, 140, 30), top: 300, height: 210 };
  assert.equal(noteDwell(state, other, 1_160), false);
  assert.equal(dwellSatisfied(state, target, 1_400), false);
  assert.equal(noteDwell(state, null, 1_410), false);
  assert.equal(dwellSatisfied(state, other, 1_600), false);
});

test("a sideways drag is no stack intent even over a target's upper half", () => {
  // The rows' heights can put a purely sideways release inside a neighbour's
  // upper half. With no rise at any point the gesture still means "reorder",
  // which is the guarantee the shelf-stacks spec pins.
  const target = { ...item("spine", 2, 100, 30), top: 300, height: 210 };
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 380,
      sourceTop: 320,
      releaseY: 380,
      target,
      direct: true,
    }),
    STACK_INTENT.none,
  );
  // Below the slop is hand jitter, not an upward intent.
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 380 - (STACK_TRAVEL_PX - 1),
      sourceTop: 320,
      releaseY: 380,
      target,
      direct: true,
    }),
    STACK_INTENT.none,
  );
  // A direct drag that rose and released on the upper half is the grab-and-lay
  // path.
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 380 - STACK_TRAVEL_PX,
      sourceTop: 320,
      releaseY: 380,
      target,
      direct: true,
    }),
    STACK_INTENT.droppedOn,
  );
  // A held drag means "move this": even over an upper half it only reorders.
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 380 - STACK_TRAVEL_PX,
      sourceTop: 320,
      releaseY: 380,
      target,
      direct: false,
    }),
    STACK_INTENT.none,
  );
  // The same rise released on the lower half is "beside": still a reorder.
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 380 - STACK_TRAVEL_PX,
      sourceTop: 320,
      releaseY: 480,
      target,
      direct: true,
    }),
    STACK_INTENT.none,
  );
  // Clearing the source's own head is the deliberate lift, which the plan
  // accepts for any target half (and with or without a direct start).
  assert.equal(
    stackIntentFor({
      startY: 380,
      peakY: 300,
      sourceTop: 320,
      releaseY: 480,
      target,
      direct: false,
    }),
    STACK_INTENT.lift,
  );
});

test("a droppedOn book dropped on a pile joins it at the seam", () => {
  assert.deepEqual(
    planStackDrop({
      source: { kind: "book", bookId: 1 },
      target: { ...item("stack", 9, 200, 210), top: 300, height: 120 },
      stackIntent: "droppedOn",
      withinSourceSpan: false,
      position: 2,
      sameShelf: true,
      clientY: 320,
    }),
    { action: "add", stackId: 9, position: 2 },
  );
});

test("a band dragged inside its pile reorders, and out of it stands up", () => {
  const source = { kind: "band", bookId: 4, stackId: 3 } as const;
  // Vertical travel dominates (110px down against 20px across): a lift and
  // drop, which reorders exactly as before.
  assert.deepEqual(
    planStackDrop({
      source,
      target: null,
      stackIntent: "none",
      withinSourceSpan: true,
      position: 1,
      sameShelf: true,
      travel: { dx: 20, dy: 110 },
    }),
    { action: "reorder", position: 1 },
  );
  assert.deepEqual(
    planStackDrop({
      source,
      target: item("spine", 8, 400, 30),
      stackIntent: "none",
      withinSourceSpan: false,
      position: 0,
      sameShelf: true,
    }),
    { action: "lift", bookId: 4 },
    "leaving the pile stands the band up; it is never silently re-piled",
  );
});

test("a band released on a standing book's upper half lays itself onto that book", () => {
  const source = { kind: "band", bookId: 2, stackId: 1 } as const;
  const target = { ...item("spine", 8, 400, 30), top: 300, height: 210 };
  // The band is out of its pile and the finger came down on the book's head:
  // the grab-and-lay path. Storage has no direct band-to-standing-book
  // command, so the plan names the lift-then-form composition the hook runs.
  assert.deepEqual(
    planStackDrop({
      source,
      target,
      stackIntent: "none",
      withinSourceSpan: false,
      position: 0,
      sameShelf: true,
      clientY: 380,
    }),
    { action: "liftThenForm", bookId: 2, baseBookId: 8 },
  );
  // On the lower half it stands up instead — the deliberate move.
  assert.deepEqual(
    planStackDrop({
      source,
      target,
      stackIntent: "none",
      withinSourceSpan: false,
      position: 0,
      sameShelf: true,
      clientY: 480,
    }),
    { action: "lift", bookId: 2 },
  );
  // Cross-shelf is never a silent re-pile.
  assert.deepEqual(
    planStackDrop({
      source,
      target,
      stackIntent: "none",
      withinSourceSpan: false,
      position: 0,
      sameShelf: false,
      clientY: 380,
    }),
    { action: "lift", bookId: 2 },
  );
});

test("a band dropped on another pile restacks via lift-then-add, never a bare add", () => {
  const source = { kind: "band", bookId: 2, stackId: 1 } as const;
  const target = { ...item("stack", 9, 400, 210), top: 300, height: 120 };
  // The cf0a6b9 dead-end: a bare `add` for a book still in its own pile,
  // which the service rightly refuses ("already in a stack"). The band must
  // lift out first, then join — top, middle, or bottom band alike.
  assert.deepEqual(
    planStackDrop({
      source,
      target,
      stackIntent: "none",
      withinSourceSpan: false,
      position: 2,
      sameShelf: true,
      clientY: 400,
    }),
    { action: "liftThenAdd", bookId: 2, stackId: 9, position: 2 },
  );
  // Its own pile (expanded edge) is not a restack target: it stands up.
  assert.deepEqual(
    planStackDrop({
      source,
      target: { ...target, stackId: 1, bookId: 1 },
      stackIntent: "none",
      withinSourceSpan: false,
      position: 0,
      sameShelf: true,
      clientY: 400,
    }),
    { action: "lift", bookId: 2 },
  );
});

test("a sideways travel inside its pile places the band with that travel", () => {
  const source = { kind: "band", bookId: 4, stackId: 3 } as const;
  // Sideways travel dominates (60px across against 5px down): the band places
  // (ticket 03's gap), and the stagger is the gesture's own travel.
  assert.deepEqual(
    planStackDrop({
      source,
      target: null,
      stackIntent: "none",
      withinSourceSpan: true,
      position: 0,
      sameShelf: true,
      travel: { dx: 60, dy: 5 },
    }),
    { action: "place", bookId: 4, stackId: 3, yawDeg: 0, dxPx: 60 },
  );
  assert.deepEqual(
    planStackDrop({
      source,
      target: null,
      stackIntent: "none",
      withinSourceSpan: true,
      position: 0,
      sameShelf: true,
      travel: { dx: -35, dy: 2 },
    }),
    { action: "place", bookId: 4, stackId: 3, yawDeg: 0, dxPx: -35 },
  );
});

test("a place keeps the band's stored yaw and clamps its stagger", () => {
  const source = { kind: "band", bookId: 4, stackId: 3 } as const;
  // The command's dx limit is ±80: a longer drag lands at the furthest legal
  // stagger, and the turn the band already had is never flattened to 0.
  assert.deepEqual(
    planStackDrop({
      source,
      target: null,
      stackIntent: "none",
      withinSourceSpan: true,
      position: 0,
      sameShelf: true,
      travel: { dx: 140, dy: 3 },
      bandYawDeg: 12.5,
    }),
    {
      action: "place",
      bookId: 4,
      stackId: 3,
      yawDeg: 12.5,
      dxPx: STACK_DX_LIMIT_PX,
    },
  );
  assert.deepEqual(
    planStackDrop({
      source,
      target: null,
      stackIntent: "none",
      withinSourceSpan: true,
      position: 0,
      sameShelf: true,
      travel: { dx: -140, dy: -3 },
      bandYawDeg: -20,
    }),
    {
      action: "place",
      bookId: 4,
      stackId: 3,
      yawDeg: -20,
      dxPx: -STACK_DX_LIMIT_PX,
    },
  );
});

test("a tiny sideways travel below the threshold still reorders", () => {
  const source = { kind: "band", bookId: 4, stackId: 3 } as const;
  const base = {
    source,
    target: null,
    stackIntent: "none" as const,
    withinSourceSpan: true,
    sameShelf: true,
  };
  // A tap's jitter names no direction: the safe default (reorder) stands.
  assert.deepEqual(
    planStackDrop({ ...base, position: 1, travel: { dx: 4, dy: 0 } }),
    { action: "reorder", position: 1 },
  );
  assert.deepEqual(
    planStackDrop({
      ...base,
      position: 1,
      travel: { dx: STACK_TRAVEL_PX - 1, dy: 0 },
    }),
    { action: "reorder", position: 1 },
  );
  assert.deepEqual(
    planStackDrop({
      ...base,
      position: 1,
      travel: { dx: STACK_TRAVEL_PX, dy: 0 },
    }),
    {
      action: "place",
      bookId: 4,
      stackId: 3,
      yawDeg: 0,
      dxPx: STACK_TRAVEL_PX,
    },
  );
  // Without travel (geometry not measured) nothing places: the seam the old
  // plan names is the safe default.
  assert.deepEqual(
    planStackDrop({ ...base, position: 1 }),
    { action: "reorder", position: 1 },
  );
});
test("a vertical travel with no lift still does not place or form", () => {
  // A band dragged up or down inside its pile is a lift-and-drop: it reorders
  // and never stores a pose.
  const source = { kind: "band", bookId: 4, stackId: 3 } as const;
  assert.deepEqual(
    planStackDrop({
      source,
      target: null,
      stackIntent: "none",
      withinSourceSpan: true,
      position: 1,
      sameShelf: true,
      travel: { dx: 3, dy: 60 },
    }),
    { action: "reorder", position: 1 },
  );
  // A standing book with no lift never forms a pile, however it travelled.
  assert.deepEqual(
    planStackDrop({
      source: { kind: "book", bookId: 1 },
      target: item("spine", 2, 100, 30),
      stackIntent: "none",
      withinSourceSpan: false,
      position: 0,
      sameShelf: true,
      travel: { dx: 2, dy: 70 },
    }),
    { action: "none" },
  );
});

test("the seam under a finger counts the bands painted below it", () => {
  // Three bands, bottom-first, painted from the board up: centres 300, 272, 244.
  const centres = [300, 272, 244];
  assert.equal(bandPositionAt(centres, 320), 0, "below the pile: the base");
  assert.equal(bandPositionAt(centres, 290), 1, "between the bottom two");
  assert.equal(bandPositionAt(centres, 260), 2, "between the top two");
  assert.equal(bandPositionAt(centres, 10), 3, "above the pile: on top");
});

test("an Edit band drag locks to its dominant axis and poses only that axis", () => {
  // Below the lock travel the finger has not spoken: nothing poses.
  assert.equal(bandAxisForTravel(BAND_AXIS_LOCK_PX - 1, 0), null);
  assert.equal(bandAxisForTravel(0, BAND_AXIS_LOCK_PX - 1), null);
  // Sideways-dominant travel turns, vertical-dominant slides — including a
  // diagonal arc, whose minor axis must never leak into the other pose.
  assert.equal(bandAxisForTravel(160, 60), "turn");
  assert.equal(bandAxisForTravel(-160, -20), "turn");
  assert.equal(bandAxisForTravel(30, 90), "slide");
  assert.equal(bandAxisForTravel(-10, -50), "slide");
  // A turn changes only the yaw: the stored slide is held to the digit, at
  // either extreme, however far the finger also travelled vertically.
  assert.deepEqual(bandPoseForAxis("turn", -9, 1, 160, 60), {
    yawDeg: 39,
    dxPx: 1,
  });
  assert.deepEqual(bandPoseForAxis("turn", -9, 1, -200, 80), {
    yawDeg: -45,
    dxPx: 1,
  });
  assert.deepEqual(bandPoseForAxis("turn", 18, -9, 200, 0), {
    yawDeg: 45,
    dxPx: -9,
  });
  // A slide changes only the slide, by the vertical travel, clamped.
  assert.deepEqual(bandPoseForAxis("slide", -9, 1, 120, 40), {
    yawDeg: -9,
    dxPx: 41,
  });
  assert.deepEqual(bandPoseForAxis("slide", 12.5, 70, 0, 60), {
    yawDeg: 12.5,
    dxPx: 80,
  });
  assert.deepEqual(bandPoseForAxis("slide", 12.5, -70, 0, -60), {
    yawDeg: 12.5,
    dxPx: -80,
  });
});

test("the item under a lifted finger is chosen by x alone", () => {
  const row = [item("spine", 1, 0, 30), item("stack", 2, 31, 210), item("spine", 3, 242, 30)];
  assert.equal(itemAtX(row, 10)?.bookId, 1);
  assert.equal(itemAtX(row, 120)?.bookId, 2);
  assert.equal(itemAtX(row, 250)?.bookId, 3);
  // Outside the row: the nearest item still answers.
  assert.equal(itemAtX(row, 900)?.bookId, 3);
  assert.equal(itemAtX([], 10), null);
});
