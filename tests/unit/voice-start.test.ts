/**
 * Where a listen-only Book opens: the voice's live place when the player has
 * one, and the saved millisecond when it does not.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { voiceAnchorMs } from "../../src/reader/voiceAnchor.ts";

describe("voiceAnchorMs", () => {
  test("a live playing position wins", () => {
    assert.equal(voiceAnchorMs(5_000, 60_000), 5_000);
  });

  test("no live player falls back to the saved millisecond", () => {
    assert.equal(voiceAnchorMs(null, 60_000), 60_000);
  });

  test("a buffering zero is not a place when a listen was saved", () => {
    assert.equal(voiceAnchorMs(0, 60_000), 60_000);
  });

  test("a live zero with nothing saved is the real beginning", () => {
    assert.equal(voiceAnchorMs(0, null), 0);
    assert.equal(voiceAnchorMs(null, null), null);
  });
});
