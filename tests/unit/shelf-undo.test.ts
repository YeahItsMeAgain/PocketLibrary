/**
 * The Undo ledger's pure diff: exactly what a move or pile change touched, in
 * the order the wall can write it back.
 *
 * These tests pin the snapshots without a browser: a move keeps the whole
 * affected row, a pile keeps its bands bottom-first with their poses, and the
 * history stays recent-first-last and capped.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Book, ShelfObject, ShelfStack } from "../../src/platform/types.ts";
import {
  leanUndo,
  moveUndo,
  objectUndo,
  objectsUndo,
  restoreOrder,
  stackUndo,
  trimHistory,
  type UndoEntry,
} from "../../src/library/shelfUndo.ts";

function book(id: number, shelfId: number, slotIndex: number): Book {
  return {
    id,
    contentHash: `hash-${id}`,
    format: "epub",
    title: `Volume ${id}`,
    authors: [],
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: null,
    identifier: null,
    pageCount: null,
    addedAt: 1_700_000_000,
    shelfId,
    slotIndex,
    readingStatus: "unread",
    labels: [],
  };
}

function pile(): ShelfStack[] {
  return [
    {
      stackId: 2,
      shelfId: 1,
      bands: [
        { bookId: 2, position: 0, yawDeg: 4, dxPx: 0, dzPx: 0 },
        { bookId: 1, position: 1, yawDeg: -6, dxPx: 12, dzPx: 0 },
      ],
    },
  ];
}

describe("restoreOrder", () => {
  test("sorts by shelf, then by slot, so each row rebuilds left to right", () => {
    const ordered = restoreOrder([
      { id: 4, shelfId: 2, slotIndex: 1, leanDeg: 0 },
      { id: 1, shelfId: 1, slotIndex: 1, leanDeg: 0 },
      { id: 3, shelfId: 2, slotIndex: 0, leanDeg: 0 },
      { id: 2, shelfId: 1, slotIndex: 0, leanDeg: 0 },
    ]);
    assert.deepEqual(
      ordered.map((placement) => placement.id),
      [2, 1, 3, 4],
    );
  });
});

describe("moveUndo", () => {
  test("keeps the previous placements of the whole affected row", () => {
    const entry = moveUndo([
      book(3, 1, 2),
      book(1, 1, 0),
      book(2, 1, 1),
    ]);
    assert.equal(entry.kind, "wall");
    assert.equal(entry.stacksChanged, false);
    assert.deepEqual(entry.bookIds, [1, 2, 3]);
    assert.deepEqual(
      entry.books.map((placement) => placement.slotIndex),
      [0, 1, 2],
    );
    assert.deepEqual(entry.stacks, []);
  });

  test("carries a previous lean with the placement", () => {
    const leaned = book(1, 1, 0);
    leaned.leanDeg = -7;
    const entry = moveUndo([leaned]);
    assert.equal(entry.books[0].leanDeg, -7);
  });
});

describe("stackUndo", () => {
  test("copies the piles the action touched, bottom-first", () => {
    const before = pile();
    const entry = stackUndo(before, [1], "Stacked a book");
    assert.equal(entry.stacksChanged, true);
    assert.deepEqual(entry.books, []);
    assert.deepEqual(entry.bookIds, [1]);
    assert.deepEqual(
      entry.stacks[0].bands.map((band) => band.bookId),
      [2, 1],
    );
    // The snapshot is a copy: a later gesture cannot rewrite the ledger.
    before[0].bands[1].yawDeg = 45;
    assert.equal(entry.stacks[0].bands[1].yawDeg, -6);
    assert.equal(entry.stacks[0].bands[1].dxPx, 12);
  });

  test("leaves a pile the action did not touch out of the ledger", () => {
    const other: ShelfStack = {
      stackId: 9,
      shelfId: 1,
      bands: [
        { bookId: 9, position: 0, yawDeg: 0, dxPx: 0, dzPx: 0 },
        { bookId: 10, position: 1, yawDeg: 0, dxPx: 0, dzPx: 0 },
      ],
    };
    const entry = stackUndo([...pile(), other], [1]);
    assert.deepEqual(
      entry.stacks.map((stack) => stack.stackId),
      [2],
    );
    assert.deepEqual(entry.bookIds, [1], "book ids are de-duplicated");
  });
});

describe("leanUndo", () => {
  test("keeps both angles so the button can name the action", () => {
    const entry = leanUndo(4, 0, 6.5);
    assert.equal(entry.kind, "lean");
    assert.equal(entry.bookId, 4);
    assert.equal(entry.previousLean, 0);
    assert.equal(entry.appliedLean, 6.5);
    assert.equal(entry.label, "Leaned a book");
  });
});

describe("objectUndo", () => {
  test("remembers a removed object by its previous seat", () => {
    const before: ShelfObject = {
      id: 7,
      shelfId: 1,
      kind: "car",
      depth: "board",
      bookId: null,
      afterBookId: 2,
      x: 0,
    };
    const entry = objectUndo(before, null, "Took off a decoration");
    assert.equal(entry.before?.id, 7);
    assert.equal(entry.after, null);
    assert.equal(entry.before?.afterBookId, 2);
  });

  test("remembers a placement by its committed id", () => {
    const after: ShelfObject = {
      id: 8,
      shelfId: 1,
      kind: "plant",
      depth: "front",
      bookId: 3,
      x: 4,
    };
    const entry = objectUndo(null, after, "Placed a decoration");
    assert.equal(entry.before, null);
    assert.equal(entry.after?.id, 8);
  });
});

describe("objectsUndo", () => {
  test("keeps both lists so a bumped occupant can be put back", () => {
    const before: ShelfObject[] = [
      {
        id: 1,
        shelfId: 1,
        kind: "candle",
        depth: "front",
        bookId: 3,
        x: 8,
      },
    ];
    const after: ShelfObject[] = [
      {
        id: 1,
        shelfId: 1,
        kind: "candle",
        depth: "board",
        bookId: null,
        x: 0,
      },
      {
        id: 2,
        shelfId: 1,
        kind: "plant",
        depth: "front",
        bookId: 3,
        x: 4,
      },
    ];
    const entry = objectsUndo(before, after, "Placed a decoration");
    assert.equal(entry.kind, "objects");
    assert.equal(entry.before.length, 1);
    assert.equal(entry.after.length, 2);
    assert.equal(entry.before[0].depth, "front");
    assert.equal(entry.before[0].bookId, 3);
    assert.equal(entry.before[0].x, 8);
    // Copies, not live rows that a later gesture could rewrite.
    before[0].depth = "board";
    after[1].x = 99;
    assert.equal(entry.before[0].depth, "front");
    assert.equal(entry.after[1].x, 4);
  });
});

describe("trimHistory", () => {
  test("keeps the newest entries, oldest first", () => {
    const entries: UndoEntry[] = Array.from({ length: 25 }, (_, index) =>
      leanUndo(index, 0, 1),
    );
    const trimmed = trimHistory(entries, 20);
    assert.equal(trimmed.length, 20);
    assert.equal((trimmed[0] as { bookId: number }).bookId, 5);
    assert.equal((trimmed[19] as { bookId: number }).bookId, 24);
  });

  test("does not mutate a history shorter than the cap", () => {
    const entries = [leanUndo(1, 0, 1)];
    const trimmed = trimHistory(entries, 20);
    assert.deepEqual(trimmed, entries);
    assert.notEqual(trimmed, entries);
  });
});
