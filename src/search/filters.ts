/**
 * Client-side filtering and sorting for the merged search page.
 *
 * The desk merges Libgen, Memory of the World, the Internet Archive,
 * AudiobookBay and the Goldenaudiobooks / HDAudiobooks network into one page
 * (see ./relevance). This module narrows that page without asking the network
 * again:
 *
 * - one source facet per provider present on the page, labelled from the
 *   page's `SourceReport` when one exists and from the provider's own name
 *   otherwise, counted after the format filter so each option says how many
 *   rows it would show;
 * - Books / Audiobooks from the row's media, with the audio extension as the
 *   fallback for a row that predates the media field;
 * - Relevance (the input order, which SearchView already sorted with
 *   ./relevance), Title A–Z, Year newest first, Size smallest first, and
 *   Seeders most first when a row carries a count.
 *
 * Rules:
 * - A missing (`null`) year, size or seeder count, and a blank title, sort
 *   last whichever direction the field sorts in.
 * - Equal rows keep the input order, so the tie-break is relevance and the
 *   order is stable.
 * - An empty source selection means every source. A selected source that is
 *   not present on a new page is ignored, so a new query is never hidden by a
 *   filter that no longer applies; the sort and the format persist.
 * - Seeders are only offered when a row supplies them. AudiobookBay publishes
 *   no swarm counts today, so the wire type has no field yet; reading it
 *   structurally keeps the option alive for the first provider that does.
 *
 * No runtime imports: the unit tests run this module directly with
 * `node --test` (see tests/unit/search-filters.test.ts).
 */
import type { LibgenResult, SourceReport } from "../platform";

export type ResultFormat = "all" | "books" | "audiobooks";
export type ResultSort = "relevance" | "title" | "year" | "size" | "seeders";

/** What the filter bar controls. `sources` is a set kept in provider keys. */
export interface ResultFilters {
  sources: string[];
  format: ResultFormat;
  sort: ResultSort;
}

export const DEFAULT_RESULT_FILTERS: ResultFilters = {
  sources: [],
  format: "all",
  sort: "relevance",
};

export const RESULT_FORMATS: { value: ResultFormat; label: string }[] = [
  { value: "all", label: "All" },
  { value: "books", label: "Books" },
  { value: "audiobooks", label: "Audiobooks" },
];

export interface SourceFacet {
  /** Stable provider id, e.g. `libgen` or `audiobookbay`. */
  key: string;
  /** The page's report label, a provider fallback, or the raw host. */
  label: string;
  /** Rows from this source on the current merged page. */
  count: number;
}

interface SeededRow {
  seeders?: number | null;
}

const HOST_PREFIX = "host:";

/**
 * Fallback names for the providers the desk knows. A page's `SourceReport`
 * always wins; these only cover the Libgen-only page, whose report list is
 * empty, and hosts the report has no entry for.
 */
const PROVIDER_LABELS: Record<string, string> = {
  libgen: "Libgen",
  motw: "Memory of the World",
  archive: "Internet Archive",
  ipaudio: "Goldenaudiobooks / HDAudiobooks",
  audiobookbay: "AudiobookBay",
};

/**
 * Rows carry the host that answered (`libgen.li`, `archive.org`); reports
 * carry the provider id (`libgen`, `archive`). This is the one bridge between
 * them, mirroring the `PROVIDER_ID` constants in `core/src/acquisition/`.
 */
export function providerKey(source: string): string {
  const host = source.trim().toLowerCase();
  if (!host) return `${HOST_PREFIX}unknown`;
  if (/(^|\.)libgen\./.test(host)) return "libgen";
  if (/(^|\.)memoryoftheworld\.org$/.test(host)) return "motw";
  if (/(^|\.)archive\.org$/.test(host)) return "archive";
  if (/(^|\.)(goldenaudiobooks|hdaudiobooks|ipaudio)\./.test(host)) {
    return "ipaudio";
  }
  if (/(^|\.)(the)?audiobookbay\./.test(host)) return "audiobookbay";
  return `${HOST_PREFIX}${host}`;
}

function labelFor(key: string, reports: SourceReport[]): string {
  const report = reports.find((candidate) => candidate.id === key);
  if (report) return report.label;
  const fallback = PROVIDER_LABELS[key];
  if (fallback) return fallback;
  if (key.startsWith(HOST_PREFIX)) {
    const host = key.slice(HOST_PREFIX.length);
    return host === "unknown" ? "Unknown source" : host;
  }
  return key;
}

