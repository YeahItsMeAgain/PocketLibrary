/**
 * The drawn-board check for piles, tested through the pure interface.
 *
 * The service measures a shelf's stored floor plan; the phone draws the case
 * narrower. A pile that fits the plan but not the case must be refused before
 * the command, with the numbers the plate shows.
 */
import assert from "node:assert/strict";
import { test } from "node:test";

import type { Book } from "../../src/platform/index.ts";
import { stackBoardFit } from "../../src/library/stackBoardFit.ts";

function book(id: number): Book {
  return {
    id,
    contentHash: `board-fit-${id}`,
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
    shelfId: 1,
    slotIndex: id - 1,
    readingStatus: "unread",
    labels: [],
  };
}

const BOOKS = Array.from({ length: 6 }, (_, index) => book(index + 1));

test("six spines leave no room for a pile on the drawn case", () => {
  const fit = stackBoardFit({
    plan: { action: "form", baseBookId: 2 },
    movingBookId: 1,
    shelfId: 1,
    boardPx: 352,
    books: BOOKS,
    stacks: [],
    objects: [],
  });
  assert.ok(fit);
  assert.equal(fit.fits, false);
  assert.ok(fit.neededPx > fit.freePx, "the refusal names the shortfall");
});

test("four spines leave room for the same pile", () => {
  const fit = stackBoardFit({
    plan: { action: "form", baseBookId: 2 },
    movingBookId: 1,
    shelfId: 1,
    boardPx: 352,
    books: BOOKS.slice(0, 4),
    stacks: [],
    objects: [],
  });
  assert.ok(fit);
  assert.equal(fit.fits, true);
});

test("a board object's width is paid before a pile lands", () => {
  const objects = [
    {
      id: 1,
      shelfId: 1,
      kind: "skull" as const,
      depth: "board" as const,
      bookId: null,
      x: 0,
    },
  ];
  const withObject = stackBoardFit({
    plan: { action: "form", baseBookId: 2 },
    movingBookId: 1,
    shelfId: 1,
    boardPx: 352,
    books: BOOKS.slice(0, 4),
    stacks: [],
    objects,
  });
  const without = stackBoardFit({
    plan: { action: "form", baseBookId: 2 },
    movingBookId: 1,
    shelfId: 1,
    boardPx: 352,
    books: BOOKS.slice(0, 4),
    stacks: [],
    objects: [],
  });
  assert.ok(withObject && without);
  assert.equal(
    withObject.fits,
    false,
    "the skull's 128 px can make a legal pile illegal",
  );
  assert.equal(without.fits, true);
  assert.ok(withObject.usedPx > without.usedPx);
});

test("a pile on another shelf does not count against this one", () => {
  const fit = stackBoardFit({
    plan: { action: "form", baseBookId: 2 },
    movingBookId: 1,
    shelfId: 1,
    boardPx: 352,
    books: BOOKS.slice(0, 4),
    stacks: [
      {
        stackId: 5,
        shelfId: 2,
        bands: [
          { bookId: 5, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 6, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
    objects: [],
  });
  assert.ok(fit);
  assert.equal(fit.fits, true);
});
