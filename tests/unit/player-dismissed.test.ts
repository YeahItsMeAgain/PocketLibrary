import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  DISMISSED_LIMIT,
  parseDismissed,
  serializeDismissed,
  withDismissed,
  withoutDismissed,
} from "../../src/player/dismissed.ts";

describe("put-away players", () => {
  test("a stored list round-trips", () => {
    const ids = [4, 9, 21];
    assert.deepEqual(parseDismissed(serializeDismissed(ids)), ids);
  });

  test("a corrupt or foreign value costs the decisions, not the room", () => {
    assert.deepEqual(parseDismissed(null), []);
    assert.deepEqual(parseDismissed(""), []);
    assert.deepEqual(parseDismissed("{not json"), []);
    assert.deepEqual(parseDismissed('"4"'), []);
    assert.deepEqual(parseDismissed('{"4":true}'), []);
  });

  test("only positive integers survive, once each", () => {
    assert.deepEqual(parseDismissed('[4,"9",0,-2,4.5,4,21]'), [4, 21]);
  });

  test("the newest decision is last, and the list is bounded", () => {
    assert.deepEqual(withDismissed([4, 9], 4), [9, 4]);
    assert.deepEqual(withoutDismissed([4, 9, 21], 9), [4, 21]);
    const many = Array.from({ length: DISMISSED_LIMIT + 5 }, (_, i) => i + 1);
    const kept = withDismissed(many, 999);
    assert.equal(kept.length, DISMISSED_LIMIT);
    assert.equal(kept.at(-1), 999);
    assert.ok(!kept.includes(1));
  });

  test("a stored list longer than the limit is cut to the newest", () => {
    const many = Array.from({ length: DISMISSED_LIMIT + 3 }, (_, i) => i + 1);
    const kept = parseDismissed(JSON.stringify(many));
    assert.equal(kept.length, DISMISSED_LIMIT);
    assert.equal(kept.at(-1), many.at(-1));
  });
});
