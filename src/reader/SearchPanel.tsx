/**
 * The Find panel: a field, a running count, and a list of hits to jump to.
 *
 * Kept out of `EpubReader` so the reader stays inside its size budget, and
 * because a search is a self-contained surface: it owns no reader state beyond
 * the query and which hit is current.
 */
import type { SearchState } from "./useBookSearch";

export interface SearchPanelProps {
  state: SearchState;
  onChange: (query: string) => void;
  onJump: (index: number) => void;
}

export function SearchPanel({ state, onChange, onJump }: SearchPanelProps) {
  const count = state.results.length;
  const status = state.running
    ? `Searching… ${Math.round(state.progress * 100)}%`
    : count === 0
      ? state.query
        ? "No matches"
        : ""
      : `${count} match${count === 1 ? "" : "es"}`;
  return (
    <div className="reader-search" data-testid="reader-search-panel">
      <label className="reader-search-field">
        <span className="reader-search-glyph" aria-hidden="true">
          ⌕
        </span>
        <input
          type="search"
          className="reader-search-input"
          data-testid="reader-search-input"
          placeholder="Find in this book"
          aria-label="Find in this book"
          value={state.query}
          autoFocus
          onChange={(event) => onChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && count > 0) {
              event.preventDefault();
              const next = (state.active + 1) % count;
              onJump(next);
            }
          }}
        />
      </label>
      {status ? (
        <p className="reader-search-status" data-testid="reader-search-status">
          {status}
        </p>
      ) : null}
      {count > 0 ? (
        <ol className="reader-search-hits" data-testid="reader-search-hits">
          {state.results.map((hit, index) => (
            <li key={`${hit.cfi}:${index}`}>
              <button
                type="button"
                className="reader-search-hit"
                data-testid="reader-search-hit"
                data-active={index === state.active ? "true" : "false"}
                onClick={() => onJump(index)}
              >
                <span className="reader-search-excerpt">
                  {hit.excerpt || "Match"}
                </span>
                {hit.label ? (
                  <small className="reader-search-where">{hit.label}</small>
                ) : null}
              </button>
            </li>
          ))}
        </ol>
      ) : null}
    </div>
  );
}
