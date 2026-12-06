import assert from "node:assert/strict";
import { test } from "node:test";

import {
  STACK_LIFT_PX,
  bandPositionAt,
  itemAtX,
  peakLiftPx,
  planStackDrop,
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

test("a rise inside the source book's own height is still a reorder", () => {
  // Dragging from a short book to a taller neighbour's head, as
  // tests/e2e/shelf-lean.spec.ts does: the finger rises 40 px but never clears
  // the source's own top edge. It must stay an ordinary reorder.
  const sourceTop = 220;
  const start = 300;
  const peak = 300 - STACK_LIFT_PX;
  assert.equal(peak, 260);
  assert.ok(peak > sourceTop, "still inside the source's own height");
  assert.equal(wantsStack(start, peak, sourceTop), false);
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
    stackIntent: true,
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
    stackIntent: true,
    withinSourceSpan: false,
    position: 0,
    sameShelf: true,
  };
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
    planStackDrop({ ...base, target: item("spine", 2, 100, 30), stackIntent: false }),
    { action: "none" },
    "no lift, no stack",
  );
});

test("a band dragged inside its pile reorders, and out of it stands up", () => {
  const source = { kind: "band", bookId: 4, stackId: 3 } as const;
  assert.deepEqual(
    planStackDrop({
      source,
      target: item("stack", 3, 100, 210),
      stackIntent: false,
      withinSourceSpan: true,
      position: 1,
      sameShelf: true,
    }),
    { action: "reorder", position: 1 },
  );
  assert.deepEqual(
    planStackDrop({
      source,
      target: item("spine", 8, 400, 30),
      stackIntent: false,
      withinSourceSpan: false,
      position: 0,
      sameShelf: true,
    }),
    { action: "lift", bookId: 4 },
    "leaving the pile stands the band up; it is never silently re-piled",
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

test("the item under a lifted finger is chosen by x alone", () => {
  const row = [item("spine", 1, 0, 30), item("stack", 2, 31, 210), item("spine", 3, 242, 30)];
  assert.equal(itemAtX(row, 10)?.bookId, 1);
  assert.equal(itemAtX(row, 120)?.bookId, 2);
  assert.equal(itemAtX(row, 250)?.bookId, 3);
  // Outside the row: the nearest item still answers.
  assert.equal(itemAtX(row, 900)?.bookId, 3);
  assert.equal(itemAtX([], 10), null);
});
