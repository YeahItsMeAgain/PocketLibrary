/**
 * Who owns the reading page while Follow moves it.
 *
 * The original code had one boolean and one timer that the two movers (the
 * sentence jump and the within-sentence re-anchor) both cleared, so one could
 * cancel the other's guard and a scroll of ours was read as the listener taking
 * the page back — Follow switched itself off. The deadline below is the fix; the
 * within-sentence path taking it *without extending it* was the same bug on one
 * path, which is the third case here.
 *
 * These call the real functions in `src/reader/pageOwnership.ts`.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  PAGE_HOLD_MS,
  holdPage,
  releasePage,
} from "../../src/reader/pageOwnership.ts";

describe("holding the page while Follow moves it", () => {
  test("a second hold extends the first, never shortens it", () => {
    const first = holdPage(1_000, { ours: false, until: 0 }, 600);
    assert.equal(first.until, 1_600);
    const second = holdPage(1_200, first, 600);
    assert.equal(second.until, 1_800);
    // The first timer firing at 1600 must not release the page.
    assert.equal(releasePage(1_600, second).ours, true);
    assert.equal(releasePage(1_800, second).ours, false);
  });

  test("a shorter later hold cannot pull the deadline backwards", () => {
    const held = holdPage(1_000, { ours: false, until: 0 }, 2_000);
    const shorter = holdPage(1_500, held, 100);
    assert.equal(shorter.until, 3_000);
    assert.equal(releasePage(2_900, shorter).ours, true);
  });

  test("a move that has only just begun still holds for one guard", () => {
    // The within-sentence path's `begin` reports no duration. Setting the flag
    // without extending the deadline let an earlier hold expire while its own
    // scroll was still arriving, so the page must be held for one guard anyway.
    const begun = holdPage(1_000, { ours: false, until: 0 }, 0);
    assert.equal(begun.until, 1_000 + PAGE_HOLD_MS);
    assert.equal(begun.ours, true);
  });

  test("overlapping moves leave no gap for a takeover", () => {
    // The shape of the original log: a jump, then a re-anchor 400 ms later. A
    // scroll from either can land anywhere inside the extended span.
    let page = holdPage(1_000, { ours: false, until: 0 }, 600); // until 1600
    page = holdPage(1_400, page, 600); // until 2000
    for (const at of [1_100, 1_400, 1_700, 1_950]) {
      assert.equal(releasePage(at, page).ours, true, `a scroll at ${at} ms is ours`);
    }
    assert.equal(releasePage(2_000, page).ours, false);
  });

  test("a release after the deadline is a release", () => {
    const held = holdPage(1_000, { ours: false, until: 0 }, 600);
    assert.equal(releasePage(1_600, held).ours, false);
    assert.equal(releasePage(9_000, held).ours, false);
  });
});
