import { useEffect, useState } from "react";

import { NEW_SHELF_WIDTH_PX } from "./window";

/** The one-time edit help, so the mode bar is quiet after the first entry. */
export const EDIT_HELP_KEY = "pocketlibrary.editHelpSeen";

/**
 * The wall's Edit bar, in the iPhone Home Screen sense: one state for changing
 * how the shelves look, entered from any case's own plate.
 *
 * The shelves themselves are the control: dragging a standing book left or
 * right leans it live, a lying band turns and slides, and every object
 * (including a behind one that the books hide) is selectable for depth or Take
 * off. The bar opens the Decorate catalogue, adds a shelf at the end of the
 * wall, and offers Done; it names no case, because the mode belongs to the
 * whole wall. The instructions are a first-run lesson, not permanent chrome.
 *
 * Add shelf lives here with Delete (not in Settings): the wall's structure is
 * changed from the wall itself. The width is the stored plan, the same number
 * Settings used to ask for; the drawn case can be narrower than the plan.
 */
export function EditShelfBar({
  addedCount,
  busy,
  canUndo,
  undoLabel,
  undoBusy,
  onAddShelf,
  onDecorate,
  onUndo,
  onExit,
}: {
  /** Pieces added this Edit session; the Decorate slot says Add another. */
  addedCount: number;
  /** The wall is already creating a shelf; the form waits. */
  busy: boolean;
  /** There is an action in the wall's Undo ledger. */
  canUndo: boolean;
  /** The action Undo would reverse, for its accessible name. */
  undoLabel: string | null;
  /** An undo is already writing; every control waits. */
  undoBusy: boolean;
  /** Append a shelf of this stored width; resolves to an error or null. */
  onAddShelf: (widthPx: number) => Promise<string | null>;
  /** Open the Decorate catalogue over the wall. */
  onDecorate: () => void;
  /** Reverse the newest wall action. */
  onUndo: () => void;
  /** Leave Edit mode and put the bar away. */
  onExit: () => void;
}) {
  const [draftWidth, setDraftWidth] = useState(String(NEW_SHELF_WIDTH_PX));
  const [adding, setAdding] = useState(false);
  const [addError, setAddError] = useState<string | null>(null);
  const width = Number(draftWidth);
  const widthValid = Number.isInteger(width) && width >= 1;
  // The prompt is a first-run lesson, not permanent chrome: it is read once,
  // when the mode is first entered, and the flag is written on that same
  // entry. Every later entry shows only the mode name and Done.
  const [showHelp] = useState(() => {
    try {
      return window.localStorage.getItem(EDIT_HELP_KEY) !== "1";
    } catch {
      return true;
    }
  });
  useEffect(() => {
    try {
      window.localStorage.setItem(EDIT_HELP_KEY, "1");
    } catch {
      // A private WebView may refuse storage; the prompt simply returns.
    }
  }, []);

  const submitShelf = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!widthValid || adding || busy) return;
    setAdding(true);
    setAddError(null);
    const error = await onAddShelf(width);
    setAdding(false);
    if (error) setAddError(error);
  };

  return (
    <div
      className="drag-hint edit-shelf-strip"
      data-testid="edit-shelf-strip"
      role="group"
      aria-label="Edit shelves"
    >
      <div className="edit-shelf-head">
        <span className="edit-shelf-label">Edit</span>
        <span className="edit-shelf-actions">
          <button
            type="button"
            className="edit-shelf-undo"
            data-testid="edit-undo"
            aria-label={undoLabel ? `Undo ${undoLabel}` : "Undo"}
            disabled={!canUndo || undoBusy}
            onClick={onUndo}
          >
            ↶ Undo
          </button>
          <button
            type="button"
            className="edit-shelf-decorate"
            data-testid="edit-decorate"
            aria-haspopup="dialog"
            onClick={onDecorate}
          >
            <span aria-hidden="true">{addedCount > 0 ? "+" : "✦"}</span>
            {addedCount > 0 ? "Add another" : "Decorate"}
          </button>
          <button
            type="button"
            className="edit-shelf-done"
            data-testid="edit-shelf-done"
            onClick={onExit}
          >
            Done
          </button>
        </span>
      </div>
      <form className="edit-shelf-add" onSubmit={submitShelf}>
        <label className="edit-shelf-add-label" htmlFor="new-shelf-width">
          New shelf
        </label>
        <input
          id="new-shelf-width"
          className="edit-shelf-add-width"
          data-testid="new-shelf-width"
          type="number"
          min={1}
          step={1}
          inputMode="numeric"
          value={draftWidth}
          aria-invalid={draftWidth !== "" && !widthValid}
          disabled={adding || busy}
          onChange={(event) => {
            setDraftWidth(event.target.value);
            setAddError(null);
          }}
        />
        <span className="edit-shelf-add-unit" aria-hidden="true">
          px
        </span>
        <button
          type="submit"
          className="edit-shelf-add-button"
          data-testid="add-shelf"
          disabled={adding || busy || !widthValid}
        >
          Add shelf
        </button>
      </form>
      {addError ? (
        <p
          className="edit-shelf-add-error"
          role="alert"
          data-testid="add-shelf-error"
        >
          {addError}
        </p>
      ) : null}
      {showHelp ? (
        <p className="edit-shelf-prompt" data-testid="edit-shelf-prompt">
          Drag a book to lean it · tap an object to move or remove it.
        </p>
      ) : null}
      {addedCount > 0 ? (
        <p className="edit-shelf-count" data-testid="edit-shelf-count">
          {addedCount} added this session
        </p>
      ) : null}
    </div>
  );
}

/**
 * The wall's mount for the Edit bar: stays out of the slot while a lift owns it.
 */
export function EditShelfPanel({
  suspended,
  addedCount,
  busy,
  canUndo,
  undoLabel,
  undoBusy,
  onAddShelf,
  onDecorate,
  onUndo,
  onExit,
}: {
  /** A lifted book owns the strip's slot; leave it to the drag strip. */
  suspended: boolean;
  addedCount: number;
  busy: boolean;
  canUndo: boolean;
  undoLabel: string | null;
  undoBusy: boolean;
  onAddShelf: (widthPx: number) => Promise<string | null>;
  onDecorate: () => void;
  onUndo: () => void;
  onExit: () => void;
}) {
  if (suspended) return null;
  return (
    <EditShelfBar
      addedCount={addedCount}
      busy={busy}
      canUndo={canUndo}
      undoLabel={undoLabel}
      undoBusy={undoBusy}
      onAddShelf={onAddShelf}
      onDecorate={onDecorate}
      onUndo={onUndo}
      onExit={onExit}
    />
  );
}
