/**
 * Foot placement policy, tested through its interface.
 *
 * The clamp is the feature: on the shipped packed row a middle book has about
 * a pixel of seam, and the honest answer to a longer drag is a refusal with
 * the numbers, not a squeezed book. Every case pins a rule the reader can see.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  FOOT_SEPARATION,
  clampFootOffset,
  settleFootOffsets,
  type FootBook,
  type FootSlot,
} from "../../src/library/footPlacement.ts";

const SHELF = { left: 0, right: 350 };

function book(left: number, right: number, leaning = false): FootBook {
  return { span: { left, right }, leaning };
}

describe("clampFootOffset", () => {
  test("a book with room on both sides can move either way", () => {
    // 100..130 sits between 40..100 and 130..160; the 1px gaps leave 30px of
    // seam each side once the separation is counted.
    const result = clampFootOffset(
      book(100, 130),
      { left: { left: 40, right: 100 }, right: { left: 160, right: 200 } },
      SHELF,
      12,
    );
    assert.equal(result.offset, 12);
    assert.equal(result.refusal, null);
    assert.ok(result.hi >= 12, "the granted side reports its room");
    assert.ok(result.lo <= 0);
  });

  test("a request past the right neighbour is clamped and refused with numbers", () => {
    const result = clampFootOffset(
      book(100, 130),
      { left: { left: 40, right: 100 }, right: { left: 132, right: 160 } },
      SHELF,
      20,
    );
    // 132 - 1 - 130 = 1 px of seam.
    assert.equal(result.hi, 1);
    assert.equal(result.offset, 1);
    assert.match(result.refusal ?? "", /Need 19 px/);
    assert.match(result.refusal ?? "", /1 px of seam/);
    assert.match(result.refusal ?? "", /Move a book or widen a gap/);
  });

  test("a request past the left neighbour is clamped and refused", () => {
    const result = clampFootOffset(
      book(100, 130),
      { left: { left: 70, right: 98.5 }, right: { left: 140, right: 170 } },
      SHELF,
      -25,
    );
    // 98.5 + 1 - 100 = -0.5: 0.5 px to the left.
    assert.equal(result.lo, -0.5);
    assert.equal(result.offset, -0.5);
    assert.match(result.refusal ?? "", /Need 24\.5 px/);
    assert.match(result.refusal ?? "", /0\.5 px of seam/);
  });

  test("the first book is bounded by the shelf, not by a missing neighbour", () => {
    const atEdge = clampFootOffset(
      book(0, 30),
      { right: { left: 60, right: 90 } },
      SHELF,
      -14,
    );
    assert.equal(atEdge.lo, 0);
    assert.equal(atEdge.offset, 0);
    assert.match(atEdge.refusal ?? "", /Need 14 px/);

    const withSlack = clampFootOffset(
      book(6, 36),
      { right: { left: 60, right: 90 } },
      SHELF,
      -5,
    );
    assert.equal(withSlack.offset, -5);
    assert.equal(withSlack.refusal, null);
  });

  test("the last book is bounded by the far shelf edge", () => {
    const result = clampFootOffset(
      book(320, 350),
      { left: { left: 280, right: 310 } },
      SHELF,
      14,
    );
    assert.equal(result.hi, 0);
    assert.equal(result.offset, 0);
    const inner = clampFootOffset(
      book(300, 330),
      { left: { left: 280, right: 290 } },
      SHELF,
      5,
    );
    assert.equal(inner.offset, 5);
    assert.equal(inner.refusal, null);
  });

  test("a very wide neighbour leaves no rightward seam at all", () => {
    // A neighbour wider than the shelf that paints right up to the book.
    const result = clampFootOffset(
      book(100, 130),
      { left: { left: -40, right: 99.8 }, right: { left: 130.4, right: 400 } },
      SHELF,
      30,
    );
    assert.equal(result.hi, 0);
    assert.equal(result.offset, 0);
    assert.ok((result.refusal ?? "").length > 0);
  });

  test("a very narrow shelf admits no travel", () => {
    const narrow = { left: 0, right: 30 };
    const result = clampFootOffset(book(0, 30), {}, narrow, 6);
    assert.equal(result.hi, 0);
    assert.equal(result.lo, 0);
    assert.equal(result.offset, 0);
    assert.match(result.refusal ?? "", /Need 6 px/);
  });

  test("a leaning book spends its seam on the lean and is not nudged", () => {
    const result = clampFootOffset(
      book(100, 130, true),
      { right: { left: 200, right: 230 } },
      SHELF,
      10,
    );
    assert.equal(result.offset, 0);
    assert.equal(result.lo, 0);
    assert.equal(result.hi, 0);
    assert.match(result.refusal ?? "", /leaning/);
  });

  test("a zero request is always legal and never refused", () => {
    const result = clampFootOffset(
      book(100, 130),
      { left: { left: 40, right: 130 }, right: { left: 130, right: 200 } },
      SHELF,
      0,
    );
    assert.equal(result.offset, 0);
    assert.equal(result.refusal, null);
  });

  test("the granted offset never paints the book across a neighbour or the case", () => {
    // A sweep of requests, including absurd ones, on a row with a sliver of seam.
    const neighbours = {
      left: { left: -20, right: 98.5 },
      right: { left: 131.5, right: 190 },
    };
    for (const requested of [-500, -20, -1, 0, 1, 20, 500]) {
      const result = clampFootOffset(book(100, 130), neighbours, SHELF, requested);
      const left = 100 + result.offset;
      const right = 130 + result.offset;
      assert.ok(
        left >= neighbours.left.right + FOOT_SEPARATION - 0.001,
        `request ${requested} crosses the left neighbour at ${left}`,
      );
      assert.ok(
        right <= neighbours.right.left - FOOT_SEPARATION + 0.001,
        `request ${requested} crosses the right neighbour at ${right}`,
      );
      assert.ok(result.offset >= result.lo && result.offset <= result.hi);
    }
  });
});

describe("settleFootOffsets", () => {
  function slot(
    id: number,
    left: number,
    right: number,
    leaning = false,
  ): FootSlot {
    return { id, left, right, leaning };
  }

  test("a stored offset that fits is kept exactly", () => {
    // 10px seams either side of the middle book: a 2px nudge fits untouched.
    const row = [slot(1, 0, 30), slot(2, 40, 70), slot(3, 80, 110)];
    const out = settleFootOffsets(row, SHELF, new Map([[2, 2]]));
    assert.equal(out.get(2), 2);
    assert.equal(out.get(1), 0);
  });

  test("a nudge wider than the seam is settled, not kept", () => {
    // The shipped 1px gap cannot hold a 2px nudge; the row stays legal.
    const row = [slot(1, 0, 30), slot(2, 31, 61), slot(3, 62, 92)];
    const out = settleFootOffsets(row, SHELF, new Map([[2, 2]]));
    assert.ok((out.get(2) ?? 0) < 2);
    const right = 61 + (out.get(2) ?? 0);
    const nextLeft = 62 + (out.get(3) ?? 0);
    assert.ok(nextLeft - right >= FOOT_SEPARATION - 0.01);
  });

  test("two books that each fit alone are trimmed apart when they meet", () => {
    // Book 1 wants +5 and book 2 wants -5; their 1px gap cannot hold that.
    const row = [slot(1, 0, 30), slot(2, 31, 61), slot(3, 62, 92)];
    const out = settleFootOffsets(
      row,
      SHELF,
      new Map([
        [1, 5],
        [2, -5],
      ]),
    );
    const left = 30 + (out.get(1) ?? 0);
    const right = 31 + (out.get(2) ?? 0);
    assert.ok(right - left >= FOOT_SEPARATION - 0.001, "the pair stays apart");
  });

  test("settling keeps a pose that fits, and blocks one that does not", () => {
    const row = [slot(1, 0, 30), slot(2, 31, 61), slot(3, 62, 92)];
    // A wider seam: book 1 has 9px before its untouched neighbour at 1px gap.
    const withRoom = [slot(1, 0, 30), slot(2, 40, 70), slot(3, 80, 110)];
    const kept = settleFootOffsets(withRoom, SHELF, new Map([[1, 5]]));
    assert.equal(kept.get(1), 5);
    assert.equal(kept.get(2), 0, "the untouched neighbour stays put");
    assert.equal(kept.get(3), 0);

    // The packed 1px gap cannot hold a 40px push, so the row shrinks it.
    const out = settleFootOffsets(row, SHELF, new Map([[1, 40]]));
    assert.equal(out.get(2), 0);
    assert.equal(out.get(3), 0);
    assert.ok((out.get(1) ?? 0) < 40);
    assert.ok((out.get(1) ?? 0) <= 0.01, "the 1px gap is already spent");
  });

  test("a stale stored offset cannot push a book off the shelf", () => {
    // Both books sit clear of the edges, so each direction is legal on its own.
    const row = [slot(1, 20, 50), slot(2, 51, 81)];
    const out = settleFootOffsets(row, SHELF, new Map([[1, -14], [2, 400]]));
    assert.ok(20 + (out.get(1) ?? 0) >= SHELF.left - 0.001);
    assert.ok(81 + (out.get(2) ?? 0) <= SHELF.right + 0.001);
    // The direction each book asked for survives the shared scale.
    assert.ok((out.get(1) ?? 0) < 0);
    assert.ok((out.get(2) ?? 0) > 0);
    assert.ok((out.get(2) ?? 0) <= 400);
  });

  test("leaning books keep a zero offset while their neighbours still settle", () => {
    const row = [slot(1, 0, 30), slot(2, 31, 61, true), slot(3, 62, 92)];
    const out = settleFootOffsets(
      row,
      SHELF,
      new Map([
        [1, 2],
        [2, 9],
        [3, -2],
      ]),
    );
    assert.equal(out.get(2), 0);
    // The lean is pinned, so neither neighbour may close the 1px seam around
    // it, however much each asked for; the row stays legal instead.
    assert.ok((out.get(1) ?? 0) <= 0.1, "pinned by the leaning neighbour");
    assert.ok((out.get(3) ?? 0) >= -0.1, "pinned by the leaning neighbour");
  });

  test("a settled row is legal against every neighbour and the shelf", () => {
    const row = [
      slot(1, 0, 30),
      slot(2, 31, 61),
      slot(3, 62, 92),
      slot(4, 93, 120),
    ];
    // Deterministic pseudo-random requests, including wild ones.
    let seed = 7;
    const next = () => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return (seed / 2147483648) * 200 - 100;
    };
    const requested = new Map(row.map((item) => [item.id, next()]));
    const out = settleFootOffsets(row, SHELF, requested);
    row.forEach((item, index) => {
      const left = item.left + (out.get(item.id) ?? 0);
      const right = item.right + (out.get(item.id) ?? 0);
      assert.ok(left >= SHELF.left - 0.001, `${item.id} stays on the shelf`);
      assert.ok(right <= SHELF.right + 0.001, `${item.id} stays inside`);
      const after = row[index + 1];
      if (after) {
        const nextLeft = after.left + (out.get(after.id) ?? 0);
        assert.ok(
          nextLeft - right >= FOOT_SEPARATION - 0.01,
          `${item.id} does not cross ${after.id}`,
        );
      }
    });
  });
});
