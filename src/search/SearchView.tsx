import { useCallback, useEffect, useState } from "react";

import {
  isApiError,
  platform,
  type ApiError,
  type Download,
  type DownloadRequest,
  type LibgenResult,
  type SearchPage,
  type SearchQuery,
  type SourceReport,
} from "../platform";
import { ReportAction } from "../Diagnostics";
import { noteFailure } from "../diagnostics";
import { DownloadQueue } from "../downloads/DownloadQueue";
import {
  SEARCH_LANGUAGES,
  SEARCH_MEDIA,
  type SearchForm,
  audioSourceRule,
  downloadFormatFor,
  formatDuration,
  formatForMedia,
  formatOptions,
  hasSearchTerm,
  isAudioResult,
  loadSearchForm,
  saveSearchForm,
  searchErrorCopy,
  searchQueryFrom,
} from "./query";
import { ResultDetail } from "./ResultDetail";
import { ResultThumbnail } from "./ResultCover";
import { sortSearchResultsByRelevance } from "./relevance";
import {
  DEFAULT_RESULT_FILTERS,
  activeFilterLabels,
  applyResultFilters,
  effectiveSort,
  sortOptions,
  sortResults,
  sourceFacets,
  type ResultFilters,
} from "./filters";
import { SearchFilterBar } from "./SearchFilters";
import { useInView } from "./useResultCover";
import {
  isTorrentResult,
  previewSeconds,
  previewSupport,
  type PreviewState,
} from "./preview";
import { useAudioPreview } from "./useAudioPreview";

/** The "More" row is open when the remembered search used one of its fields. */
function hasMoreFields(form: SearchForm): boolean {
  return (
    form.media !== "books" ||
    form.yearFrom.trim().length > 0 ||
    form.yearTo.trim().length > 0 ||
    form.language.trim().length > 0 ||
    form.format.trim().length > 0
  );
}

/** "year, language and format" — a sentence, not a list of keys. */
function sentenceList(fields: string[]): string {
  if (fields.length <= 1) return fields[0] ?? "";
  return `${fields.slice(0, -1).join(", ")} and ${fields[fields.length - 1]}`;
}

function sourceStatusText(source: SourceReport): string {
  if (source.state === "failed") {
    return source.error?.trim() || "did not answer";
  }
  if (source.state === "skipped") return "was skipped";
  return source.count === 1 ? "answered · 1 row" : `answered · ${source.count} rows`;
}

function ignoredNote(source: SourceReport): string {
  const fields = source.ignored ?? [];
  const filtered = fields.filter((field) =>
    ["year", "language", "format"].includes(field),
  );
  const noAudio = fields.includes("audiobooks");
  const noBooks = fields.includes("books");
  const parts: string[] = [];
  if (filtered.length > 0) {
    parts.push(
      `${source.label} cannot use ${sentenceList(filtered)} in its own search; ${filtered.length === 1 ? "it is" : "they are"} filtered on this page.`,
    );
  }
  if (noAudio) parts.push(`${source.label} has no audiobooks.`);
  if (noBooks) parts.push(`${source.label} has no reading files.`);
  return parts.join(" ");
}

