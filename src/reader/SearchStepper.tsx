/**
 * The on-page stepper for a running search: "3 of 12" with ‹ and ›.
 *
 * The Find desk is where a search starts, but stepping through the hits is
 * something you do while reading, so the arrows belong on the page. Shown only
 * while there is a query with hits; closing it ends the search.
 */
export interface SearchStepperProps {
  query: string;
  count: number;
  active: number;
  onStep: (delta: number) => void;
  onClose: () => void;
}

export function SearchStepper({
  query,
  count,
  active,
  onStep,
  onClose,
}: SearchStepperProps) {
  // `active` is -1 before the first jump; show "–" rather than "0 of n".
  const position = active < 0 ? "–" : String(active + 1);
  return (
    <div className="reader-search-stepper" data-testid="reader-search-stepper">
      <span className="reader-search-stepper-query" title={query}>
        {query}
      </span>
      <span
        className="reader-search-stepper-count"
        data-testid="reader-search-stepper-count"
        aria-live="polite"
      >
        {position} of {count}
      </span>
      <button
        type="button"
        className="reader-search-stepper-step"
        data-testid="reader-search-prev"
        aria-label="Previous match"
        disabled={count === 0}
        onClick={() => onStep(-1)}
      >
        ‹
      </button>
      <button
        type="button"
        className="reader-search-stepper-step"
        data-testid="reader-search-next"
        aria-label="Next match"
        disabled={count === 0}
        onClick={() => onStep(1)}
      >
        ›
      </button>
      <button
        type="button"
        className="reader-search-stepper-close"
        data-testid="reader-search-close"
        aria-label="End search"
        onClick={onClose}
      >
        ✕
      </button>
    </div>
  );
}
