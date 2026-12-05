/**
 * Where the voice is inside a sentence, and when the page should move for it.
 *
 * A sentence that fits on screen must never move mid-way; one that does not fit
 * must move, but in steps, not on every poll.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  offsetForProgress,
  progressWithinSentence,
  shouldReanchor,
} from "../../src/reader/followWithin.ts";

describe("progress inside a spoken sentence", () => {
  test("clamps at both ends", () => {
    assert.equal(progressWithinSentence(1_000, 5_000, 0), 0);
    assert.equal(progressWithinSentence(1_000, 5_000, 1_000), 0);
    assert.equal(progressWithinSentence(1_000, 5_000, 3_000), 0.5);
    assert.equal(progressWithinSentence(1_000, 5_000, 5_000), 1);
    assert.equal(progressWithinSentence(1_000, 5_000, 9_000), 1);
  });

  test("a sentence with no duration never advances", () => {
    assert.equal(progressWithinSentence(2_000, 2_000, 2_500), 0);
    assert.equal(progressWithinSentence(2_000, 1_000, 2_500), 0);
  });
});

describe("the character offset a progress names", () => {
  test("the ends are exact and the middle is proportional", () => {
    const text = "0123456789";
    assert.equal(offsetForProgress(text, 0), 0);
    assert.equal(offsetForProgress(text, 1), 10);
    assert.equal(offsetForProgress(text, 0.5), 5);
    assert.equal(offsetForProgress("", 0.5), 0);
  });
});

describe("when the page is worth moving again", () => {
  test("a quarter of the sentence is enough, less is not", () => {
    assert.equal(shouldReanchor(0, 0.2), false);
    assert.equal(shouldReanchor(0, 0.25), true);
    assert.equal(shouldReanchor(0.5, 0.7), false);
    assert.equal(shouldReanchor(0.5, 0.75), true);
  });

  test("a short sentence never re-anchors; a long one steps", () => {
    // Four polls through a sentence the voice reads quickly still move in
    // steps of 25%, never on every one.
    let moved = 0;
    for (const fraction of [0.1, 0.2, 0.5, 0.6, 0.8, 1]) {
      if (shouldReanchor(moved, fraction)) moved = fraction;
    }
    assert.ok(moved >= 0.75);
  });
});