function SearchResultRow({
  result,
  onOpen,
  preview,
  onTogglePreview,
}: {
  result: LibgenResult;
  onOpen: () => void;
  preview: PreviewState | null;
  onTogglePreview: () => void;
}) {
  const author = result.authors.join("; ") || "Author unknown";
  const audio = isAudioResult(result);
  const duration = audio ? formatDuration(result.durationSeconds) : "";
  const parts =
    audio && (result.parts?.length ?? 0) > 1
      ? `${result.parts?.length} parts`
      : "";
  const support = previewSupport(result);
  const { ref, inView } = useInView<HTMLSpanElement>();
  const playing = preview?.status === "playing";
  const loading = preview?.status === "loading";
  const failed =
    preview?.status === "failed" || preview?.status === "unavailable";
  const label = playing
    ? "Stop preview"
    : loading
      ? "Preparing preview"
      : failed && preview
        ? (preview.reason ?? "Preview unavailable")
        : isTorrentResult(result)
          ? `Play ${previewSeconds(result)}-second sample`
          : "Play 45s preview";
  return (
    <li className="search-result-row">
      <button
        type="button"
        className="search-result"
        data-testid="search-result"
        onClick={onOpen}
      >
        <ResultThumbnail result={result} enabled={inView} innerRef={ref} />
        <span className="search-result-body">
          <span className="search-result-title">{result.title}</span>
          <span className="search-result-meta">
            <span>{author}</span>
            <span>{result.year ?? "Year unknown"}</span>
            <span>{audio ? "AUDIO" : result.extension.toUpperCase()}</span>
            {duration ? <span>{duration}</span> : null}
            {parts ? <span>{parts}</span> : null}
            <span>{result.sizeText || "Size unknown"}</span>
            <span className="search-result-source">{result.source}</span>
          </span>
        </span>
      </button>
      {audio ? (
        support.available ? (
          <button
            type="button"
            className="search-preview"
            data-testid="preview-toggle"
            data-state={loading ? "loading" : playing ? "playing" : "idle"}
            aria-pressed={playing}
            aria-label={label}
            title={label}
            onClick={onTogglePreview}
            disabled={loading}
          >
            <span aria-hidden="true">
              {loading ? "…" : playing ? "■" : "▶"}
            </span>
            <span className="visually-hidden">{label}</span>
          </button>
        ) : (
          <button
            type="button"
            className="search-preview search-preview-none"
            data-testid="preview-none"
            aria-label={`No preview — ${support.reason}`}
            title={`No preview — ${support.reason}`}
            disabled
          >
            <span aria-hidden="true">▶</span>
            <span className="visually-hidden">
              No preview — {support.reason}
            </span>
          </button>
        )
      ) : null}
    </li>
  );
}

interface SearchViewProps {
  onBack: () => void;
  downloads: Download[];
  onRefreshDownloads: () => Promise<Download[]>;
}

