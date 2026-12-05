/**
 * A highlight is a claim about what is being said *now*.
 *
 * The owner reported the page lighting "I didn't know anything about who Aech
 * was in the real world" while the voice said "It was an unspoken rule among
 * gunters" — seventeen sentences later. Neither the map nor the position was
 * wrong: the voice had left the map's last completed window, Follow stopped,
 * and the sentence painted before the jump was never withdrawn. The old
 * `followStep` only removed a paint when a *newer* one replaced it, so a stop
 * had nothing to trigger a removal.
 *
 * The rule: when no sentence is being spoken from the map, the page claims
 * none.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

/** What the reader's refs hold, so the transitions can be stepped through. */
class PageState {
  cfi: string | null = null;
  painted = false;
}

/** `followStep`'s paint: remember the CFI and claim the page. */
function paint(state: PageState, cfi: string): void {
  state.cfi = cfi;
  state.painted = true;
}

/** `clearFollowPaint`: withdraw the highlight, forget the claim, keep the CFI. */
function withdraw(state: PageState): boolean {
  if (!state.painted) return false;
  state.painted = false;
  return true;
}

/**
 * One turn of the reader's effect: `spoken` is null when the voice is not
 * inside a mapped sentence.
 */
function step(state: PageState, spoken: string | null): void {
  if (!spoken) {
    withdraw(state);
    return;
  }
  paint(state, spoken);
}

describe("the page's claim about what is being spoken", () => {
  test("a stop withdraws the highlight, so no sentence is left lit", () => {
    const state = new PageState();
    step(state, "cfi-one");
    assert.equal(state.painted, true);
    // The voice leaves the map.
    step(state, null);
    assert.equal(state.painted, false, "a stop must clear the page");
  });

  test("a stop with nothing painted does not touch the view", () => {
    const state = new PageState();
    assert.equal(withdraw(state), false);
  });

  test("the withdrawn CFI must not be forgotten as the next search's anchor", () => {
    // The anchor is where the *voice* was, not what the page shows. Forgetting
    // it on a stop makes the next sentence search start from the page instead.
    const state = new PageState();
    step(state, "cfi-one");
    const anchor = state.cfi;
    step(state, null);
    assert.equal(state.painted, false);
    assert.equal(state.cfi, anchor);
  });

  test("a sentence after a stop paints again, replacing nothing", () => {
    const state = new PageState();
    step(state, "cfi-one");
    step(state, null);
    step(state, "cfi-two");
    assert.equal(state.painted, true);
    assert.equal(state.cfi, "cfi-two");
  });

  test("the owner's case: the paint is never a different sentence from the voice", () => {
    // Text 1004 is what was lit; the voice had moved on to 1021. With the
    // rule, the page is unlit rather than lying about 1004.
    const state = new PageState();
    step(state, "text-1004");
    const spoken = null; // the voice is past the map
    step(state, spoken);
    assert.equal(state.painted, false);
  });
});

describe("a release that holds Follow back", () => {
  test("the shipped build has it off, and no test hook turns it on", async () => {
    const { followShipped } = await import("../../src/reader/shipped.ts");
    for (const value of [undefined, false]) {
      (globalThis as unknown as { window?: unknown }).window = {
        __POCKETLIBRARY_FOLLOW__: value,
      };
      assert.equal(followShipped(), false, `a ${value} hook must not enable it`);
    }
    // The documented opt-in is the only way, and only a test run sets it.
    (globalThis as unknown as { window: unknown }).window = {
      __POCKETLIBRARY_FOLLOW__: true,
    };
    assert.equal(followShipped(), true);
    delete (globalThis as unknown as { window?: unknown }).window;
  });
});
