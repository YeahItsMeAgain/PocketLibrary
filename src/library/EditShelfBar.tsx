import { useState } from "react";

import { measuredBoardWidthPx, revealLastShelf } from "./window";

/**
 * The wall's Edit dock: one slim row at the bottom of the screen, in the
 * iPhone Home Screen sense — the wall's structure and dressing are changed
 * from the wall itself, in one place.
 *
 * Idle it is a single 60px row (see `--edit-dock-h` in misc.css): Add shelf,
 * Remove shelf, a spacer, Decorate and Done. Arming Remove shelf collapses
 * it to the prompt row alone — the spoken reason for a shelf that may not
 * go, or the confirmation prompt — beside Cancel, so the plates it needs
 * tapped stay clear. Confirming a removal happens on the shelf's own plate
 * (see ShelfRemovePlate), never back here. Add-shelf errors surface as the
 * wall's library notice (App), not as a second line in the dock.
 *
 * The dock unmounts while a higher owner holds the bottom of the screen
 * (WallDocks): a lift, a foot drag, an object drag, a lean in flight, a
 * pinned depth bar, the Decorate sheet, the picture page, placement, or a
 * reader/detail overlay.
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
}: {
  /** Pieces added this Edit session; the Decorate slot says Add another. */
  addedCount: number;
  /** The wall is already creating a shelf; the button waits. */
  busy: boolean;
  /** Remove shelf is armed: the dock shows only the prompt row. */
  removeArmed: boolean;
  /** A tapped empty shelf awaits its confirmation on its own plate. */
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
}) {
  const [adding, setAdding] = useState(false);

  const addShelf = async () => {
    if (adding || busy) return;
    setAdding(true);
    const error = await onAddShelf(measuredBoardWidthPx());
    setAdding(false);
    // Errors already surface as the wall's library notice; a success
    // scrolls the new case into view.
    if (!error) revealLastShelf();
  };

  if (removeArmed) {
    return (
      <div
        className="drag-hint edit-shelf-strip is-armed"
        data-testid="edit-shelf-strip"
        role="group"
        aria-label="Edit shelves"
      >
        <div className="edit-shelf-remove-row">
          <p
            className="edit-shelf-remove-prompt"
            data-testid="remove-shelf-prompt"
            role="status"
          >
            {removeConfirming
              ? "Remove this shelf?"
              : (removeReason ?? "Tap an empty shelf to remove it.")}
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
      </div>
    );
  }

  const decorateName = addedCount > 0 ? "Add another" : "Decorate";
  return (
    <div
      className="drag-hint edit-shelf-strip"
      data-testid="edit-shelf-strip"
      role="group"
      aria-label="Edit shelves"
    >
      <button
        type="button"
        className="edit-shelf-shelf-button"
        data-testid="add-shelf"
        aria-label="Add shelf"
        disabled={adding || busy}
        onClick={() => void addShelf()}
      >
        ＋{" "}
        <span className="edit-shelf-btn-label-full">Add shelf</span>
        <span className="edit-shelf-btn-label-short">Add</span>
      </button>
      <button
        type="button"
        className="edit-shelf-shelf-button"
        data-testid="remove-shelf"
        aria-label="Remove shelf"
        aria-pressed={removeArmed}
        onClick={onRemoveToggle}
      >
        −{" "}
        <span className="edit-shelf-btn-label-full">Remove shelf</span>
        <span className="edit-shelf-btn-label-short">Remove</span>
      </button>
      <span className="edit-shelf-spacer" aria-hidden="true" />
      <button
        type="button"
        className="edit-shelf-decorate"
        data-testid="edit-decorate"
        aria-label={decorateName}
        aria-haspopup="dialog"
        onClick={onDecorate}
      >
        <span className="edit-shelf-btn-icon" aria-hidden="true">
          {addedCount > 0 ? "+" : "✦"}
        </span>
        <span className="edit-shelf-btn-label">{decorateName}</span>
      </button>
      <button
        type="button"
        className="edit-shelf-done"
        data-testid="edit-shelf-done"
        onClick={onExit}
      >
        Done
      </button>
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
    />
  );
}