export function SearchView({
  onBack,
  downloads,
  onRefreshDownloads,
}: SearchViewProps) {
  const [form, setForm] = useState<SearchForm>(loadSearchForm);
  const [advanced, setAdvanced] = useState(() => hasMoreFields(loadSearchForm()));
  const [submitted, setSubmitted] = useState<SearchQuery | null>(null);
  const [pageData, setPageData] = useState<SearchPage | null>(null);
  const [selected, setSelected] = useState<LibgenResult | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [busy, setBusy] = useState(false);
  const [resultFilters, setResultFilters] =
    useState<ResultFilters>(DEFAULT_RESULT_FILTERS);
  const preview = useAudioPreview();

  const update = <K extends keyof SearchForm>(
    field: K,
    value: SearchForm[K],
  ) => setForm((current) => ({ ...current, [field]: value }));

  const updateMedia = (media: SearchForm["media"]) =>
    setForm((current) => ({
      ...current,
      media,
      format: formatForMedia(current.format, media),
    }));

  const downloadFor = (result: LibgenResult) =>
    downloads.find(
      (download) => download.md5.toLowerCase() === result.md5.toLowerCase(),
    ) ?? null;

  const enqueue = async (result: LibgenResult) => {
    const format = downloadFormatFor(result);
    if (!format) {
      setError({
        code: "unsupported_format",
        message: `Pocket Library reads EPUB and PDF only. This edition is a ${result.extension.toUpperCase()} file.`,
      });
      return;
    }
    // Audio rows use their keys and links directly: `ia:<identifier>` resolves
    // through the metadata URL, and an ipaudio row's mirrors are its parts in
    // listening order. Book rows keep the ads.php preference.
    const mirrorUrls = isAudioResult(result)
      ? result.mirrors.map((link) => link.url)
      : result.mirrors
          .filter((link) => link.url.includes("ads.php"))
          .map((link) => link.url);
    const request: DownloadRequest = {
      md5: result.md5,
      title: result.title,
      authors: result.authors,
      year: result.year,
      format,
      source: result.source,
      mirrorUrls:
        mirrorUrls.length > 0
          ? mirrorUrls
          : result.mirrors.map((link) => link.url),
      coverUrl: result.coverUrl,
    };
    try {
      await platform.enqueueDownload(request);
      await onRefreshDownloads().catch(() => {});
    } catch (rejection) {
      noteFailure();
      setError(
        isApiError(rejection)
          ? rejection
          : {
              code: "unknown",
              message: "The download could not be queued.",
            },
      );
    }
  };

  const cancelDownload = async (download: Download) => {
    try {
      await platform.cancelDownload(download.id);
      await onRefreshDownloads();
    } catch {
      // The next poll corrects the row.
    }
  };

  const retryDownload = async (download: Download) => {
    try {
      await platform.retryDownload(download.id);
      await onRefreshDownloads();
    } catch {
      // The next poll corrects the row.
    }
  };

  const runSearch = useCallback(
    async (query: SearchQuery) => {
      setBusy(true);
      setError(null);
      setSelected(null);
      try {
        const next = await platform.searchCatalog(query);
        // The catalogues answer in their own order; the desk shows them by
        // relevance, with the provider order as the tie-break.
        setPageData({
          ...next,
          results: sortSearchResultsByRelevance(next.results, query),
        });
        setSubmitted(query);
      } catch (rejection) {
        setPageData(null);
        noteFailure();
        setError(
          isApiError(rejection)
            ? rejection
            : {
                code: "unknown",
                message: "The front desk could not be reached.",
              },
        );
      } finally {
        setBusy(false);
      }
    },
    [],
  );

  const submit = (event?: { preventDefault: () => void }) => {
    event?.preventDefault();
    if (!hasSearchTerm(form) || busy) return;
    saveSearchForm(form);
    void runSearch(searchQueryFrom(form, 1));
  };

  const turnPage = (nextPage: number) => {
    if (!submitted || busy || nextPage < 1) return;
    void runSearch({ ...submitted, page: nextPage });
  };

  useEffect(() => {
    if (!selected) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        preview.stop();
        setSelected(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, preview]);

  const canSearch = hasSearchTerm(form) && !busy;
  const total = pageData?.total ?? 0;
  const unsupportedRows = pageData?.unsupportedRows ?? 0;
  const hasNextPage =
    pageData !== null &&
    (pageData.totalIsExact
      ? pageData.page * pageData.perPage < total
      : pageData.rowsReturned === pageData.perPage);
  const hiddenByFilters =
    pageData !== null && pageData.filtersApplied
      ? Math.max(0, pageData.onPageBeforeFilters - pageData.results.length)
      : 0;
  // The filter bar works on the merged page that just arrived: no new search.
  // Source facets and counts describe the page; the sort keeps relevance as
  // the tie-break because pageData.results is already in relevance order.
  const pageResults = pageData?.results ?? [];
  // Counts answer "what would this source show under the current format",
  // because the format radio is the only other row-level filter.
  const facets = pageData
    ? sourceFacets(pageResults, pageData.sources, resultFilters.format)
    : [];
  const effectiveResultSort = effectiveSort(resultFilters.sort, pageResults);
  const barFilters = { ...resultFilters, sort: effectiveResultSort };
  const visibleResults = pageData
    ? sortResults(
        applyResultFilters(pageResults, resultFilters, facets),
        effectiveResultSort,
      )
    : [];
  const shownResults = visibleResults.length;
  const failedSources =
    pageData?.sources.filter((source) => source.state === "failed") ?? [];
  const mergedCatalogues =
    pageData?.sources.some(
      (source) => source.id === "motw" && source.state === "ok",
    ) ?? false;
  // An audio answer has no book catalogue in it. Naming the three audio
  // providers instead of only the first two keeps a real AudiobookBay reply
  // from being labelled as a Libgen answer.
  const audioOnly =
    pageData !== null && pageData.sources.length > 0
      ? pageData.sources.every((source) =>
          ["archive", "ipaudio", "audiobookbay"].includes(source.id),
        )
      : submitted?.media === "audio";
  const wantsAudio = form.media !== "books";
  const showPager =
    pageData !== null && (pageData.page > 1 || hasNextPage);
  const clearFilters = () => {
    if (busy) return;
    const next = {
      ...form,
      media: "books" as const,
      format: "",
      language: "",
      yearFrom: "",
      yearTo: "",
    };
    setForm(next);
    if (hasSearchTerm(next)) {
      saveSearchForm(next);
      void runSearch(searchQueryFrom(next, 1));
    }
  };
  // The result filters only touch the page already on screen; clearing them
  // never runs a search and keeps the reader's chosen sort.
  const clearResultFilters = () =>
    setResultFilters((current) => ({
      ...current,
      sources: [],
      format: "all",
    }));
  const pager = pageData && showPager ? (
    <nav className="search-pager" aria-label="Result pages">
      <button
        type="button"
        className="secondary-action"
        data-testid="search-prev"
        disabled={busy || pageData.page <= 1}
        onClick={() => turnPage(pageData.page - 1)}
      >
        Previous
      </button>
      <span data-testid="search-page">Page {pageData.page}</span>
      <button
        type="button"
        className="secondary-action"
        data-testid="search-next"
        disabled={busy || !hasNextPage}
        onClick={() => turnPage(pageData.page + 1)}
      >
        Next
      </button>
    </nav>
  ) : null;

  return (
    <main
      id="library-main"
      className="search-view search-main"
      data-testid="search-view"
    >
      <section className="search-card">
        <button
          type="button"
          className="settings-back"
          data-testid="search-back"
          onClick={onBack}
        >
          <span aria-hidden="true">←</span> Back to shelf
        </button>
        <p className="kicker">The Acquisition Desk</p>
        <h2>Search books and audiobooks</h2>
        <div className="rule" aria-hidden="true">
          <span>❧</span>
        </div>
        <p className="search-intro">
          Libgen, the Internet Archive, AudiobookBay and the Goldenaudiobooks /
          HDAudiobooks network, in one search. A title or author is matched at
          Open Library first, so the desk asks for that book's editions instead
          of every file that repeats the word. Give a title, an author, or
          both, then narrow the answer with More options. Each source lists
          anything it cannot filter itself.
        </p>

        <form className="search-form" onSubmit={submit}>
          <div className="search-primary-row">
            <label className="search-field">
              <span>Title contains</span>
              <input
                id="search-title"
                data-testid="search-title"
                value={form.title}
                autoComplete="off"
                onChange={(event) => update("title", event.target.value)}
              />
            </label>
            <label className="search-field">
              <span>Written by</span>
              <input
                id="search-author"
                data-testid="search-author"
                value={form.author}
                autoComplete="off"
                onChange={(event) => update("author", event.target.value)}
              />
            </label>
          </div>

          <button
            type="button"
            className="search-advanced-toggle"
            data-testid="search-advanced-toggle"
            aria-expanded={advanced}
            aria-controls="search-more"
            onClick={() => setAdvanced((open) => !open)}
          >
            {advanced ? "Fewer options" : "More options"}
            <span aria-hidden="true">{advanced ? " ▴" : " ▾"}</span>
          </button>

          <div className="search-advanced" id="search-more" hidden={!advanced}>
            <label className="search-field">
              <span>Published after</span>
              <input
                data-testid="search-year-from"
                inputMode="numeric"
                value={form.yearFrom}
                onChange={(event) => update("yearFrom", event.target.value)}
              />
            </label>
            <label className="search-field">
              <span>Published before</span>
              <input
                data-testid="search-year-to"
                inputMode="numeric"
                value={form.yearTo}
                onChange={(event) => update("yearTo", event.target.value)}
              />
            </label>
            <label className="search-field">
              <span>Written in</span>
              <select
                data-testid="search-language"
                value={form.language}
                onChange={(event) => update("language", event.target.value)}
              >
                <option value="">Any language</option>
                {SEARCH_LANGUAGES.map((language) => (
                  <option key={language} value={language}>
                    {language}
                  </option>
                ))}
              </select>
            </label>
            <label className="search-field">
              <span>File is</span>
              <select
                data-testid="search-format"
                value={form.format}
                onChange={(event) => update("format", event.target.value)}
              >
                {formatOptions(form.media).map((format) => (
                  <option key={format.value || "any"} value={format.value}>
                    {format.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="search-field search-field-wide">
              <span>I am looking for</span>
              <select
                data-testid="search-media"
                value={form.media}
                onChange={(event) =>
                  updateMedia(event.target.value as SearchForm["media"])
                }
              >
                {SEARCH_MEDIA.map((media) => (
                  <option key={media.value} value={media.value}>
                    {media.label}
                  </option>
                ))}
              </select>
            </label>
          </div>

          {wantsAudio ? (
            <p className="search-rule" data-testid="search-audio-rule">
              A narration must run at least 20 minutes; when a source cannot
              report its length, an item under 20 MB is still too small. A row
              with neither number is shown, but lower.
            </p>
          ) : null}

          <button
            type="submit"
            className="primary-action search-submit"
            data-testid="search-submit"
            disabled={!canSearch}
          >
            {busy ? "Searching the catalogues…" : "Search the catalogues"}
          </button>
        </form>

        {error ? (
          <div className="search-state" data-testid="search-error" role="alert">
            <h3>{searchErrorCopy(error).title}</h3>
            <p>{searchErrorCopy(error).body}</p>
            <button
              type="button"
              className="secondary-action"
              data-testid="search-retry"
              onClick={() => submit()}
              disabled={!canSearch}
            >
              Try again
            </button>
            <ReportAction testId="search-report" label="Report" />
          </div>
        ) : null}

        {!error && pageData && pageData.results.length === 0 ? (
          <>
            <div className="search-state" data-testid="search-empty">
              <h3>
                {unsupportedRows > 0 && pageData.onPageBeforeFilters === 0
                  ? "No EPUB or PDF on this page"
                  : total === 0
                    ? "No files found"
                    : audioOnly
                      ? "No audiobooks on this page"
                      : "0 matches on this page"}
              </h3>
              <p>
                {total === 0 && unsupportedRows === 0
                  ? "The catalogues answered honestly: nothing matches that search."
                  : hiddenByFilters > 0
                    ? `${hiddenByFilters} of ${pageData.onPageBeforeFilters} rows on this page were hidden by your filters.${unsupportedRows > 0 ? ` ${unsupportedRows} more were not EPUB or PDF.` : ""}`
                    : unsupportedRows > 0
                      ? `${unsupportedRows} of ${pageData.rowsReturned} rows on this page are not EPUB or PDF, so there is nothing to show here.${hasNextPage ? " Try the next page." : ""}`
                      : pageData.page > 1
                        ? "The catalogues listed more files, but this page arrived empty. Turn back a page."
                        : "The catalogues listed more files, but this page arrived empty."}
              </p>
              {pageData.filtersApplied ? (
                <button
                  type="button"
                  className="secondary-action"
                  data-testid="search-clear-filters"
                  onClick={clearFilters}
                  disabled={busy}
                >
                  Clear media, format, language and year filters
                </button>
              ) : null}
            </div>
            {pager}
          </>
        ) : null}

        {!error && pageData && pageData.results.length > 0 ? (
          <section className="search-results" aria-labelledby="results-heading">
            <div className="search-summary">
              <h3 id="results-heading">Front desk ledger</h3>
              <p data-testid="search-counts">
                <strong>{total}</strong>{" "}
                {pageData.totalIsExact ? "files" : "or more files"}{" "}
                {audioOnly
                  ? "at Internet Archive and the audiobook network"
                  : mergedCatalogues
                    ? "across Libgen and Memory of the World"
                    : "at Libgen"}{" "}
                · {shownResults} shown on this page
                {hiddenByFilters > 0
                  ? ` · ${hiddenByFilters} hidden by your filters`
                  : ""}
                {unsupportedRows > 0
                  ? ` · ${unsupportedRows} non-EPUB/PDF hidden`
                  : ""}
                {" · "}
                answered by {pageData.sourceMirror}
              </p>
              {pageData.sources.length > 0 ? (
                <ul
                  className="search-sources"
                  data-testid="search-sources"
                  aria-label="Sources"
                >
                  {pageData.sources.map((source) => (
                    <li
                      key={source.id}
                      data-testid={`source-status-${source.id}`}
                      data-state={source.state}
                    >
                      <strong>{source.label}</strong>
                      <span>{sourceStatusText(source)}</span>
                      {ignoredNote(source) ? (
                        <span
                          className="search-source-ignored"
                          data-testid="source-ignored"
                        >
                          {ignoredNote(source)}
                        </span>
                      ) : null}
                      {audioSourceRule(source.id) &&
                      source.state === "ok" ? (
                        <span className="search-source-rule">
                          {audioSourceRule(source.id)}
                        </span>
                      ) : null}
                    </li>
                  ))}
                </ul>
              ) : null}
              {failedSources.length > 0 ? (
                <p data-testid="search-source-note" role="status">
                  {failedSources.map((source) => source.label).join(" and ")}{" "}
                  did not answer. Showing what the other catalogue returned.
                </p>
              ) : null}
            </div>
            <SearchFilterBar
              filters={barFilters}
              facets={facets}
              sorts={sortOptions(pageResults)}
              shown={shownResults}
              total={pageResults.length}
              onChange={setResultFilters}
              onClear={clearResultFilters}
            />
            {shownResults === 0 ? (
              <div
                className="search-state search-filtered-empty"
                data-testid="search-filtered-empty"
                role="status"
              >
                <h3>No results match these filters</h3>
                <p>
                  Active filters:{" "}
                  <strong>
                    {activeFilterLabels(barFilters, facets).join(" · ")}
                  </strong>
                  . {pageResults.length} results arrived on this page; the
                  search found them, the filters hid them.
                </p>
                <button
                  type="button"
                  className="search-filter-clear"
                  data-testid="search-filtered-clear"
                  onClick={clearResultFilters}
                >
                  Clear filters
                </button>
              </div>
            ) : (
              <ul className="search-list">
                {visibleResults.map((result) => (
                  <SearchResultRow
                    key={result.md5}
                    result={result}
                    onOpen={() => {
                      preview.stop();
                      setSelected(result);
                    }}
                    preview={
                      preview.state?.key === result.md5 ? preview.state : null
                    }
                    onTogglePreview={() => preview.toggle(result)}
                  />
                ))}
              </ul>
            )}
            {pager}
          </section>
        ) : null}

        {!error && !pageData ? (
          <p className="search-idle" data-testid="search-idle">
            This desk searches Libgen for reading files, and Internet Archive,
            AudiobookBay and the Goldenaudiobooks / HDAudiobooks network for
            narrations. A title or an author is enough; open More options to add
            a year, language, format or media kind. Every search is one tap,
            never a background crawl.
          </p>
        ) : null}
      </section>

      <DownloadQueue
        downloads={downloads}
        onCancel={(download) => void cancelDownload(download)}
        onRetry={(download) => void retryDownload(download)}
      />

      {selected ? (
        <ResultDetail
          result={selected}
          download={downloadFor(selected)}
          onClose={() => {
            preview.stop();
            setSelected(null);
          }}
          onDownload={() => void enqueue(selected)}
          onCancel={() => {
            const download = downloadFor(selected);
            if (download) void cancelDownload(download);
          }}
          onRetry={() => {
            const download = downloadFor(selected);
            if (download) void retryDownload(download);
          }}
        />
      ) : null}
    </main>
  );
}