/** Same rule as `isAudioResult` in ./query, kept import-free for Node tests. */
function audioRow(result: LibgenResult): boolean {
  if (result.media !== undefined) return result.media !== "book";
  return ["audio", "mp3", "m4b", "m4a"].includes(
    result.extension.trim().toLowerCase(),
  );
}

export function matchesFormat(
  result: LibgenResult,
  format: ResultFormat,
): boolean {
  if (format === "all") return true;
  return format === "audiobooks" ? audioRow(result) : !audioRow(result);
}

export function formatLabel(format: ResultFormat): string {
  return (
    RESULT_FORMATS.find((option) => option.value === format)?.label ?? "All"
  );
}

/**
 * One facet per source on the merged page, with the row count the option
 * would show given the other active filters. `format` is the only row-level
 * filter beside the source itself, so Books/Audiobooks narrows the counts while
 * a source with no rows of that kind stays listed at 0 — the reader can see
 * why it came back empty instead of watching it disappear.
 */
export function sourceFacets(
  results: LibgenResult[],
  reports: SourceReport[] = [],
  format: ResultFormat = "all",
): SourceFacet[] {
  const present = new Map<string, number>();
  const shown = new Map<string, number>();
  // A catalogue that answered and found nothing still belongs on the strip:
  // its 0 is the honest explanation, and hiding it reads as "never asked".
  for (const report of reports) present.set(report.id, 0);
  for (const result of results) {
    const key = providerKey(result.source);
    present.set(key, (present.get(key) ?? 0) + 1);
    if (matchesFormat(result, format)) {
      shown.set(key, (shown.get(key) ?? 0) + 1);
    }
  }
  const facets = [...present.keys()].map((key) => ({
    key,
    label: labelFor(key, reports),
    count: shown.get(key) ?? 0,
  }));
  facets.sort(
    (left, right) =>
      compareText(left.label, right.label) || compareText(left.key, right.key),
  );
  return facets;
}

/**
 * The selected sources that still exist on this page, or null when every
 * source shows. A selection of sources that have all vanished is ignored
 * rather than hiding the whole new page.
 */
export function effectiveSourceKeys(
  selected: string[],
  facets: SourceFacet[],
): Set<string> | null {
  if (selected.length === 0) return null;
  const present = new Set(facets.map((facet) => facet.key));
  const kept = selected.filter((key) => present.has(key));
  return kept.length > 0 ? new Set(kept) : null;
}

/** Rows on the page that pass the format and source filters, in input order. */
export function applyResultFilters(
  results: LibgenResult[],
  filters: ResultFilters,
  facets: SourceFacet[],
): LibgenResult[] {
  const sources = effectiveSourceKeys(filters.sources, facets);
  return results.filter(
    (result) =>
      matchesFormat(result, filters.format) &&
      (sources === null || sources.has(providerKey(result.source))),
  );
}

/**
 * The next selection after toggling one source. Checking the last missing
 * source is the same as checking none ("All sources"); toggling from "All
 * sources" narrows to the one clicked, which is what a facet strip means.
 */
export function toggleSourceSelection(
  filters: ResultFilters,
  facets: SourceFacet[],
  key: string,
): ResultFilters {
  const selected = effectiveSourceKeys(filters.sources, facets);
  const next = new Set(selected ?? []);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  const allSelected = facets.length > 0 && next.size >= facets.length;
  return {
    ...filters,
    sources: next.size === 0 || allSelected ? [] : [...next],
  };
}

export interface ActiveFilterChip {
  /** `format`, or `source:<provider key>`; stable enough for a test id. */
  id: string;
  label: string;
  kind: "format" | "source";
  /** The provider key for a source chip, null for the format chip. */
  source: string | null;
}

/** Every active result filter, in the strip's own order. */
export function activeFilterChips(
  filters: ResultFilters,
  facets: SourceFacet[],
): ActiveFilterChip[] {
  const chips: ActiveFilterChip[] = [];
  if (filters.format !== "all") {
    chips.push({
      id: "format",
      label: formatLabel(filters.format),
      kind: "format",
      source: null,
    });
  }
  const sources = effectiveSourceKeys(filters.sources, facets);
  if (sources) {
    for (const facet of facets) {
      if (!sources.has(facet.key)) continue;
      chips.push({
        id: `source:${facet.key}`,
        label: facet.label,
        kind: "source",
        source: facet.key,
      });
    }
  }
  return chips;
}

