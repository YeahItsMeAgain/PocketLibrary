/**
 * The shared Spine layout policy, tested through its interface.
 *
 * These cases exist because the shelf's Art face is not free to look like the
 * other faces: a medium title is grown to the shelf rhythm rather than left as
 * a short centred block, and that rule was twice fixed by hand in `Shelf.tsx`
 * before the policy was shared. A table here pins it at the seam, where both
 * faces read it.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  SPINE_H,
  SPINE_W,
  TITLE,
  planTitle,
  type TypeMeasure,
} from "../../src/library/spine/layout.ts";
import { SPINE_HEIGHT, SPINE_WIDTH } from "../../src/spineSpec.ts";

/** Every glyph is half an em wide, at any size: advance(text) in em. */
const measure: TypeMeasure = {
  advance: (text: string) => text.length * 0.5,
};

/** The run a plan actually paints, px: glyphs plus tracking. */
function paintedRun(
  plan: { size: number; tracking: number },
  chars: number,
): number {
  return plan.size * measure.advance("x".repeat(chars)) + plan.tracking * chars * plan.size;
}

describe("planTitle", () => {
  // run 100, full box 120: maxSize is the shared cap, not the width formula.
  const box = { run: 100, boxRun: 120, width: 40 };

  test("the cap constants are the shared ones", () => {
    assert.equal(TITLE.maxSize, 11.8);
    assert.equal(TITLE.minFill, 0.8);
    assert.equal(TITLE.maxTracking, 0.12);
    // The spine size has one home: spineSpec.
    assert.equal(SPINE_W, SPINE_WIDTH);
    assert.equal(SPINE_H, SPINE_HEIGHT);
  });

  test("Art grows a medium title to the shelf rhythm", () => {
    // 11 chars at 0.5em = 64.9px against a 100px run: too short to fill at the
    // tracking cap, too long to be called short.
    const title = "x".repeat(11);
    const plan = planTitle(title, { ...box, fillRun: true }, measure);
    assert.equal(plan.short, false);
    assert.ok(
      plan.size > TITLE.maxSize,
      `expected the glyphs to grow past ${TITLE.maxSize}, got ${plan.size}`,
    );
    assert.equal(plan.tracking, TITLE.maxTracking);
  });

  test("without fillRun the same title is short and keeps its glyphs together", () => {
    const title = "x".repeat(11);
    const plan = planTitle(title, box, measure);
    assert.equal(plan.short, true);
    assert.equal(plan.size, TITLE.maxSize);
    assert.equal(plan.tracking, TITLE.shortTracking);
  });

  test("a grown run reaches the 0.8 shelf rhythm", () => {
    const title = "x".repeat(12);
    const plan = planTitle(title, { ...box, fillRun: true }, measure);
    const minRun = (box.boxRun ?? box.run) * TITLE.minFill + 1;
    assert.ok(
      paintedRun(plan, title.length) >= minRun - 1,
      `painted ${paintedRun(plan, title.length)}, wanted about ${minRun}`,
    );
  });

  test("a genuinely short title stays short even with fillRun", () => {
    // 6 chars = 35.4px, under the 36% short threshold of the 120px box.
    const plan = planTitle("x".repeat(6), { ...box, fillRun: true }, measure);
    assert.equal(plan.short, true);
    assert.equal(plan.tracking, TITLE.shortTracking);
  });

  test("a long title still splits into two balanced columns", () => {
    const plan = planTitle(
      "the long and winding road to somewhere else",
      { ...box, fillRun: true },
      measure,
    );
    assert.ok(plan.columns, "expected two columns");
    assert.equal(plan.columns.length, 2);
    assert.ok(plan.columns[0].text.trim().length > 0);
  });
});
