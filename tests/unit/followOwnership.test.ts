/**
 * Who owns the page while Follow moves it.
 *
 * Two chases move the page: the jump to a new sentence, and the re-anchor inside
 * a long one. Both mark the page as ours so their own scroll is not read as the
 * reader taking over. A phone log showed Follow switching itself off ("off:
 * scrolled") seconds after being switched on, because the two chases shared one
 * "release" timer and each cleared the other's: the guard could expire while a
 * scroll was still in flight.
 *
 * The rule is a deadline that can only be extended.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

/** The same arithmetic the reader's `holdPageFor` uses. */
class PageOwnership {
  ownedUntil = 0;
  held = false;
  hold(now: number, ms: number): void {
    this.held = true;
    this.ownedUntil = Math.max(this.ownedUntil, now + ms);
  }
  release(now: number): void {
    if (now >= this.ownedUntil) this.held = false;
  }
  get isOurs(): boolean {
    return this.held;
  }
}

describe("page ownership while Follow moves it", () => {
  test("a second hold extends the first, never shortens it", () => {
    const own = new PageOwnership();
    own.hold(1_000, 600); // the sentence jump, until 1600
    own.hold(1_200, 600); // the within-sentence move, until 1800
    assert.equal(own.ownedUntil, 1_800);
    // The first timer firing at 1600 must not release the page.
    own.release(1_600);
    assert.equal(own.isOurs, true);
    own.release(1_800);
    assert.equal(own.isOurs, false);
  });

  test("a later, shorter hold cannot pull the deadline backwards", () => {
    const own = new PageOwnership();
    own.hold(1_000, 2_000); // until 3000
    own.hold(1_500, 100); // until 1600, but the page is already ours to 3000
    assert.equal(own.ownedUntil, 3_000);
    own.release(2_900);
    assert.equal(own.isOurs, true);
  });

  test("overlapping chases leave no gap for a takeover", () => {
    // The log's shape: a jump, then a re-anchor 200 ms later. With one shared
    // timer the first release lands while the second scroll is still arriving.
    const own = new PageOwnership();
    // The jump holds the page to 1600; the re-anchor at 1400 extends it to
    // 2000. A scroll from either one can land anywhere inside that span.
    const arrivals = [1_100, 1_400, 1_700, 1_950];
    own.hold(1_000, 600);
    own.hold(1_400, 600);
    for (const at of arrivals) {
      own.release(at);
      assert.equal(own.isOurs, true, `a scroll at ${at} ms is still ours`);
    }
    // And once the last per-ms guard has expired, a real takeover counts.
    own.release(2_000);
    assert.equal(own.isOurs, false);
  });
});
