/**
 * A reader-set per-book lean, tested through its pure interface.
 *
 * The reader owns the angle; the row only clamps. Every rule the reader can
 * see is pinned here without a browser: the whole row shrinks by one common
 * factor, two adjacent books may lean toward each other (they share one gap),
 * the layout box never grows, and a refusal carries the px that were short.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  MAX_LEAN_DEGREES,
  clampPoses,
  leanFootOut,
  planLeans,
  type SpineBox,
} from "../../src/library/spine/dressing.ts";

function box(id: number, height: number, width = 30): SpineBox {
  return { id, height, width };
}

function footOuts(row: ReadonlyMap<number, number>, heights: Map<number, number>) {
  return [...row].map(([id, degrees]) =>
    leanFootOut(heights.get(id) ?? 0, Math.abs(degrees)),
  );
}

describe("clampPoses", () => {
  test("a reader-set angle is applied whole when the row can afford it", () => {
    const room = clampPoses(
      [box(1, 200), box(2, 200)],
      400,
      1,
      new Map([[1, 6]]),
    );
    // 2 * 30 + 1px gap = 61px of row; 2px of fit margin is never reserved.
    assert.equal(room.freePx, 400 - 61 - 2);
    // ceil(200 * sin 6deg) = 21px.
    assert.equal(room.needPx, 21);
    assert.equal(room.scale, 1);
    assert.equal(room.row.get(1), 6);
  });

  test("the signed angle keeps its direction, positive tipping right", () => {
    const room = clampPoses(
      [box(1, 200), box(2, 200)],
      400,
      1,
      new Map([
        [1, 5],
        [2, -7],
      ]),
    );
    assert.equal(room.row.get(1), 5);
    assert.equal(room.row.get(2), -7);
  });

  test("two adjacent books leaning toward each other are legal and cost two wedges", () => {
    // An inward pair both throws its head into the one shared gap, so the pair
    // costs 2 * footOut — room, not a refusal.
    const room = clampPoses(
      [box(1, 200), box(2, 200)],
      400,
      1,
      new Map([
        [1, 6],
        [2, -6],
      ]),
    );
    assert.equal(room.row.get(1), 6);
    assert.equal(room.row.get(2), -6);
    assert.equal(room.needPx, 42);
    assert.equal(room.scale, 1);
  });

  test("the whole row shrinks by one common factor, never per book", () => {
    const boxes = [box(1, 200), box(2, 200), box(3, 200), box(4, 200)];
    const heights = new Map(boxes.map((item) => [item.id, item.height]));
    // 4 * 30 + 3px of gap = 123px; 160px leaves 37px for leans, and four
    // ten-degree wedges on 200px spines need 4 * 35px.
    const asked = new Map([
      [1, 10],
      [2, -10],
      [3, 10],
      [4, -10],
    ]);
    const room = clampPoses(boxes, 160, 1, asked);

    assert.ok(room.scale > 0 && room.scale < 1, "the row had to shrink");
    const ratios = [...room.row.values()].map(
      (degrees) => Math.abs(degrees) / 10,
    );
    for (const ratio of ratios) {
      assert.ok(
        Math.abs(ratio - ratios[0]) < 1e-9,
        "every lean shrinks by the same factor",
      );
    }
    const reserved = footOuts(room.row, heights).reduce(
      (sum, value) => sum + value,
      0,
    );
    assert.ok(
      123 + reserved <= 160,
      `the clamped row fits (used ${123 + reserved} of 160px)`,
    );
    assert.ok(
      [...room.row.values()].some((degrees) => Math.abs(degrees) >= 0.5),
      "a row with room still shows a lean",
    );
  });

  test("a lean below half a degree folds to upright rather than reserving a sliver", () => {
    // 2 * 30 + 1 = 61px; 64px leaves 1px of fit budget for a wedge.
    const room = clampPoses(
      [box(1, 200), box(2, 200)],
      63,
      1,
      new Map([[1, 8]]),
    );
    assert.equal(room.row.get(1), 0);
    assert.equal(room.needPx, 28);
    assert.ok(room.freePx < 28, "the refusal has the numbers behind it");
  });

  test("a request beyond the fixed maximum is never planned wider", () => {
    const room = clampPoses(
      [box(1, 200), box(2, 200)],
      400,
      1,
      new Map([[1, 90]]),
    );
    assert.equal(room.row.get(1), MAX_LEAN_DEGREES);
  });

  test("a row that does not fit upright reserves nothing", () => {
    const room = clampPoses(
      [box(1, 200, 40), box(2, 200, 40)],
      70,
      1,
      new Map([[1, 8]]),
    );
    assert.equal(room.freePx, 0);
    assert.equal(room.row.get(1), 0);
  });
});

describe("planLeans with reader poses", () => {
  const EMPTY = new Map<number, number>();

  test("an unposed row scatters exactly as it does today", () => {
    const boxes = [box(1, 200), box(2, 300), box(3, 250)];
    assert.deepEqual(
      [...planLeans(boxes, 400, 1, EMPTY)],
      [...planLeans(boxes, 400, 1)],
    );
  });

  test("a reader pose overrides the id-derived scatter for that book", () => {
    // Unposed, book 1 would lean right at 6 degrees; the reader asks for left 4.
    const poses = new Map([[1, -4]]);
    const plan = planLeans([box(1, 200), box(2, 300)], 400, 1, poses);
    const lean = plan.get(1);
    assert.ok(lean);
    assert.equal(lean.direction, -1);
    assert.equal(lean.degrees, 4);
    assert.equal(lean.footOut, leanFootOut(200, 4));
  });

  test("a posed book is not also given a scatter lean", () => {
    const plan = planLeans(
      [box(1, 300), box(2, 200), box(3, 300)],
      400,
      1,
      new Map([[2, 3]]),
    );
    assert.equal(plan.get(2)?.degrees, 3);
  });

  test("scatter fills only the room the poses leave", () => {
    // Six 200px books in a roomy row: with no poses the row scatters, with a
    // ten-degree pose on book 2 the scatter plan must not double-book its room.
    const boxes = [
      box(1, 200),
      box(2, 210),
      box(3, 200),
      box(4, 210),
      box(5, 200),
      box(6, 210),
    ];
    const posed = planLeans(boxes, 260, 1, new Map([[2, 10]]));
    const reserved = [...posed.values()].reduce(
      (sum, lean) => sum + lean.footOut,
      0,
    );
    const upright = boxes.length * 30 + (boxes.length - 1);
    assert.ok(upright + reserved <= 260 - 2, "the whole row still fits");
  });

  test("two adjacent poses leaning toward each other both apply on a roomy row", () => {
    const plan = planLeans(
      [box(1, 200), box(2, 200)],
      400,
      1,
      new Map([
        [1, 6],
        [2, -6],
      ]),
    );
    assert.equal(plan.get(1)?.direction, 1);
    assert.equal(plan.get(2)?.direction, -1);
    assert.equal(
      (plan.get(1)?.footOut ?? 0) + (plan.get(2)?.footOut ?? 0),
      42,
      "the shared gap holds both wedges",
    );
  });

  test("a pose the row cannot afford lands upright, with the shortfall measurable", () => {
    // 2 * 30 + 1 = 61px in a 63px row: 0px of lean budget after the fit margin.
    const plan = planLeans(
      [box(1, 200), box(2, 200)],
      63,
      1,
      new Map([[1, 10]]),
    );
    assert.equal(plan.size, 0);
    const room = clampPoses(
      [box(1, 200), box(2, 200)],
      63,
      1,
      new Map([[1, 10]]),
    );
    assert.equal(room.needPx, 35);
    assert.equal(room.freePx, 0);
  });
});