/** Drop one chip's filter and leave the rest, the sort and the page alone. */
export function removeFilterChip(
  filters: ResultFilters,
  facets: SourceFacet[],
  chip: ActiveFilterChip,
): ResultFilters {
  if (chip.kind === "format") return { ...filters, format: "all" };
  if (!chip.source) return filters;
  const sources = effectiveSourceKeys(filters.sources, facets);
  const next = new Set(sources ?? []);
  next.delete(chip.source);
  return { ...filters, sources: next.size === 0 ? [] : [...next] };
}

export function isFiltered(
  filters: ResultFilters,
  facets: SourceFacet[],
): boolean {
  return (
    filters.format !== "all" ||
    effectiveSourceKeys(filters.sources, facets) !== null
  );
}

/** The active filters by name, for the honest "nothing matches" state. */
export function activeFilterLabels(
  filters: ResultFilters,
  facets: SourceFacet[],
): string[] {
  return activeFilterChips(filters, facets).map((chip) => chip.label);
}

/** `seeders` is not on the wire today; read it without a platform change. */
function seederCount(result: LibgenResult): number | null {
  const value = (result as LibgenResult & SeededRow).seeders;
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

export function hasSeederCounts(results: LibgenResult[]): boolean {
  return results.some((result) => seederCount(result) !== null);
}

export function sortOptions(
  results: LibgenResult[],
): { value: ResultSort; label: string }[] {
  const options: { value: ResultSort; label: string }[] = [
    { value: "relevance", label: "Relevance" },
    { value: "title", label: "Title, A–Z" },
    { value: "year", label: "Year, newest first" },
    { value: "size", label: "Size, smallest first" },
  ];
  if (hasSeederCounts(results)) {
    options.push({ value: "seeders", label: "Seeders, most first" });
  }
  return options;
}

/** A sort with no usable field on this page falls back to Relevance. */
export function effectiveSort(
  sort: ResultSort,
  results: LibgenResult[],
): ResultSort {
  return sort === "seeders" && !hasSeederCounts(results) ? "relevance" : sort;
}

/**
 * A stable re-order. `results` must already be in relevance order (SearchView
 * sorts the page with ./relevance before this runs); equal rows keep that
 * order, so relevance is the tie-break for every sort.
 */
export function sortResults(
  results: LibgenResult[],
  sort: ResultSort,
): LibgenResult[] {
  if (sort === "relevance") return [...results];
  const decorated = results.map((result, index) => ({ result, index }));
  decorated.sort((left, right) => {
    const order = compareResults(left.result, right.result, sort);
    return order !== 0 ? order : left.index - right.index;
  });
  return decorated.map((entry) => entry.result);
}

function compareResults(
  left: LibgenResult,
  right: LibgenResult,
  sort: ResultSort,
): number {
  switch (sort) {
    case "title": {
      const leftBlank = left.title.trim().length === 0;
      const rightBlank = right.title.trim().length === 0;
      if (leftBlank || rightBlank) {
        return leftBlank === rightBlank ? 0 : leftBlank ? 1 : -1;
      }
      return compareText(left.title, right.title);
    }
    case "year":
      return compareNumbers(left.year, right.year, -1);
    case "size":
      return compareNumbers(left.sizeBytes, right.sizeBytes, 1);
    case "seeders":
      return compareNumbers(seederCount(left), seederCount(right), -1);
    default:
      return 0;
  }
}

/** Numbers compare in `direction` (-1 descending), and a null always trails. */
function compareNumbers(
  left: number | null,
  right: number | null,
  direction: 1 | -1,
): number {
  const knownLeft =
    left !== null && Number.isFinite(left) ? left : null;
  const knownRight =
    right !== null && Number.isFinite(right) ? right : null;
  if (knownLeft === null || knownRight === null) {
    if (knownLeft === knownRight) return 0;
    return knownLeft === null ? 1 : -1;
  }
  return (knownLeft - knownRight) * direction;
}

function compareText(left: string, right: string): number {
  return left.localeCompare(right, undefined, {
    sensitivity: "base",
    numeric: true,
  });
}
