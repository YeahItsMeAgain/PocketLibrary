/**
 * The filter and sort bar over the merged search page.
 *
 * All state lives in SearchView; this component only renders controls and
 * reports the next value. The pure rules (facets, nulls last, stable ties, a
 * filtered-empty answer) live in ./filters.
 *
 * The source control is a strip of pressed/unpressed plates, not a checkbox
 * list: every option is a real button with `aria-pressed`, so a screen reader
 * hears "AudiobookBay, 3 rows, pressed" and the reader can undo it from the
 * chips below without hunting for the option again.
 */
import type { ResultFilters, ResultSort, SourceFacet } from "./filters";
import {
  RESULT_FORMATS,
  activeFilterChips,
  effectiveSourceKeys,
  formatLabel,
  isFiltered,
  removeFilterChip,
  toggleSourceSelection,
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
  const chips = activeFilterChips(filters, facets);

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
          <legend>Source</legend>
          <p
            className="search-filter-summary"
            data-testid="search-filter-source-summary"
          >
            {selected === null
              ? "All sources"
              : `${selected.size} of ${facets.length} sources`}
          </p>
          <div className="search-filter-options">
            {facets.map((facet) => (
              <button
                key={facet.key}
                type="button"
                className="search-filter-option"
                data-testid={`search-filter-source-${testIdKey(facet.key)}`}
                data-count={facet.count}
                aria-pressed={selected?.has(facet.key) ?? false}
                aria-label={`${facet.label}: ${facet.count} ${facet.count === 1 ? "row" : "rows"}`}
                onClick={() =>
                  onChange(toggleSourceSelection(filters, facets, facet.key))
                }
              >
                <span>{facet.label}</span>
                <span className="search-filter-count" aria-hidden="true">
                  {facet.count}
                </span>
              </button>
            ))}
          </div>
        </fieldset>
      ) : null}

      {chips.length > 0 ? (
        <div className="search-filter-active" data-testid="search-filter-chips">
          <span className="search-filter-active-label">Active</span>
          <ul className="search-filter-active-list">
            {chips.map((chip) => (
              <li key={chip.id}>
                <button
                  type="button"
                  className="search-filter-chip"
                  data-testid={`search-filter-chip-${testIdKey(chip.id)}`}
                  aria-label={`Remove ${chip.label} filter`}
                  onClick={() => onChange(removeFilterChip(filters, facets, chip))}
                >
                  <span>{chip.label}</span>
                  <span aria-hidden="true">×</span>
                </button>
              </li>
            ))}
          </ul>
        </div>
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
