/**
 * The merged page's filter and sort rules: facets from the page's own source
 * reports, Books/Audiobooks, missing fields last and relevance as the tie.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { LibgenResult, SourceReport } from "../../src/platform/types.ts";
import {
  DEFAULT_RESULT_FILTERS,
  activeFilterChips,
  activeFilterLabels,
  applyResultFilters,
  effectiveSort,
  effectiveSourceKeys,
  isFiltered,
  removeFilterChip,
  sortOptions,
  sortResults,
  sourceFacets,
  toggleSourceSelection,
} from "../../src/search/filters.ts";

type Seeded = LibgenResult & { seeders?: number | null };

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

function seeded(
  title: string,
  seeders: number | null,
  overrides: Partial<LibgenResult> = {},
): Seeded {
  return { ...row(title, overrides), seeders };
}

function report(id: string, label: string): SourceReport {
  return { id, label, state: "ok", count: 0, error: null, ignored: [] };
}

function titles(results: LibgenResult[]): string[] {
  return results.map((result) => result.title);
}

describe("search source facets", () => {
  test("one facet per provider, labelled by the page's report", () => {
    const results = [
      row("A", { source: "libgen.li" }),
      row("B", { source: "library.memoryoftheworld.org" }),
      row("C", { source: "archive.org" }),
      row("D", { source: "goldenaudiobooks.com" }),
      row("E", { source: "audiobookbay.lu" }),
    ];
    const facets = sourceFacets(results, [
      report("motw", "Memory of the World"),
      report("ipaudio", "Goldenaudiobooks / HDAudiobooks"),
    ]);

    assert.deepEqual(
      facets.map((facet) => [facet.key, facet.label, facet.count]),
      [
        ["audiobookbay", "AudiobookBay", 1],
        ["ipaudio", "Goldenaudiobooks / HDAudiobooks", 1],
        ["archive", "Internet Archive", 1],
        ["libgen", "Libgen", 1],
        ["motw", "Memory of the World", 1],
      ],
    );
  });

  test("a catalogue that answered with nothing keeps a 0 on the strip", () => {
    const facets = sourceFacets(
      [row("A", { source: "archive.org" })],
      [report("archive", "Internet Archive"), report("ipaudio", "Goldenaudiobooks / HDAudiobooks")],
    );
    assert.deepEqual(
      facets.map((facet) => [facet.key, facet.count]),
      [
        ["ipaudio", 0],
        ["archive", 1],
      ],
    );
  });

  test("a report label wins over the provider fallback", () => {
    const facets = sourceFacets(
      [row("A", { source: "library.memoryoftheworld.org" })],
      [report("motw", "The Memory of the World")],
    );
    assert.equal(facets[0].label, "The Memory of the World");
  });
  test("counts add up and an unknown host is named as itself", () => {
    const facets = sourceFacets([
      row("A", { source: "libgen.li" }),
      row("B", { source: "libgen.bz" }),
      row("C", { source: "mirror.example.org" }),
    ]);
    assert.deepEqual(
      facets.map((facet) => [facet.label, facet.count]),
      [
        ["Libgen", 2],
        ["mirror.example.org", 1],
      ],
    );
  });

  test("an empty source string is an unknown source, not a crash", () => {
    const [facet] = sourceFacets([row("A", { source: "" })]);
    assert.equal(facet.label, "Unknown source");
    assert.equal(facet.count, 1);
  });

  test("the same provider on two mirrors is one facet", () => {
    const keys = effectiveSourceKeys(
      ["libgen"],
      sourceFacets([
        row("A", { source: "libgen.li" }),
        row("B", { source: "libgen.bz" }),
      ]),
    );
    assert.deepEqual([...(keys ?? [])], ["libgen"]);
  });
});

describe("search result filters", () => {
  const facets = sourceFacets([
    row("book", { source: "libgen.li" }),
    row("audio", { source: "archive.org", media: "file", extension: "audio" }),
  ]);

  test("format comes from media, and the extension when media is absent", () => {
    const results = [
      row("book", { media: "book", extension: "epub" }),
      row("audio-media", { media: "file", extension: "epub" }),
      row("audio-ext", { media: undefined, extension: "mp3" }),
      row("torrent", { media: "torrent", extension: "m4b" }),
    ];
    const filters = { ...DEFAULT_RESULT_FILTERS, format: "audiobooks" as const };
    assert.deepEqual(
      titles(applyResultFilters(results, filters, sourceFacets(results))),
      ["audio-media", "audio-ext", "torrent"],
    );
    assert.deepEqual(
      titles(
        applyResultFilters(
          results,
          { ...filters, format: "books" },
          sourceFacets(results),
        ),
      ),
      ["book"],
    );
    assert.equal(
      applyResultFilters(
        results,
        { ...filters, format: "all" },
        sourceFacets(results),
      ).length,
      4,
    );
  });

  test("a source selection narrows the page; empty means every source", () => {
    const results = [
      row("book", { source: "libgen.li" }),
      row("audio", { source: "archive.org", media: "file" }),
    ];
    assert.deepEqual(
      titles(
        applyResultFilters(
          results,
          { ...DEFAULT_RESULT_FILTERS, sources: ["libgen"] },
          facets,
        ),
      ),
      ["book"],
    );
    assert.equal(
      applyResultFilters(
        results,
        { ...DEFAULT_RESULT_FILTERS, sources: [] },
        facets,
      ).length,
      2,
    );
  });

  test("a source that vanished from a new page is ignored, not fatal", () => {
    const results = [row("book", { source: "libgen.li" })];
    const current = sourceFacets(results);
    assert.deepEqual(
      titles(
        applyResultFilters(
          results,
          { ...DEFAULT_RESULT_FILTERS, sources: ["audiobookbay"] },
          current,
        ),
      ),
      ["book"],
    );
    assert.equal(
      effectiveSourceKeys(["audiobookbay"], current),
      null,
    );
  });

  test("isFiltered and the active labels name what is on", () => {
    assert.equal(isFiltered(DEFAULT_RESULT_FILTERS, facets), false);
    assert.deepEqual(activeFilterLabels(DEFAULT_RESULT_FILTERS, facets), []);

    const filters = {
      ...DEFAULT_RESULT_FILTERS,
      format: "books" as const,
      sources: ["libgen", "archive"],
    };
    assert.equal(isFiltered(filters, facets), true);
    assert.deepEqual(activeFilterLabels(filters, facets), [
      "Books",
      "Internet Archive",
      "Libgen",
    ]);
  });

  test("a facet count answers what the option would show under the format", () => {
    const results = [
      row("book-a", { source: "libgen.li" }),
      row("book-b", { source: "libgen.li" }),
      row("audio", {
        source: "archive.org",
        media: "file",
        extension: "audio",
      }),
      row("torrent", { source: "audiobookbay.lu", media: "torrent" }),
    ];
    const facets = sourceFacets(results, [], "audiobooks");
    assert.deepEqual(
      facets.map((facet) => [facet.key, facet.count]),
      [
        ["audiobookbay", 1],
        ["archive", 1],
        ["libgen", 0],
      ],
      "a source with no audiobooks is still listed, at 0",
    );
    assert.deepEqual(
      sourceFacets(results, [], "books").map((facet) => facet.count),
      [0, 0, 2],
    );
  });

  test("ticking every source is All sources; one click from All narrows to it", () => {
    const start = { ...DEFAULT_RESULT_FILTERS };
    const one = toggleSourceSelection(start, facets, "libgen");
    assert.deepEqual(one.sources, ["libgen"]);
    const both = toggleSourceSelection(one, facets, "archive");
    assert.deepEqual(
      both.sources,
      [],
      "selecting the last missing source equals no source filter",
    );
    assert.equal(effectiveSourceKeys(both.sources, facets), null);

    // From "All sources", clicking a plate narrows to it instead of clearing
    // every other source one at a time.
    const narrowed = toggleSourceSelection(both, facets, "archive");
    assert.deepEqual(narrowed.sources, ["archive"]);
    assert.deepEqual(
      toggleSourceSelection(narrowed, facets, "archive").sources,
      [],
      "toggling the only selected source returns to All sources",
    );
  });

  test("active filters become removable chips and removing one keeps the rest", () => {
    const filters = {
      ...DEFAULT_RESULT_FILTERS,
      format: "audiobooks" as const,
      sources: ["libgen", "archive"],
    };
    const chips = activeFilterChips(filters, facets);
    assert.deepEqual(
      chips.map((chip) => [chip.id, chip.label]),
      [
        ["format", "Audiobooks"],
        ["source:archive", "Internet Archive"],
        ["source:libgen", "Libgen"],
      ],
    );

    const withoutLibgen = removeFilterChip(filters, facets, chips[2]);
    assert.deepEqual(withoutLibgen.sources, ["archive"]);
    assert.equal(withoutLibgen.format, "audiobooks");

    const formatOff = removeFilterChip(filters, facets, chips[0]);
    assert.equal(formatOff.format, "all");
    assert.deepEqual(formatOff.sources, ["libgen", "archive"]);

    const onlyArchive = removeFilterChip(withoutLibgen, facets, chips[1]);
    assert.deepEqual(onlyArchive.sources, []);
    assert.equal(effectiveSourceKeys(onlyArchive.sources, facets), null);
  });
});

describe("search result sorting", () => {
  const rows: Seeded[] = [
    seeded("beta", 2, { year: 2000, sizeBytes: 500 }),
    seeded("Alpha", null, { year: null, sizeBytes: null }),
    seeded("gamma", 10, { year: 2020, sizeBytes: 100 }),
    seeded("Delta", 5, { year: 1990, sizeBytes: 1000 }),
  ];

  test("title is case-insensitive and a blank title trails", () => {
    const ordered = sortResults(
      [...rows, seeded("  ", 1)],
      "title",
    );
    assert.deepEqual(ordered.map((result) => result.title), [
      "Alpha",
      "beta",
      "Delta",
      "gamma",
      "  ",
    ]);
  });

  test("year is newest first and an unknown year is last", () => {
    assert.deepEqual(titles(sortResults(rows, "year")), [
      "gamma",
      "beta",
      "Delta",
      "Alpha",
    ]);
  });

  test("size is smallest first and an unknown size is last", () => {
    assert.deepEqual(titles(sortResults(rows, "size")), [
      "gamma",
      "beta",
      "Delta",
      "Alpha",
    ]);
  });

  test("seeders are most first and an unknown count is last", () => {
    assert.deepEqual(titles(sortResults(rows, "seeders")), [
      "gamma",
      "Delta",
      "beta",
      "Alpha",
    ]);
  });

  test("ties keep the relevance order they arrived in", () => {
    const tied = [
      seeded("first", null, { year: 2000 }),
      seeded("second", null, { year: 2000 }),
      seeded("third", null, { year: 2000 }),
    ];
    assert.deepEqual(titles(sortResults(tied, "year")), [
      "first",
      "second",
      "third",
    ]);
  });

  test("relevance keeps the input order and never mutates the page", () => {
    const page = [...rows];
    const ordered = sortResults(page, "relevance");
    assert.deepEqual(titles(ordered), titles(page));
    assert.notEqual(ordered, page);
    sortResults(page, "title");
    assert.deepEqual(titles(page), titles(rows));
  });

  test("seeders is offered and effective only when a row carries it", () => {
    const without = [row("A"), row("B")];
    assert.deepEqual(
      sortOptions(without).map((option) => option.value),
      ["relevance", "title", "year", "size"],
    );
    assert.equal(effectiveSort("seeders", without), "relevance");

    const withCounts = [seeded("A", 3), seeded("B", null)];
    assert.deepEqual(
      sortOptions(withCounts).map((option) => option.value),
      ["relevance", "title", "year", "size", "seeders"],
    );
    assert.equal(effectiveSort("seeders", withCounts), "seeders");
  });
});
