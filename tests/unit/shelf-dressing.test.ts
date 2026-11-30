/**
 * The shelf dressing policy, tested through its interface.
 *
 * A lean is a property of the row, not of a book: this module takes the
 * laid-out spines and decides which of them may rest on a taller neighbour.
 * The shelf only applies the returned plan, so every rule the reader can see
 * (support, direction, angle, foot-out, fit) is pinned here.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { planLeans, type SpineBox } from "../../src/library/spine/dressing.ts";

function box(id: number, height: number, width = 30): SpineBox {
  return { id, height, width };
}

/** Most cases use the shelf's ordinary 1px gap; the gap cases pass their own. */
function planRow(
  boxes: readonly SpineBox[],
  availableWidth: number,
  gap = 1,
) {
  return planLeans(boxes, availableWidth, gap);
}

describe("planLeans", () => {
  test("a book leans only onto a neighbour at least 8px taller", () => {
    const exactlyEight = planRow([box(1, 200), box(2, 208)], 400);
    assert.ok(exactlyEight.has(1), "8px taller is enough support");

    const seven = planRow([box(1, 200), box(2, 207)], 400);
    assert.equal(seven.size, 0, "7px taller is not enough support");
  });

  test("a book leans toward the taller neighbour, right on a tie", () => {
    const right = planRow([box(1, 200), box(2, 220)], 400);
    assert.equal(right.get(1)?.direction, 1);
    assert.equal(right.get(2), undefined);

    const left = planRow([box(1, 220), box(2, 200)], 400);
    assert.equal(left.get(2)?.direction, -1);
    assert.equal(left.get(1), undefined);

    // Both neighbours support the middle book equally: it tips right.
    const tie = planRow([box(1, 220), box(2, 200), box(3, 220)], 400);
    assert.equal(tie.get(2)?.direction, 1);
    assert.equal(tie.size, 1);
  });

  test("the angle and foot-out come from the book id and its height", () => {
    // deg = 4 + (id * 7) % 5; foot-out = ceil(height * sin(deg)).
    const expected = [
      [1, 6, 21],
      [2, 8, 28],
      [3, 5, 18],
      [4, 7, 25],
      [5, 4, 14],
    ] as const;
    for (const [id, degrees, footOut] of expected) {
      const plan = planRow([box(id, 200), box(99, 260)], 400);
      const lean = plan.get(id);
      assert.ok(lean, `book ${id} should lean`);
      assert.equal(lean.degrees, degrees, `book ${id} angle`);
      assert.equal(lean.footOut, footOut, `book ${id} foot-out`);
    }
  });

  test("the angle is stable wherever the book sits", () => {
    const first = planRow([box(7, 200), box(99, 260)], 400).get(7);
    const last = planRow([box(98, 260), box(7, 200)], 400).get(7);
    assert.ok(first);
    assert.ok(last);
    assert.equal(first.degrees, last.degrees);
    assert.equal(first.footOut, last.footOut);
  });

  test("one lean per pair, and the holding book never leans", () => {
    // Book 2 both holds book 1 and is taller than book 3, so it could lean
    // right itself. It must not.
    const plan = planRow([box(1, 200), box(2, 300), box(3, 400)], 400);
    assert.equal(plan.get(1)?.direction, 1);
    assert.equal(plan.get(2), undefined);
    assert.equal(plan.get(3), undefined);
    assert.equal(plan.size, 1);
  });

  test("a lean the available width cannot hold is dropped", () => {
    // 2 * 30 + 1 gap = 61px fits upright in 62px, but book 1 needs 21px more.
    const plan = planRow([box(1, 200), box(2, 300)], 62);
    assert.equal(plan.size, 0);
  });

  test("the fit counts the measured gap, not a fixed one", () => {
    // The same two spines fit a lean at a 1px gap, but the wider measured gap
    // pushes the planned row past the width.
    const boxes = [box(1, 200), box(2, 300)];
    const narrowGap = planRow(boxes, 84, 1);
    assert.equal(narrowGap.size, 1, "a 1px gap leaves room for the lean");
    const measuredGap = planRow(boxes, 84, 4);
    assert.equal(measuredGap.size, 0, "a 4px gap drops the same lean");
  });

  test("a lean that fits stays, and the planned row never exceeds the width", () => {
    const boxes = [box(1, 200), box(2, 300), box(3, 250)];
    // 3 * 30 + 2 gaps = 92px. Book 1 needs 21px, book 3 needs 22px.
    // The fit budget is availableWidth - 2: 113px fits in 115px, not in 114.
    assert.equal(planRow(boxes, 114).size, 0);
    const tight = planRow(boxes, 115);
    assert.deepEqual([...tight.keys()], [1], "only the first lean fits");
    const roomy = planRow(boxes, 140);
    assert.deepEqual([...roomy.keys()], [1, 3]);

    for (const [plan, width] of [
      [tight, 115],
      [roomy, 140],
    ] as const) {
      const occupied =
        92 + [...plan.values()].reduce((sum, lean) => sum + lean.footOut, 0);
      assert.ok(occupied <= width, "the planned row stays inside the width");
    }
  });

  test("a row that does not fit upright plans no leans", () => {
    const boxes = [box(1, 200, 40), box(2, 300, 40), box(3, 400, 40)];
    // 3 * 40 + 2 = 122px, more than the 100px shelf.
    assert.equal(planRow(boxes, 100).size, 0);
  });

  test("the same boxes always produce the same plan", () => {
    const boxes = [
      box(4, 211, 28),
      box(2, 236, 29),
      box(3, 213, 31),
      box(1, 201, 30),
      box(5, 199, 33),
    ];
    const first = planRow(boxes, 343);
    const second = planRow(boxes, 343);
    assert.deepEqual([...second.entries()], [...first.entries()]);
  });
});
