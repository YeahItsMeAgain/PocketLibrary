/**
 * The app's own popover for a text selection: copy, pick a highlight colour,
 * start a note, or look one word up (Define, enabled for single words).
 *
 * Android's own Copy / Select all / Share menu is suppressed for the reader:
 * `NoSelectionToolbar` on the Kotlin side swaps WebView's floating action mode
 * for a no-op one, which keeps the selection and its drag handles. This popover
 * is therefore the only menu, which is why it carries Copy — selecting book text
 * to keep still has to work. Text fields (the note box, the search field) are
 * exempted there by WebView's own hit test and keep the native menu.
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
  /** The single word this selection can be looked up as, or null for a phrase. */
  defineWord: string | null;
  onHighlight: (colour: string) => void;
  onCopy: () => void;
  onNote: () => void;
  onDefine: () => void;
}

/** The highlight/note popover for the current selection. */
export function SelectionPopover({
  quote,
  left,
  top,
  colours,
  defineWord,
  onHighlight,
  onCopy,
  onNote,
  onDefine,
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
      </div>
      <div className="reader-selection-actions">
        <button
          type="button"
          className="reader-note-action"
          data-testid="reader-define-selection"
          disabled={defineWord === null}
          title={
            defineWord === null
              ? "Select one word to look it up"
              : `Look up “${defineWord}”`
          }
          onClick={onDefine}
        >
          Define
        </button>
        <button
          type="button"
          className="reader-note-action"
          data-testid="reader-copy-selection"
          onClick={onCopy}
        >
          Copy
        </button>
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
