import { useEffect, useState } from "react";

import { measuredBoardWidthPx, revealLastShelf } from "./window";

/** The one-time edit help, so the mode bar is quiet after the first entry. */
export const EDIT_HELP_KEY = "pocketlibrary.editHelpSeen";

/**
 * The wall's Edit bar, in the iPhone Home Screen sense: one state for changing
 * how the shelves look, entered from the wall's global Edit pill.
 *
 * The shelves themselves are the control: dragging a standing book left or
 * right leans it live, lifting a book up and dropping it on another stacks
 * it, a lying band turns and slides, and every object (including a behind
 * one that the books hide) is selectable for depth or Take off. The bar
 * opens the Decorate catalogue, adds a shelf at the end of the wall, and
 * offers Done; it names no case, because the mode belongs to the whole
 * wall. The instructions are a first-run lesson, not permanent chrome.
 * Undo lives on the transient toast after an action, never here.
 *
 * Add and Remove shelf live here as one labelled pair (not in Settings):
 * the wall's structure is changed from the wall itself. A plain tap adds a
 * shelf at the width the board is actually drawn at right now — the reader
 * never picks a px number — falling back to the phone default before layout
 * has run. Remove arms the wall's boards: each case's plate then says
 * whether it may go, and the dock itself holds the prompt, the spoken
 * reason for a shelf that may not, and the confirmation.
 */
export function EditShelfBar({
  addedCount,
  busy,
  removeArmed,
  removeConfirming,
  removeReason,
  onAddShelf,
  onDecorate,
  onExit,
  onRemoveToggle,
  onRemoveCancel,
  onRemoveConfirm,
  onRemoveKeep,
}: {
  /** Pieces added this Edit session; the Decorate slot says Add another. */
  addedCount: number;
  /** The wall is already creating a shelf; the button waits. */
  busy: boolean;
  /** Remove shelf is armed: the boards wear their plates. */
  removeArmed: boolean;
  /** A tapped empty shelf awaits its confirmation in the dock. */
  removeConfirming: boolean;
  /** The last muted plate's spoken reason, or null. */
  removeReason: string | null;
  /** Append a shelf of this stored width; resolves to an error or null. */
  onAddShelf: (widthPx: number) => Promise<string | null>;
  /** Open the Decorate catalogue over the wall. */
  onDecorate: () => void;
  /** Leave Edit mode and put the bar away. */
  onExit: () => void;
  /** Arm or disarm Remove shelf. */
  onRemoveToggle: () => void;
  /** Disarm targeting and put the prompt away. */
  onRemoveCancel: () => void;
  /** Commit the confirmed shelf's removal. */
  onRemoveConfirm: () => void;
  /** Keep the confirmed shelf; stay in targeting. */
  onRemoveKeep: () => void;
}) {
  const [adding, setAdding] = useState(false);
  const [addError, setAddError] = useState<string | null>(null);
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

  const addShelf = async () => {
    if (adding || busy) return;
    setAdding(true);
    setAddError(null);
    const error = await onAddShelf(measuredBoardWidthPx());
    setAdding(false);
    if (error) {
      setAddError(error);
    } else {
      revealLastShelf();
    }
  };

  return (
    <div
      className="drag-hint edit-shelf-strip"
      data-testid="edit-shelf-strip"
      role="group"
      aria-label="Edit shelves"
    >
      <div className="edit-shelf-head">
        <span className="edit-shelf-label">EDITING THE WALL</span>
        <span className="edit-shelf-actions">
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
      <div className="edit-shelf-shelves">
        <span className="edit-shelf-shelves-label">SHELVES</span>
        <span className="edit-shelf-shelves-actions">
          <button
            type="button"
            className="edit-shelf-shelf-button"
            data-testid="add-shelf"
            disabled={adding || busy}
            onClick={() => void addShelf()}
          >
            ＋ Add shelf
          </button>
          <button
            type="button"
            className="edit-shelf-shelf-button"
            data-testid="remove-shelf"
            aria-pressed={removeArmed}
            disabled={removeConfirming}
            onClick={onRemoveToggle}
          >
            − Remove shelf
          </button>
        </span>
      </div>
      {removeConfirming ? (
        <>
          <p
            className="edit-shelf-remove-prompt"
            data-testid="remove-shelf-confirm-prompt"
            role="status"
          >
            Remove this shelf? It's empty.
          </p>
          <div className="edit-shelf-remove-actions">
            <button
              type="button"
              className="edit-shelf-remove-confirm"
              data-testid="remove-shelf-confirm"
              onClick={onRemoveConfirm}
            >
              Remove shelf
            </button>
            <button
              type="button"
              className="edit-shelf-remove-keep"
              data-testid="remove-shelf-keep"
              onClick={onRemoveKeep}
            >
              Keep it
            </button>
          </div>
        </>
      ) : removeArmed ? (
        <div className="edit-shelf-remove-row">
          <p
            className="edit-shelf-remove-prompt"
            data-testid="remove-shelf-prompt"
            role="status"
          >
            {removeReason ?? "Tap an empty shelf to remove it."}
          </p>
          <button
            type="button"
            className="edit-shelf-remove-cancel"
            data-testid="remove-shelf-cancel"
            onClick={onRemoveCancel}
          >
            Cancel
          </button>
        </div>
      ) : null}
      {addError ? (
        <p
          className="edit-shelf-add-error"
          role="alert"
          data-testid="add-shelf-error"
        >
          {addError}
        </p>
      ) : null}
      {showHelp && !removeArmed ? (
        <p className="edit-shelf-prompt" data-testid="edit-shelf-prompt">
          You're editing the whole wall. Drag a book to lean it ·
          Decorate adds pieces · Shelves adds or removes a case.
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
 * The wall's mount for the Edit bar: stays out of the slot while a higher
 * dock owner (a lift, a piece in hand, the Decorate sheet, the Edit picture
 * page) owns the bottom of the screen.
 */
export function EditShelfPanel({
  suspended,
  addedCount,
  busy,
  removeArmed,
  removeConfirming,
  removeReason,
  onAddShelf,
  onDecorate,
  onExit,
  onRemoveToggle,
  onRemoveCancel,
  onRemoveConfirm,
  onRemoveKeep,
}: {
  /** A higher dock owner is open; leave the slot to it. */
  suspended: boolean;
  addedCount: number;
  busy: boolean;
  removeArmed: boolean;
  removeConfirming: boolean;
  removeReason: string | null;
  onAddShelf: (widthPx: number) => Promise<string | null>;
  onDecorate: () => void;
  onExit: () => void;
  onRemoveToggle: () => void;
  onRemoveCancel: () => void;
  onRemoveConfirm: () => void;
  onRemoveKeep: () => void;
}) {
  if (suspended) return null;
  return (
    <EditShelfBar
      addedCount={addedCount}
      busy={busy}
      removeArmed={removeArmed}
      removeConfirming={removeConfirming}
      removeReason={removeReason}
      onAddShelf={onAddShelf}
      onDecorate={onDecorate}
      onExit={onExit}
      onRemoveToggle={onRemoveToggle}
      onRemoveCancel={onRemoveCancel}
      onRemoveConfirm={onRemoveConfirm}
      onRemoveKeep={onRemoveKeep}
    />
  );
}
