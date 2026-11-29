/**
 * The filter and sort bar over the merged search page.
 *
 * All state lives in SearchView; this component only renders controls and
 * reports the next value. The pure rules (facets, nulls last, stable ties, a
 * filtered-empty answer) live in ./filters.
 */
import type { ResultFilters, ResultSort, SourceFacet } from "./filters";
import {
  RESULT_FORMATS,
  effectiveSourceKeys,
  formatLabel,
  isFiltered,
} from "./filters";
import "./search-filters.css";

interface SearchFilterBarProps {
  filters: ResultFilters;
  facets: SourceFacet[];
  sorts: { value: ResultSort; label: string }[];
  shown: number;
  total: number;
  onChange: (filters: ResultFilters) => void;
  onClear: () => void;
}

/** A test-id-safe fragment for a provider key (`host:example.com` included). */
function testIdKey(key: string): string {
  return key.replace(/[^a-z0-9]+/gi, "-").replace(/^-|-$/g, "");
}

export function SearchFilterBar({
  filters,
  facets,
  sorts,
  shown,
  total,
  onChange,
  onClear,
}: SearchFilterBarProps) {
  const selected = effectiveSourceKeys(filters.sources, facets);
  const filtered = isFiltered(filters, facets);

  const toggleSource = (key: string) => {
    const next = new Set(selected ?? []);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    // Checking every source is the same as checking none; keep the strip and
    // the "Clear filters" affordance honest.
    onChange({
      ...filters,
      sources: next.size === facets.length ? [] : [...next],
    });
  };

  return (
    <section
      className="search-filter-bar"
      data-testid="search-filters"
      aria-label="Filter and sort results"
    >
      <div className="search-filter-top">
        <fieldset className="search-filter-group search-filter-format">
          <legend>Format</legend>
          <div className="search-filter-options">
            {RESULT_FORMATS.map((option) => (
              <label className="search-filter-choice" key={option.value}>
                <input
                  type="radio"
                  name="search-result-format"
                  value={option.value}
                  data-testid={`search-filter-format-${option.value}`}
                  checked={filters.format === option.value}
                  onChange={() =>
                    onChange({ ...filters, format: option.value })
                  }
                />
                <span>{option.label}</span>
              </label>
            ))}
          </div>
        </fieldset>

        <label className="search-filter-sort">
          <span>Sort</span>
          <select
            data-testid="search-sort"
            value={filters.sort}
            onChange={(event) =>
              onChange({
                ...filters,
                sort: event.target.value as ResultSort,
              })
            }
          >
            {sorts.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      {facets.length > 1 ? (
        <fieldset className="search-filter-group search-filter-sources">
          <legend>Sources</legend>
          <div className="search-filter-options">
            {facets.map((facet) => (
              <label className="search-filter-choice" key={facet.key}>
                <input
                  type="checkbox"
                  data-testid={`search-filter-source-${testIdKey(facet.key)}`}
                  checked={selected?.has(facet.key) ?? false}
                  onChange={() => toggleSource(facet.key)}
                />
                <span>
                  {facet.label}
                  <span className="search-filter-count"> {facet.count}</span>
                </span>
              </label>
            ))}
          </div>
        </fieldset>
      ) : null}

      <div className="search-filter-status">
        <p data-testid="search-showing" role="status">
          Showing <strong>{shown}</strong> of {total} results on this page
          {filters.format !== "all" ? ` · ${formatLabel(filters.format)}` : ""}
        </p>
        {filtered ? (
          <button
            type="button"
            className="search-filter-clear"
            data-testid="search-clear-result-filters"
            onClick={onClear}
          >
            Clear filters
          </button>
        ) : null}
      </div>
    </section>
  );
}
