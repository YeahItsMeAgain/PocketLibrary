/**
 * Shelf objects: room and depth, tested through the pure interface.
 *
 * A board object spends width like a spine; a front or behind object spends
 * none and overlaps the book it describes. The reader is only offered a depth
 * the shelf can honour, and a refusal carries the px that were short.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { ShelfObject, ShelfObjectKind } from "../../src/platform/index.ts";
import { SPINE_GAP_PX } from "../../src/library/shelfRoom.ts";
import {
  DEPTH_ORDER,
  OBJECT_SIZES,
  REACH_BUDGET_PX,
  anchorAtX,
  boardFreePx,
  clampObjectX,
  coversAnchor,
  depthPlan,
  distanceToRect,
  objectSize,
  objectXAtPoint,
  planDepthFan,
  shelfItemsUsedPx,
} from "../../src/library/shelfObjectPlan.ts";

function object(
  id: number,
  kind: ShelfObjectKind,
  depth: ShelfObject["depth"],
  anchorBookId: number | null = null,
): ShelfObject {
  return { id, shelfId: 1, kind, depth, bookId: anchorBookId, x: 0 };
}

/** Seven 30 px spines with the hand-placed seam: 7 * 30 + 6 * 11 = 276 px. */
const SPINES = Array.from({ length: 7 }, () => 30);

describe("objectSize", () => {
  // The candle is the one converted kind: free.html's 46 × 143.75 scene box
  // at its own fitCase scale (358/586 = 0.6109 at the 390 phone) → 28 × 88.
  test("the candle is free.html's pillar at its honest phone size", () => {
    const free = Math.min(586, Math.max(320, 390 - 32)) / 586;
    const candle = objectSize("candle");
    assert.ok(Math.abs(candle.width - 46 * free) <= 1);
    assert.ok(Math.abs(candle.height - 143.75 * free) <= 1);
  });

  test("every kind has the prototype's declared box", () => {
    assert.deepEqual(objectSize("plant"), { width: 72, height: 212 });
    assert.deepEqual(objectSize("candle"), { width: 28, height: 88 });
    assert.deepEqual(objectSize("car"), { width: 74, height: 36 });
    assert.deepEqual(objectSize("skull"), { width: 128, height: 128 });
    assert.deepEqual(objectSize("frame"), { width: 70, height: 85 });
  });

  test("the skull reads as a real object, not a speck", () => {
    // docs/agents/shelf-object-art.md: a skull is at least 55% of a 228 px
    // standing book; a car below 12% is a speck.
    assert.ok(OBJECT_SIZES.skull.height >= 0.55 * 228);
    assert.ok(OBJECT_SIZES.car.height >= 0.12 * 228);
  });
});

describe("shelfItemsUsedPx", () => {
  test("board objects take width and front objects take none", () => {
    const board = shelfItemsUsedPx(SPINES, [object(1, "skull", "board")]);
    const front = shelfItemsUsedPx(SPINES, [object(2, "candle", "front", 1)]);
    // 276 spines + one seam + 128 skull.
    assert.equal(board, 276 + SPINE_GAP_PX + 128);
    assert.equal(front, 276, "a front object spends no row width");
    assert.equal(
      shelfItemsUsedPx(SPINES, [object(3, "frame", "behind", 1)]),
      276,
      "a behind object spends no row width",
    );
  });

  test("a board object between books counts its gaps once", () => {
    assert.equal(
      shelfItemsUsedPx([30, 30], [object(1, "car", "board")]),
      30 + SPINE_GAP_PX + 74 + SPINE_GAP_PX + 30,
    );
  });
});

/** The room seven 30px spines spend with the hand-placed seam. */
const SPINES_USED = shelfItemsUsedPx(SPINES, []);

