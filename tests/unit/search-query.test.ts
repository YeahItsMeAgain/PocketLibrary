/**
 * The structured search: every field maps to the wire query, each source is
 * honest about what it cannot use, and the last search is remembered.
 */
import assert from "node:assert/strict";
import { beforeEach, describe, test } from "node:test";

import { ignoredFieldsFor } from "../../src/platform/acquisition.ts";
import {
  EMPTY_SEARCH_FORM,
  formatForMedia,
  formatOptions,
  hasSearchTerm,
  loadSearchForm,
  saveSearchForm,
  searchQueryFrom,
} from "../../src/search/query.ts";

class MemoryStorage {
  private values = new Map<string, string>();
  getItem(key: string) {
    return this.values.get(key) ?? null;
  }
  setItem(key: string, value: string) {
    this.values.set(key, value);
  }
  removeItem(key: string) {
    this.values.delete(key);
  }
  clear() {
    this.values.clear();
  }
}

beforeEach(() => {
  const storage = new MemoryStorage();
  (globalThis as unknown as { window: unknown }).window = {
    localStorage: storage,
  };
});

describe("structured search query", () => {
  test("the six fields map to the wire query and no free-text field exists", () => {
    const query = searchQueryFrom(
      {
        title: "  Dune  ",
        author: " Frank Herbert ",
        yearFrom: "1960",
        yearTo: "1970",
        language: "English",
        format: " EPUB ",
        media: "books",
      },
      3,
    );
    assert.deepEqual(query, {
      title: "Dune",
      author: "Frank Herbert",
      yearFrom: 1960,
      yearTo: 1970,
      language: "English",
      format: "epub",
      media: "books",
      page: 3,
    });
    assert.equal("query" in query, false);
  });

  test("a filter without a title or author is not a search", () => {
    assert.equal(hasSearchTerm(EMPTY_SEARCH_FORM), false);
    assert.equal(
      hasSearchTerm({
        ...EMPTY_SEARCH_FORM,
        yearFrom: "2000",
        format: "epub",
        language: "English",
      }),
      false,
    );
    assert.equal(hasSearchTerm({ ...EMPTY_SEARCH_FORM, author: "Le Guin" }), true);
  });

  test("format choices follow the media kind", () => {
    assert.deepEqual(
      formatOptions("books").map((option) => option.value),
      ["", "epub", "pdf"],
    );
    assert.deepEqual(
      formatOptions("audio").map((option) => option.value),
      ["", "audio"],
    );
    assert.deepEqual(
      formatOptions("both").map((option) => option.value),
      ["", "epub", "pdf", "audio"],
    );
    assert.equal(formatForMedia("pdf", "audio"), "");
    assert.equal(formatForMedia("audio", "books"), "");
    assert.equal(formatForMedia("epub", "books"), "epub");
  });

  test("the last search is remembered and an incompatible format is dropped", () => {
    saveSearchForm({
      title: "The Dispossessed",
      author: "Ursula K. Le Guin",
      yearFrom: "1974",
      yearTo: "1974",
      language: "English",
      format: "epub",
      media: "books",
    });
    assert.deepEqual(loadSearchForm(), {
      title: "The Dispossessed",
      author: "Ursula K. Le Guin",
      yearFrom: "1974",
      yearTo: "1974",
      language: "English",
      format: "epub",
      media: "books",
    });

    saveSearchForm({
      ...EMPTY_SEARCH_FORM,
      title: "Dune",
      format: "pdf",
      media: "audio",
    });
    assert.equal(loadSearchForm().format, "");
  });
});

describe("ignored fields per source", () => {
  const query = {
    title: "Dune",
    author: "",
    yearFrom: 1960,
    yearTo: 1970,
    language: "English",
    format: "epub",
    media: "books" as const,
    page: 1,
  };

  test("book catalogues ignore the filter facets but not the title", () => {
    assert.deepEqual(ignoredFieldsFor("libgen", query), [
      "year",
      "language",
      "format",
    ]);
    assert.deepEqual(ignoredFieldsFor("motw", query), [
      "year",
      "language",
      "format",
    ]);
  });

  test("the archive takes year and language but is audio-only", () => {
    assert.deepEqual(ignoredFieldsFor("archive", query), ["format"]);
  });

  test("the ipaudio network takes one term only", () => {
    assert.deepEqual(ignoredFieldsFor("ipaudio", query), [
      "year",
      "language",
      "format",
    ]);
  });

  test("a both search tells the book catalogues there are no audiobooks", () => {
    assert.deepEqual(
      ignoredFieldsFor("libgen", { ...query, format: "", media: "both" }),
      ["year", "language", "audiobooks"],
    );
    assert.deepEqual(
      ignoredFieldsFor("archive", { ...query, format: "", media: "both" }),
      [],
    );
  });
});
