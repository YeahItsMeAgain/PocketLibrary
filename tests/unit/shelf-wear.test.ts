/**
 * A spine's age is a property of the book, not of where it sits.
 *
 * The shelf paints `--wear` and `--fade` from the same binding identity that
 * decides the book's width, height and palette. These cases pin the two things
 * the reader can observe: every book looks used, and reshelving it never makes
 * it older or cleaner.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Book } from "../../src/platform";
import { spineWear } from "../../src/library/spine/dressing.ts";

const FADES = [0, 0.5, 1];

function book(
  id: number,
  contentHash: string,
  overrides: Partial<Book> = {},
): Book {
  return {
    id,
    contentHash,
    format: "epub",
    title: `Book ${id}`,
    authors: ["A. Author"],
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
    ...overrides,
  };
}

describe("spineWear", () => {
  test("every book is worn, and its fade is one of three steps", () => {
    for (let id = 1; id <= 40; id += 1) {
      const wear = spineWear(book(id, `wear-${id}`));
      assert.ok(
        wear.wear >= 0.4 && wear.wear <= 1,
        `book ${id} wear ${wear.wear} is inside 0.4..1`,
      );
      assert.ok(
        FADES.includes(wear.fade),
        `book ${id} fade ${wear.fade} is 0, 0.5 or 1`,
      );
    }
  });

  test("a book ages the same way wherever it sits", () => {
    const original = book(7, "stable-spine");
    const moved = { ...original, shelfId: 4, slotIndex: 11 };
    assert.deepEqual(spineWear(moved), spineWear(original));
    assert.deepEqual(spineWear(original), spineWear(original));
  });

  test("contentHash is the binding identity, ahead of title and authors", () => {
    const hashed = book(8, "shared-content-hash", { title: "First" });
    const renamed = {
      ...hashed,
      title: "Second",
      authors: ["Someone Else"],
      slotIndex: 9,
    };
    assert.deepEqual(spineWear(renamed), spineWear(hashed));
  });

  test("without a content hash the title and authors form the identity", () => {
    const legacy = book(9, "", {
      title: "The Lamplighter",
      authors: ["A. Author", "B. Writer"],
    });
    const equivalentHash = book(9, "The Lamplighter|A. Author|B. Writer");
    assert.deepEqual(spineWear(legacy), spineWear(equivalentHash));
  });

  test("different books do not wear the same", () => {
    const values = Array.from({ length: 12 }, (_, index) =>
      spineWear(book(index + 1, `varied-wear-${index + 1}`)),
    );
    assert.ok(
      new Set(values.map((value) => value.wear)).size > 1,
      "wear varies between books",
    );
    assert.ok(
      new Set(values.map((value) => value.fade)).size > 1,
      "fade varies between books",
    );
  });
});
