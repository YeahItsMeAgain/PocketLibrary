/**
 * The app's own popover for a text selection: pick a highlight colour, or
 * start a note.
 *
 * Android shows its own Copy / Select all / Share menu over any selection in a
 * WebView, and it lands on top of this one. Both cannot win, and this one is the
 * one that does something a reader of this app wants, so the page suppresses the
 * system menu while a selection is being turned into a highlight (see
 * `suppressSystemSelectionMenu`). The system menu is not hidden for good: it is
 * restored the moment this popover closes, so selecting text to copy still
 * works wherever no draft exists.
 */
/** One of the reader's highlight colours, as `annotations.ts` defines them. */
export interface HighlightColour {
  name: string;
  colour: string;
}

export interface SelectionPopoverProps {
  quote: string;
  left: number;
  top: number;
  colours: readonly HighlightColour[];
  onHighlight: (colour: string) => void;
  onNote: () => void;
}

/** The highlight/note popover for the current selection. */
export function SelectionPopover({
  quote,
  left,
  top,
  colours,
  onHighlight,
  onNote,
}: SelectionPopoverProps) {
  return (
    <div
      className="reader-selection-pop"
      role="dialog"
      aria-label="Highlight selection"
      data-testid="reader-selection-popover"
      style={{ left, top }}
    >
      <span className="reader-selection-quote" aria-hidden="true">
        “{quote.slice(0, 42)}
        {quote.length > 42 ? "…" : ""}”
      </span>
      <div className="reader-swatches">
        {colours.map((entry) => (
          <button
            key={entry.colour}
            type="button"
            className="reader-swatch"
            style={{ background: entry.colour }}
            data-testid={`reader-highlight-${entry.name.toLowerCase()}`}
            aria-label={`Highlight ${entry.name}`}
            title={entry.name}
            onClick={() => onHighlight(entry.colour)}
          />
        ))}
        <button
          type="button"
          className="reader-note-action"
          data-testid="reader-add-note"
          onClick={onNote}
        >
          Note
        </button>
      </div>
    </div>
  );
}

export interface AnnotationPopoverProps {
  /** The saved highlight's text, or null when its locator cannot be read. */
  highlight: string | null;
  note: string | null;
  /** The colour it already carries, for `aria-pressed` on the swatches. */
  colour: string;
  colours: readonly HighlightColour[];
  onRecolour: (colour: string) => void;
  onEditNote: () => void;
  onDelete: () => void;
  onClose: () => void;
}

/** The actions for an existing highlight: recolour, note, delete. */
export function AnnotationPopover({
  highlight,
  note,
  colour,
  colours,
  onRecolour,
  onEditNote,
  onDelete,
  onClose,
}: AnnotationPopoverProps) {
  return (
    <div
      className="reader-annotation-pop"
      role="dialog"
      aria-label="Highlight actions"
      data-testid="reader-annotation-popover"
    >
      <div className="reader-annotation-summary">
        <p>{highlight ?? "Saved highlight"}</p>
        {note ? (
          <p className="reader-annotation-note" data-testid="reader-active-note">
            {note}
          </p>
        ) : null}
      </div>
      <div className="reader-swatches">
        {colours.map((entry) => (
          <button
            key={entry.colour}
            type="button"
            className="reader-swatch"
            style={{ background: entry.colour }}
            aria-pressed={colour === entry.colour}
            data-testid={`reader-recolour-${entry.name.toLowerCase()}`}
            aria-label={`Colour ${entry.name}`}
            onClick={() => onRecolour(entry.colour)}
          />
        ))}
        <button
          type="button"
          className="reader-note-action"
          data-testid="reader-edit-note"
          onClick={onEditNote}
        >
          {note ? "Edit note" : "Add note"}
        </button>
        <button
          type="button"
          className="reader-note-action reader-delete-action"
          data-testid="reader-delete-annotation"
          onClick={onDelete}
        >
          Delete
        </button>
        <button
          type="button"
          className="reader-pop-close"
          aria-label="Close highlight actions"
          data-testid="reader-annotation-close"
          onClick={onClose}
        >
          ×
        </button>
      </div>
    </div>
  );
}
