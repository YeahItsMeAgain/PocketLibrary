import { useEffect, useState } from "react";

import type { Shelf } from "../platform";
import { shelfMark } from "./spine";

/** The one-time edit help, so the mode bar is quiet after the first entry. */
export const EDIT_HELP_KEY = "pocketlibrary.editHelpSeen";

/**
 * The shelf's Edit mode bar, in the iPhone Home Screen sense: one state for
 * changing how the shelf looks, entered from the case's own plate.
 *
 * The shelf itself is the control: dragging a standing book left or right
 * leans it live, a lying band turns and slides, and every object (including a
 * behind one that the books hide) is selectable for depth or Take off. The
 * bar names the mode, opens the Decorate catalogue, and offers Done; the
 * instructions are a first-run lesson, not permanent chrome.
 */
export function EditShelfBar({
  shelfLabel,
  addedCount,
  onDecorate,
  onExit,
}: {
  /** The shelf's mark, so the bar says which case it poses. */
  shelfLabel: string;
  /** Pieces added this Edit session; the Decorate slot says Add another. */
  addedCount: number;
  /** Open the Decorate catalogue over the wall. */
  onDecorate: () => void;
  /** Leave Edit mode and put the bar away. */
  onExit: () => void;
}) {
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

  return (
    <div
      className="drag-hint lean-strip edit-shelf-strip"
      data-testid="edit-shelf-strip"
      role="group"
      aria-label={`Edit shelf ${shelfLabel}`}
    >
      <div className="edit-shelf-head">
        <span className="lean-strip-label">Edit · Shelf {shelfLabel}</span>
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
      {showHelp ? (
        <p className="edit-shelf-prompt" data-testid="edit-shelf-prompt">
          Drag a book to lean it · tap an object to move or remove it.
        </p>
      ) : null}
      {addedCount > 0 ? (
        <p className="edit-shelf-count" data-testid="edit-shelf-count">
          {addedCount} on this shelf this session
        </p>
      ) : null}
    </div>
  );
}

/**
 * The wall's mount for the Edit bar: resolves the case, and stays out of the
 * slot while a lift owns it.
 */
export function EditShelfPanel({
  shelfId,
  shelves,
  suspended,
  addedCount,
  onDecorate,
  onExit,
}: {
  shelfId: number | null;
  shelves: readonly Shelf[];
  /** A lifted book owns the strip's slot; leave it to the drag strip. */
  suspended: boolean;
  addedCount: number;
  onDecorate: () => void;
  onExit: () => void;
}) {
  if (shelfId === null || suspended) return null;
  const shelf = shelves.find((candidate) => candidate.id === shelfId) ?? null;
  return (
    <EditShelfBar
      shelfLabel={shelf ? shelfMark(shelf.ordinal) : ""}
      addedCount={addedCount}
      onDecorate={onDecorate}
      onExit={onExit}
    />
  );
}
