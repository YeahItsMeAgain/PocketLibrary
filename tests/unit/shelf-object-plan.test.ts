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
  OBJECT_SIZES,
  anchorAtX,
  boardFreePx,
  boardLeftRanges,
  clampObjectLeftPx,
  clampObjectX,
  depthPlan,
  objectScalePct,
  objectSize,
  scaledSize,
  sizeOfObject,
  objectXAtPoint,
  pinBoardLeftPx,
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
    assert.deepEqual(objectSize("dragon"), { width: 220, height: 178 });
    assert.deepEqual(objectSize("frame"), { width: 70, height: 85 });
  });

  test("the skull reads as a real object, not a speck", () => {
    // docs/agents/shelf-object-art.md: a skull is at least 55% of a 228 px
    // standing book; a car below 12% is a speck.
    assert.ok(OBJECT_SIZES.skull.height >= 0.55 * 228);
    assert.ok(OBJECT_SIZES.car.height >= 0.12 * 228);
  });
});

describe("object scale", () => {
  test("absent scale reads as the catalogue size at 100%", () => {
    const plain = object(1, "frame", "board");
    assert.equal(objectScalePct(plain), 100);
    assert.deepEqual(sizeOfObject(plain), { width: 70, height: 85 });
  });

  test("a scaled object keeps its proportions at the scaled box", () => {
    assert.deepEqual(scaledSize("frame", 150), { width: 105, height: 128 });
    assert.deepEqual(scaledSize("candle", 50), { width: 14, height: 44 });
    assert.deepEqual(scaledSize("skull", 200), { width: 256, height: 256 });
    const big = { ...object(2, "frame", "top", 3), scalePct: 150 };
    assert.deepEqual(sizeOfObject(big), { width: 105, height: 128 });
  });

  test("a scaled board object spends its scaled width", () => {
    const big = { ...object(1, "skull", "board"), scalePct: 200 };
    assert.equal(shelfItemsUsedPx(SPINES, [big]), 276 + SPINE_GAP_PX + 256);
  });

  test("depthPlan charges the moving object's scaled width for the board", () => {
    // At 100% a skull fits 140 free px (128+gap); at 200% it needs 267.
    const roomPx = SPINES_USED + 140;
    const fits = depthPlan({
      objects: [],
      moving: object(1, "skull", "board"),
      anchorBookId: 3,
      roomPx,
      bookWidths: SPINES,
    });
    assert.ok(fits.options.includes("board"));
    const big = { ...object(1, "skull", "board"), scalePct: 200 };
    const tooBig = depthPlan({
      objects: [],
      moving: big,
      anchorBookId: 3,
      roomPx,
      bookWidths: SPINES,
    });
    assert.ok(!tooBig.options.includes("board"), "200% skull needs 267px, has 140");
    assert.ok(tooBig.withheld?.includes("267 px"));
  });

  test("a bumped occupant is charged at its scaled width", () => {
    const roomPx = SPINES_USED + 140;
    const occupant = { ...object(9, "skull", "front", 3), scalePct: 200 };
    const plan = depthPlan({
      objects: [occupant],
      moving: object(1, "candle", "board"),
      anchorBookId: 3,
      roomPx,
      bookWidths: SPINES,
    });
    assert.ok(!plan.options.includes("front"), "bumping a 200% skull needs 267px");
    assert.ok(plan.withheld?.includes("267 px"), plan.withheld ?? "no withheld");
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

  test("a bump refusal names the occupant's width, not the candidate's", () => {
    // A photo (70 + seam = 81 px) over a front candle (28 + seam = 39 px)
    // on a board with 10 px free: BOTH the board lane and the front bump
    // fail, and the sentence must be the candle's, never the photo's 81 px.
    const occupant = object(9, "candle", "front", 2);
    const used = shelfItemsUsedPx(SPINES, []);
    const plan = depthPlan({
      objects: [occupant],
      moving: object(1, "photo", "front", 2),
      anchorBookId: 2,
      roomPx: used + 10,
      bookWidths: SPINES,
    });
    assert.ok(!plan.options.includes("front"), "the bump does not fit");
    assert.ok(!plan.options.includes("board"), "the board does not fit either");
    assert.ok(plan.options.includes("behind"), "behind is free");
    assert.ok(
      plan.withheld?.includes("push the candle"),
      plan.withheld ?? "no reason",
    );
    assert.ok(
      plan.withheld?.includes(`${28 + SPINE_GAP_PX} px`),
      plan.withheld ?? "no reason",
    );
    assert.ok(
      !plan.withheld?.includes(`${70 + SPINE_GAP_PX} px`),
      "the candidate's 81 px is not what the bump needs",
    );
  });

  test("a full board with nothing bumped still offers front, in whole px", () => {
    // A measured strip width is fractional (31.727… px free on the owner's
    // shelf): the board refusal rounds, and front — which spends no board
    // width and bumps nobody — is simply offered.
    const used = shelfItemsUsedPx(SPINES, []);
    const plan = depthPlan({
      objects: [],
      moving: object(1, "photo", "front", 2),
      anchorBookId: 2,
      roomPx: used + 31.727294921875,
      bookWidths: SPINES,
    });
    assert.ok(plan.options.includes("front"));
    assert.ok(plan.options.includes("behind"));
    assert.ok(!plan.options.includes("board"));
    assert.equal(
      plan.withheld,
      `The board needs ${70 + SPINE_GAP_PX} px and has 32 px free.`,
    );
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
  test("an object never hangs past the drawn case interior", () => {
    // Interior margin inside the strip is 19 px a side (26 px back panel
    // inset less the strip's 7 px inset): the box's left edge may sit left
    // of the anchor, but never before x=19, nor past 352-19-width.
    assert.equal(clampObjectX(-40, 50, 100, 352), -40);
    assert.equal(clampObjectX(-140, 50, 100, 352), -81);
    assert.equal(clampObjectX(400, 50, 100, 352), 183);
    assert.equal(clampObjectX(20, 50, 100, 352), 20);
    // The owl (64 px) at the right edge and the clock (84 px) at the left
    // edge keep their whole boxes inside the interior.
    assert.equal(clampObjectLeftPx(400, 64, 352), 352 - 19 - 64);
    assert.equal(clampObjectLeftPx(-30, 84, 352), 19);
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

describe("board neighbour pinning", () => {
  // Interior 6..346; a clock (84) beside a book at 100..128 and a plant
  // painted at 139..211 (the owner's car-over-clock row, abstracted).
  const bounds = { minLeft: 6, maxRight: 346 };
  const obstacles = [
    { left: 100, right: 128 },
    { left: 139, right: 211 },
  ];

  test("feasible ranges are the complement of the obstacles, expanded by the box width", () => {
    assert.deepEqual(boardLeftRanges(obstacles, 84, bounds), [
      { min: 6, max: 16 },
      { min: 211, max: 262 },
    ]);
    // Overlapping obstacles (a legacy stored pair) merge first.
    assert.deepEqual(
      boardLeftRanges(
        [
          { left: 100, right: 180 },
          { left: 150, right: 211 },
        ],
        84,
        bounds,
      ),
      [
        { min: 6, max: 16 },
        { min: 211, max: 262 },
      ],
    );
    // A gap narrower than the box yields no range there.
    assert.deepEqual(
      boardLeftRanges([{ left: 0, right: 340 }], 84, bounds),
      [],
    );
  });

  test("a finger pushing into a neighbour stops the box at that edge, and reversing brings it straight back", () => {
    // Approaching the plant from the right: prev stands in the right
    // range, desired deep inside the plant still pins at its edge.
    assert.equal(pinBoardLeftPx(150, 220, 84, obstacles, bounds), 211);
    // Reversing out: the desired left is reachable again, no snap-back.
    assert.equal(pinBoardLeftPx(215, 211, 84, obstacles, bounds), 215);
    // Approaching from the left pins at the plant's left edge minus width.
    assert.equal(pinBoardLeftPx(120, 10, 84, obstacles, bounds), 16);
  });

  test("a previous box already intersecting an obstacle exits to the nearest range, ties to the right", () => {
    // Centred on the plant (left 139+42-42=139): both ranges are
    // equally far in left-edge terms only when centred on the gap;
    // a box centred on the plant exits right (the later piece's side).
    assert.equal(pinBoardLeftPx(139, 139, 84, obstacles, bounds), 211);
    // Nearer the left range, it exits left.
    assert.equal(pinBoardLeftPx(90, 90, 84, obstacles, bounds), 16);
  });

  test("with no feasible range the interior clamp stands", () => {
    assert.equal(
      pinBoardLeftPx(200, 200, 84, [{ left: 0, right: 340 }], bounds),
      200,
    );
    assert.equal(
      pinBoardLeftPx(999, 999, 84, [{ left: 0, right: 340 }], bounds),
      262,
    );
  });
});

