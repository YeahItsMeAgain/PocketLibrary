/**
 * The browser mock's search answer.
 *
 * Split from `fixtures.ts` when the structured search and its per-source
 * notices pushed the shared fixture module past its size budget.
 */
import { ignoredFieldsFor } from "../acquisition";
import type { LibgenResult, SearchPage, SearchQuery } from "../types";
import { MOCK_AUDIO_RESULTS, MOCK_BAY_RESULT } from "./audioFixtures";
import {
  MOCK_MOTW_RESULTS,
  MOCK_SEARCH_RESULTS,
  type MockConfig,
} from "./fixtures";

export function mockSearch(
  config: MockConfig,
  query: SearchQuery,
  includeMotw = true,
): SearchPage {
  const mode = config.searchMode ?? "ok";
  if (mode === "offline") {
    throw {
      code: "offline",
      message:
        "No network connection. Libgen search needs a connection; your shelf is still available.",
    };
  }
  if (mode === "allFailed") {
    throw {
      code: "all_mirrors_failed",
      message: "Every Libgen mirror refused or timed out. Try again in a moment.",
    };
  }
  if (mode === "formatChanged") {
    throw {
      code: "mirror_format_changed",
      message: "A Libgen mirror answered, but its results could not be read.",
    };
  }

  const media = query.media ?? "books";
  const wantsAudio = media === "audio" || media === "both";
  const wantsBooks = media === "books" || media === "both";
  const wantedTitle = query.title.trim().toLowerCase();
  const wantedAuthor = query.author.trim().toLowerCase();
  const format = query.format.trim().toLowerCase();

  const matchesText = (result: LibgenResult) => {
    if (wantedTitle && !result.title.toLowerCase().includes(wantedTitle)) {
      return false;
    }
    if (
      wantedAuthor &&
      result.authors.length > 0 &&
      !result.authors.some((author) =>
        author.toLowerCase().includes(wantedAuthor),
      )
    ) {
      return false;
    }
    return true;
  };

  const tooShortForABook = (result: LibgenResult) => {
    const audioResult = (result.media ?? "book") !== "book";
    if (!audioResult) return false;
    if (result.durationSeconds !== null && result.durationSeconds !== undefined) {
      return result.durationSeconds < 20 * 60;
    }
    if (
      result.sizeBytes !== null &&
      result.sizeBytes !== undefined &&
      (result.parts?.length ?? 0) <= 1
    ) {
      return result.sizeBytes < 20_000_000;
    }
    // No evidence: keep it and let relevance lower it.
    return false;
  };

  const matchesFilters = (result: LibgenResult) => {
    const audioResult = (result.media ?? "book") !== "book";
    if (audioResult && !wantsAudio) return false;
    if (!audioResult && !wantsBooks) return false;
    if (format === "audio" && !audioResult) return false;
    if (format.length > 0 && format !== "audio") {
      if (audioResult || result.extension !== format) return false;
    }
    if (query.language) {
      const language = (result.language ?? "").toLowerCase();
      if (!language.startsWith(query.language.toLowerCase())) return false;
    }
    if (query.yearFrom !== null || query.yearTo !== null) {
      if (result.year === null) return false;
      if (query.yearFrom !== null && result.year < query.yearFrom) return false;
      if (query.yearTo !== null && result.year > query.yearTo) return false;
    }
    return !tooShortForABook(result);
  };

  const catalogue = config.searchResults
    ? config.searchResults
    : wantsAudio && !wantsBooks
      ? [...MOCK_AUDIO_RESULTS, MOCK_BAY_RESULT]
      : wantsAudio && wantsBooks
        ? [...MOCK_SEARCH_RESULTS, ...MOCK_AUDIO_RESULTS, MOCK_BAY_RESULT]
        : MOCK_SEARCH_RESULTS;
  const total = mode === "empty" ? 0 : (config.searchTotal ?? catalogue.length);
  const filtersApplied =
    Boolean(query.language || format || query.yearFrom || query.yearTo) ||
    media !== "books";
  // A test-supplied catalogue is the provider's own answer: it has already
  // matched the term, so the stub does not filter it again. The built-in
  // fixtures are searched by title and author, like the real catalogues.
  const usesSuppliedCatalogue = config.searchResults !== undefined;
  const matches =
    mode === "empty"
      ? []
      : catalogue.filter(
          (row) =>
            (usesSuppliedCatalogue || matchesText(row)) && matchesFilters(row),
        );
  const page = Math.max(1, query.page);
  const perPage = 25;
  const start = (page - 1) * perPage;
  const results = matches.slice(start, start + perPage);
  // Memory of the World joins every text search. It has no ISBN/MD5 route,
  // so an identifier lookup skips it and the report says so, matching the
  // native command.
  const motwApplicable =
    includeMotw &&
    wantsBooks &&
    mode !== "empty" &&
    !(query.isbn ?? "").trim() &&
    !(query.md5 ?? "").trim() &&
    Boolean(query.title.trim() || query.author.trim() || (query.query ?? "").trim());
  // The source has no ISBN/MD5 route and no combined text field; skipping
  // it keeps an identifier search honest instead of guessing. A text search is
  // answered for its own term by the source, so the mock does not re-filter
  // its rows by title here.
  const motwResults = motwApplicable ? MOCK_MOTW_RESULTS.filter(matchesFilters) : [];
  const audioOnly = wantsAudio && !wantsBooks;
  const bayCount = results.filter((row) =>
    row.source.toLowerCase().includes("audiobookbay"),
  ).length;
  const sources = audioOnly
    ? [
        {
          id: "archive",
          label: "Internet Archive",
          state: "ok" as const,
          count: results.length,
          error: null,
          ignored: ignoredFieldsFor("archive", query),
        },
        {
          id: "ipaudio",
          label: "Goldenaudiobooks / HDAudiobooks",
          state: "ok" as const,
          count: 0,
          error: null,
          ignored: ignoredFieldsFor("ipaudio", query),
        },
        {
          id: "audiobookbay",
          label: "AudiobookBay",
          state: "ok" as const,
          count: bayCount,
          error: null,
          ignored: ignoredFieldsFor("audiobookbay", query),
        },
      ]
    : includeMotw
      ? [
          {
            id: "libgen",
            label: "Libgen",
            state: "ok" as const,
            count: results.length,
            error: null,
            ignored: ignoredFieldsFor("libgen", query),
          },
          {
            id: "motw",
            label: "Memory of the World",
            state: motwApplicable ? ("ok" as const) : ("skipped" as const),
            count: motwResults.length,
            error: null,
            ignored: ignoredFieldsFor("motw", query),
          },
        ]
      : [];
  return {
    results: [...results, ...motwResults],
    page,
    perPage,
    total: total + motwResults.length,
    totalIsExact: motwApplicable
      ? false
      : (config.searchTotalIsExact ?? true),
    onPageBeforeFilters:
      (config.searchOnPageBeforeFilters ??
        Math.min(perPage, Math.max(0, total - start))) +
      motwResults.length,
    rowsReturned: Math.max(
      config.searchRowsReturned ??
        Math.min(perPage, Math.max(0, total - start)),
      motwResults.length,
    ),
    unsupportedRows: audioOnly ? 0 : (config.searchUnsupportedRows ?? 0),
    filtersApplied,
    sourceMirror: audioOnly
      ? bayCount > 0
        ? "archive.org and goldenaudiobooks.com and audiobookbay.is"
        : "archive.org and goldenaudiobooks.com"
      : includeMotw
        ? "libgen.li and library.memoryoftheworld.org"
        : "libgen.li",
    health: [
      {
        host: "libgen.li",
        failures: 0,
        coolingDown: false,
        lastSuccess: true,
      },
    ],
    sources,
  };
}
