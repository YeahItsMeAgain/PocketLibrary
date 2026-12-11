/**
 * Restoring a deleted shelf in the mock: the same ordinal insert as the core.
 *
 * Undo must put a removed shelf back where it stood, not append it. A restored
 * middle shelf shifts the later ordinals up, the wall stays contiguous, and the
 * input list is never mutated.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Shelf } from "../../src/platform/types.ts";
import {
  shelfForInsert,
  shelvesAfterInsert,
} from "../../src/platform/mock/shelfInsert.ts";

function shelves(): Shelf[] {
  return [
    { id: 1, ordinal: 0, widthPx: 640 },
    { id: 2, ordinal: 1, widthPx: 500 },
    { id: 3, ordinal: 2, widthPx: 600 },
  ];
}

describe("shelfForInsert", () => {
  test("stamps the shelf at the requested ordinal", () => {
    const inserted = shelfForInsert(shelves(), 500, 1, 2);
    assert.deepEqual(inserted, { id: 2, ordinal: 1, widthPx: 500 });
  });

  test("refuses an ordinal outside the wall", () => {
    assert.throws(
      () => shelfForInsert(shelves(), 500, 4, 9),
      (error: { code?: string }) => error.code === "invalid_shelf_ordinal",
    );
    assert.throws(
      () => shelfForInsert(shelves(), 500, -1, 9),
      (error: { code?: string }) => error.code === "invalid_shelf_ordinal",
    );
  });

  test("refuses a width that is not a positive integer", () => {
    assert.throws(
      () => shelfForInsert(shelves(), 0, 1, 9),
      (error: { code?: string }) => error.code === "invalid_shelf_width",
    );
  });
});

describe("shelvesAfterInsert", () => {
  test("a restored middle shelf moves the later ordinals up", () => {
    const before = [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 3, ordinal: 1, widthPx: 600 },
    ];
    const after = shelvesAfterInsert(before, {
      id: 2,
      ordinal: 1,
      widthPx: 500,
    });

    assert.deepEqual(
      after.map((shelf) => shelf.id),
      [1, 2, 3],
    );
    assert.deepEqual(
      after.map((shelf) => shelf.ordinal),
      [0, 1, 2],
    );
    assert.equal(after[1].widthPx, 500, "the restored width is exact");
    assert.equal(after[2].widthPx, 600, "the later shelf keeps its width");
    assert.deepEqual(
      before.map((shelf) => shelf.ordinal),
      [0, 1],
      "the input is not mutated",
    );
  });

  test("a restored first shelf lowers nothing and pushes every later ordinal", () => {
    const after = shelvesAfterInsert(shelves(), {
      id: 9,
      ordinal: 0,
      widthPx: 700,
    });
    assert.deepEqual(
      after.map((shelf) => shelf.id),
      [9, 1, 2, 3],
    );
    assert.deepEqual(
      after.map((shelf) => shelf.ordinal),
      [0, 1, 2, 3],
    );
  });

  test("an insert at the wall's end appends without moving anything", () => {
    const after = shelvesAfterInsert(shelves(), {
      id: 4,
      ordinal: 3,
      widthPx: 700,
    });
    assert.deepEqual(
      after.map((shelf) => shelf.id),
      [1, 2, 3, 4],
    );
    assert.deepEqual(
      after.map((shelf) => shelf.ordinal),
      [0, 1, 2, 3],
    );
  });
});
