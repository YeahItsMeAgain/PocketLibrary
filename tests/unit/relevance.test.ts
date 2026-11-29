/**
 * The desk's relevance order: exact title, then prefix, then the loose rows
 * that share more of the query. Ties keep the provider order.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { LibgenResult, SearchQuery } from "../../src/platform/types.ts";
import { sortSearchResultsByRelevance } from "../../src/search/relevance.ts";

function row(
  title: string,
  overrides: Partial<LibgenResult> = {},
): LibgenResult {
  return {
    md5: `md5:${title}`,
    title,
    authors: ["An Author"],
    publisher: null,
    year: null,
    language: null,
    pages: null,
    sizeText: "",
    sizeBytes: null,
    extension: "epub",
    fileId: null,
    coverUrl: null,
    source: "libgen.li",
    mirrors: [],
    media: "book",
    ...overrides,
  };
}

function query(term: string): SearchQuery {
  return {
    title: term,
    author: "",
    yearFrom: null,
    yearTo: null,
    language: "",
    format: "",
    page: 1,
  };
}

function titles(results: LibgenResult[]): string[] {
  return results.map((result) => result.title);
}

describe("search relevance", () => {
  test("an exact title leads the prefix and the loose rows", () => {
    const ordered = sortSearchResultsByRelevance(
      [
        row("S&L Podcast - Ready Player One Kick-off"),
        row("Ready Player Two"),
        row("Ready Player One Ernest Cline"),
        row("Ready Player One"),
      ],
      query("ready player one"),
    );
    assert.deepEqual(titles(ordered), [
      "Ready Player One",
      "Ready Player One Ernest Cline",
      "S&L Podcast - Ready Player One Kick-off",
      "Ready Player Two",
    ]);
  });

  test("books and audiobooks are ordered together", () => {
    const ordered = sortSearchResultsByRelevance(
      [
        row("The Whisper Man", { media: "set", md5: "ipaudio:1" }),
        row("Ready Player One", {
          media: "file",
          md5: "ia:1",
          durationSeconds: 9 * 3600,
        }),
        row("Ready Player One", { media: "book", md5: "md5:1" }),
      ],
      query("ready player one"),
    );
    assert.deepEqual(
      ordered.map((result) => result.md5),
      ["ia:1", "md5:1", "ipaudio:1"],
    );
  });

  test("an unmeasured audio row is shown below its measured peer", () => {
    const ordered = sortSearchResultsByRelevance(
      [
        row("Ready Player One", { media: "file", md5: "ia:unknown" }),
        row("Ready Player One", {
          media: "file",
          md5: "ia:measured",
          durationSeconds: 9 * 3600,
        }),
      ],
      query("ready player one"),
    );
    assert.deepEqual(
      ordered.map((result) => result.md5),
      ["ia:measured", "ia:unknown"],
    );
  });

  test("punctuation, case and accents do not hide an exact match", () => {
    const ordered = sortSearchResultsByRelevance(
      [
        row("Pokémon: The Novel"),
        row("Pokemon The Novel And More"),
        row("POKEMON THE NOVEL"),
      ],
      query("pokemon the novel"),
    );
    assert.deepEqual(titles(ordered), [
      "Pokémon: The Novel",
      "POKEMON THE NOVEL",
      "Pokemon The Novel And More",
    ]);
  });

  test("an empty search leaves the provider order untouched", () => {
    const rows = [row("B"), row("A")];
    assert.deepEqual(titles(sortSearchResultsByRelevance(rows, query(""))), [
      "B",
      "A",
    ]);
  });
});
