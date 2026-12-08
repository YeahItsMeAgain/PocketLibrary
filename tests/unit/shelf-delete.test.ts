/**
 * Deleting a shelf in the mock: the same rules and the same ordinal order as
 * the core.
 *
 * The last shelf stays; anything standing on a shelf blocks its deletion with
 * a typed refusal carrying the counts; a deleted middle shelf closes its gap
 * so ordinals remain contiguous and unique.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Shelf } from "../../src/platform/types.ts";
import {
  shelfDeleteRefusal,
  shelvesAfterDelete,
} from "../../src/platform/mock/shelfDelete.ts";

function shelves(): Shelf[] {
  return [
    { id: 1, ordinal: 0, widthPx: 640 },
    { id: 2, ordinal: 1, widthPx: 500 },
    { id: 3, ordinal: 2, widthPx: 600 },
  ];
}

describe("shelvesAfterDelete", () => {
  test("closes the gap a middle shelf leaves and keeps the order", () => {
    const before = shelves();
    const after = shelvesAfterDelete(before, 2);

    assert.deepEqual(
      after.map((shelf) => shelf.id),
      [1, 3],
    );
    assert.deepEqual(
      after.map((shelf) => shelf.ordinal),
      [0, 1],
    );
    assert.equal(after[1].widthPx, 600, "the later shelf is unchanged");
    assert.deepEqual(
      before.map((shelf) => shelf.ordinal),
      [0, 1, 2],
      "the input is not mutated",
    );
  });

  test("deleting the last shelf leaves the earlier ordinals alone", () => {
    const after = shelvesAfterDelete(shelves(), 3);
    assert.deepEqual(
      after.map((shelf) => shelf.ordinal),
      [0, 1],
    );
  });

  test("deleting the first shelf lowers every later ordinal", () => {
    const after = shelvesAfterDelete(shelves(), 1);
    assert.deepEqual(
      after.map((shelf) => shelf.ordinal),
      [0, 1],
    );
    assert.deepEqual(
      after.map((shelf) => shelf.id),
      [2, 3],
    );
  });
});

describe("shelfDeleteRefusal", () => {
  test("refuses the last shelf", () => {
    const refusal = shelfDeleteRefusal(1, 0, 0, 0);
    assert.equal(refusal?.code, "last_shelf");
    assert.match(refusal?.message ?? "", /last shelf/);
  });

  test("allows an empty shelf when another remains", () => {
    assert.equal(shelfDeleteRefusal(2, 0, 0, 0), null);
  });

  test("refuses books and names the count", () => {
    const refusal = shelfDeleteRefusal(2, 1, 0, 0);
    assert.equal(refusal?.code, "shelf_not_empty");
    assert.match(refusal?.message ?? "", /1 book/);
    assert.doesNotMatch(refusal?.message ?? "", /object/);
  });

  test("refuses a pile and names both the books and the stack", () => {
    const refusal = shelfDeleteRefusal(2, 3, 1, 0);
    assert.equal(refusal?.code, "shelf_not_empty");
    assert.match(refusal?.message ?? "", /3 books/);
    assert.match(refusal?.message ?? "", /1 stack/);
  });

  test("refuses a shelf object and names the count", () => {
    const refusal = shelfDeleteRefusal(2, 0, 0, 1);
    assert.equal(refusal?.code, "shelf_not_empty");
    assert.match(refusal?.message ?? "", /1 object/);
  });
});