describe("depthPlan", () => {
  test("a lone book offers behind, board and front — but never on top", () => {
    const plan = depthPlan({
      objects: [object(1, "candle", "front", 3)],
      moving: object(1, "candle", "front", 3),
      anchorBookId: 3,
      roomPx: SPINES_USED + 140,
      bookWidths: SPINES,
    });
    assert.deepEqual(plan.options, ["behind", "board", "front"]);
    assert.equal(
      plan.withheld,
      "On top needs a stack: lay two books flat first.",
      "the missing pile is explained, not silently dropped",
    );
  });

  test("a pile's base offers on top, and the plan seats it there", () => {
    const plan = depthPlan({
      objects: [],
      moving: object(1, "skull", "board"),
      anchorBookId: 3,
      roomPx: SPINES_USED + 140,
      bookWidths: SPINES,
      stackBases: [3],
    });
    assert.ok(plan.options.includes("top"));
    assert.equal(plan.options[plan.options.length - 1], "top", "on top is last");
    assert.equal(plan.withheld, null, "nothing is withheld when a pile exists");
  });

  test("a band above the base does not offer on top: only the base is a pile", () => {
    const plan = depthPlan({
      objects: [],
      moving: object(1, "skull", "board"),
      anchorBookId: 4,
      roomPx: SPINES_USED + 140,
      bookWidths: SPINES,
      stackBases: [3],
    });
    assert.ok(!plan.options.includes("top"));
  });

  test("a full board drops the board option and says how short it is", () => {
    // The board is exactly as wide as its row spends: the car needs its 74 px
    // plus one seam, and has none of it.
    const tight = [...SPINES];
    const used = shelfItemsUsedPx(tight, []);
    const roomPx = used;
    const plan = depthPlan({
      objects: [object(1, "car", "front", 2)],
      moving: object(1, "car", "front", 2),
      anchorBookId: 2,
      roomPx,
      bookWidths: tight,
    });
    assert.ok(!plan.options.includes("board"));
    assert.ok(plan.options.includes("front"));
    assert.ok(
      plan.withheld?.includes(`${74 + SPINE_GAP_PX} px`),
      plan.withheld ?? "no reason",
    );
    assert.ok(plan.withheld?.includes("0 px"), plan.withheld ?? "no reason");
  });

  test("an empty shelf with no book cannot pretend to be behind or in front", () => {
    const plan = depthPlan({
      objects: [],
      moving: object(1, "plant", "board"),
      anchorBookId: null,
      roomPx: SPINES_USED + 140,
      bookWidths: [],
    });
    assert.deepEqual(plan.options, ["board"]);
    assert.ok(plan.withheld?.includes("book"));
  });

  test("attaching over an occupied depth is offered only when the bump fits", () => {
    const occupant = object(9, "plant", "behind", 2);
    const tight = {
      objects: [occupant, object(1, "candle", "front", 2)],
      moving: object(1, "candle", "front", 2),
      anchorBookId: 2,
      bookWidths: SPINES,
    };
    const used = shelfItemsUsedPx(SPINES, [occupant]);
    // One seam short of the plant's 72 px plus its gap.
    const roomy = depthPlan({ ...tight, roomPx: used + 72 + SPINE_GAP_PX });
    assert.ok(roomy.options.includes("behind"), "the bump fits");

    const cramped = depthPlan({ ...tight, roomPx: used + 72 });
    assert.ok(!cramped.options.includes("behind"));
    assert.ok(cramped.withheld?.includes("push the plant"));
  });
});

describe("anchorAtX", () => {
  const slots = [
    { bookId: 1, left: 0, right: 30 },
    { bookId: 2, left: 31, right: 61 },
    { bookId: 3, left: 62, right: 92 },
  ];

  test("a point inside a slot picks that book", () => {
    assert.equal(anchorAtX(slots, 15), 1);
    assert.equal(anchorAtX(slots, 90), 3);
  });

  test("a point between slots picks the nearest, taken once at pickup", () => {
    assert.equal(anchorAtX(slots, 30.4), 1);
    assert.equal(anchorAtX(slots, 30.6), 2);
  });

  test("an empty shelf has no anchor", () => {
    assert.equal(anchorAtX([], 10), null);
  });
});

describe("clampObjectX", () => {
  test("an object never hangs past the strip's own edges", () => {
    // Its left edge may sit left of the anchor, but never before the strip.
    assert.equal(clampObjectX(-40, 50, 100, 352), -40);
    assert.equal(clampObjectX(-140, 50, 100, 352), -100);
    assert.equal(clampObjectX(400, 50, 100, 352), 202);
    assert.equal(clampObjectX(20, 50, 100, 352), 20);
  });

  test("the pickup x centres the object on the finger", () => {
    // Finger at strip x 130 over an anchor at 100: 130 - 100 - 25 = 5.
    assert.equal(objectXAtPoint(130, 50, 100, 352), 5);
  });
});

describe("boardFreePx", () => {
  test("the moving object's own width is not counted against it", () => {
    const skull = object(1, "skull", "board");
    const free = boardFreePx(SPINES_USED, SPINES, [skull], skull.id);
    assert.equal(free, 0, "its own width and gap come out of the sum");
  });
});

