/**
 * Room, not slots: a shelf's width is a budget its spines spend.
 *
 * These cases pin the arithmetic the wall, the drag refusal and the Rust core
 * share. The worked numbers come from the ticket and from a real row, not from
 * re-reading the implementation.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  SPINE_GAP_PX,
  bookWidthPx,
  fits,
  freePx,
  gapsFor,
  neededPx,
  requiredRoomPx,
  shelfUsedPx,
  usedPx,
} from "../../src/library/shelfRoom.ts";
import type { Book } from "../../src/platform.ts";

function book(id: number, contentHash: string): Book {
  return {
    id,
    contentHash,
    format: "epub",
    title: `Book ${id}`,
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

describe("shelf room", () => {
  test("a full row spends its widths and its gaps", () => {
    // The hand-placed seam (SPINE_GAP_PX = 11): twelve spines totalling 358 px
    // and eleven seams come back exactly full at 479 px.
    const widths = [34, 34, 32, 28, 27, 30, 30, 29, 31, 33, 25, 25];
    assert.equal(
      widths.reduce((sum, width) => sum + width, 0),
      358,
      "the widths total 358",
    );
    assert.equal(usedPx(widths), 358 + 11 * 11);
    assert.equal(freePx(358 + 11 * 11, usedPx(widths)), 0);
  });

  test("an empty shelf costs nothing and needs no gap", () => {
    assert.equal(usedPx([]), 0);
    assert.equal(gapsFor(0), 0);
    assert.equal(gapsFor(1), 0);
    assert.equal(gapsFor(2), SPINE_GAP_PX);
    assert.equal(freePx(352, 0), 352);
  });

  test("the second book needs its own gap", () => {
    assert.equal(neededPx(0, 31), 31);
    assert.equal(neededPx(1, 32), 32 + SPINE_GAP_PX);
    assert.ok(fits(352, 1, 31, 32));
    assert.ok(!fits(63, 1, 31, 32), "31 used + 43 needed overruns 63");
  });

  test("free room never goes negative", () => {
    assert.equal(freePx(100, 500), 0);
  });

  test("a row that already overflows cannot take a book", () => {
    assert.ok(!fits(200, 8, 250, 27));
  });

  test("the room a shelf needs is at least one pixel", () => {
    assert.equal(requiredRoomPx([]), 1);
    assert.equal(requiredRoomPx([32, 28]), 32 + SPINE_GAP_PX + 28);
  });

  test("a shelf accepts more thin books than wide ones", () => {
    // A 300 px budget: the same seven thin spines that fit can be replaced by
    // wide ones that do not. The hand-placed seam needs its own room.
    const thin = Array.from({ length: 6 }, () => 28);
    const wide = Array.from({ length: 6 }, () => 34);
    assert.ok(fits(300, 6, usedPx(thin), 28), "six thin + a thin fits");
    assert.ok(!fits(300, 6, usedPx(wide), 34), "six wide + a wide does not");
  });
});

describe("book widths", () => {
  test("a book's width is its spine's declared width", () => {
    // Values from the pinned fixture shared with the Rust port.
    assert.equal(bookWidthPx(book(1, "shelf-lean-556")), 34);
    assert.equal(bookWidthPx(book(2, "shelf-lean-820")), 28);
    assert.equal(bookWidthPx(book(3, "book-7")), 27);
    assert.equal(bookWidthPx(book(4, "shelf-lean-1194")), 33);
  });

  test("a shelf's spend is the sum of its books' widths and the gaps", () => {
    const row = [
      book(1, "shelf-lean-556"), // 34
      book(2, "shelf-lean-820"), // 28
      book(3, "book-7"), // 27
    ];
    assert.equal(shelfUsedPx(row), 34 + 28 + 27 + 2 * SPINE_GAP_PX);
  });
});