// A 390-wide phone: the cavity is roughly 390 wide and 264 tall, and one
// spine is ~30 px. The anchor is a single spine on the first shelf.
const BOUNDS = { left: 10, top: 200, width: 370, height: 264 };
function anchorAt(left: number): { left: number; top: number; width: number; height: number } {
  return { left, top: 260, width: 30, height: 190 };
}

for (const grabber of [
  { name: "a candle grabbed at its middle, left of centre", grab: { x: 120, y: 380 }, anchor: anchorAt(100) },
  { name: "a candle grabbed at its right edge", grab: { x: 150, y: 320 }, anchor: anchorAt(100) },
  { name: "a skull grabbed at its far right", grab: { x: 260, y: 300 }, anchor: anchorAt(160) },
  { name: "a plant grabbed low and left", grab: { x: 70, y: 440 }, anchor: anchorAt(120) },
  { name: "a frame grabbed on a shelf at the left edge", grab: { x: 40, y: 340 }, anchor: anchorAt(14) },
]) {
  test(`every option is reachable and clears the anchor: ${grabber.name}`, () => {
    const fan = planDepthFan({
      options: DEPTH_ORDER,
      grab: grabber.grab,
      anchor: grabber.anchor,
      bounds: BOUNDS,
    });
    assert.equal(fan.boxes.length, DEPTH_ORDER.length, "every depth has a box");
    // 44 x 44 on both axes: the prototype's 76.7 x 24 was under the minimum.
    for (const box of fan.boxes) {
      assert.ok(box.width >= 44 && box.height >= 44, `${box.depth} is finger-sized`);
    }
    // Never cover the anchor being described.
    for (const box of fan.boxes) {
      assert.ok(
        !coversAnchor(box, grabber.anchor),
        `${box.depth} must not cover the anchor it describes`,
      );
    }
    // Reach: the nearest edge of the nearest option is inside the budget.
    const nearest = Math.min(
      ...fan.boxes.map((box) => distanceToRect(grabber.grab, box)),
    );
    assert.ok(
      nearest <= REACH_BUDGET_PX,
      `nearest option is ${nearest.toFixed(1)} px away (budget ${REACH_BUDGET_PX})`,
    );
    // The finger chooses the box nearest to it.
    const active = fan.boxes.find((box) => box.depth === fan.active);
    assert.ok(active, "an active option exists");
    assert.equal(
      distanceToRect(grabber.grab, active!),
      nearest,
      "the active option is the nearest one",
    );
  });
}

test("the fan stays inside the cavity it is drawn in", () => {
  const fan = planDepthFan({
    options: DEPTH_ORDER,
    grab: { x: 25, y: 210 },
    anchor: anchorAt(14),
    bounds: BOUNDS,
  });
  for (const box of fan.boxes) {
    assert.ok(box.left >= BOUNDS.left, `${box.depth} left edge inside`);
    assert.ok(
      box.left + box.width <= BOUNDS.left + BOUNDS.width,
      `${box.depth} right edge inside`,
    );
    assert.ok(box.top >= BOUNDS.top, `${box.depth} top inside`);
    assert.ok(
      box.top + box.height <= BOUNDS.top + BOUNDS.height,
      `${box.depth} bottom inside`,
    );
  }
});

test("on top is offered only with a pile, and its box is reachable", () => {
  const without = depthPlan({
    objects: [],
    moving: object(1, "skull", "board"),
    anchorBookId: 1,
    roomPx: 800,
    bookWidths: SPINES,
  });
  const noPile = planDepthFan({
    options: without.options,
    grab: { x: 150, y: 300 },
    anchor: anchorAt(100),
    bounds: BOUNDS,
  });
  for (const box of noPile.boxes) {
    assert.notEqual(box.depth as string, "top", "no pile, no on-top box");
  }

  const withPile = depthPlan({
    objects: [],
    moving: object(1, "skull", "board"),
    anchorBookId: 1,
    roomPx: 800,
    bookWidths: SPINES,
    stackBases: [1],
  });
  const pile = planDepthFan({
    options: withPile.options,
    grab: { x: 150, y: 300 },
    anchor: anchorAt(100),
    bounds: BOUNDS,
  });
  assert.equal(pile.boxes.length, withPile.options.length);
  assert.ok(pile.boxes.some((box) => box.depth === "top"));
  for (const box of pile.boxes) {
    assert.ok(box.left >= BOUNDS.left && box.left + box.width <= BOUNDS.left + BOUNDS.width);
    assert.ok(box.top >= BOUNDS.top && box.top + box.height <= BOUNDS.top + BOUNDS.height);
  }
});
