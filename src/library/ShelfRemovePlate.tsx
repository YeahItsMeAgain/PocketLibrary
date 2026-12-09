import type { PointerEvent as ReactPointerEvent } from "react";

import type { Book, Shelf, ShelfObject, ShelfStack } from "../platform";
import { shelfPlateState } from "./useShelfRemoval";

/**
 * One case's removal plate, shown on the board's right side only while the
 * Edit dock is armed for Remove shelf. An empty shelf offers a brass Remove
 * pill; a shelf still holding something, or the wall's only shelf, wears a
 * muted pill that is still tappable — tapping it speaks the reason in the
 * dock instead of failing silently. Confirming lives on the plate itself:
 * the first tap on an empty shelf's pill turns it salmon ("Tap again to
 * remove") and expands Remove | Keep beside it, so deleting takes two taps
 * on the shelf and no trip back to the dock. A press must not enter or
 * leave Edit or open a book, so the pointer is stopped at the plate itself.
 */
export function ShelfRemovePlate({
  shelf,
  books,
  objects,
  stacks,
  isOnlyShelf,
  confirming = false,
  onTarget,
  onConfirm,
  onKeep,
}: {
  shelf: Shelf;
  books: readonly Book[];
  objects: readonly ShelfObject[];
  stacks: readonly ShelfStack[];
  isOnlyShelf: boolean;
  /** This shelf awaits its second tap: the plate wears the confirmation. */
  confirming?: boolean;
  onTarget: (shelf: Shelf) => void;
  /** The plate's Remove action: delete this shelf now. */
  onConfirm?: () => void;
  /** The plate's Keep action: back to targeting, plates still showing. */
  onKeep?: () => void;
}) {
  const plate = shelfPlateState(books, objects, stacks, isOnlyShelf);
  const stop = (event: ReactPointerEvent<HTMLButtonElement>) => {
    event.stopPropagation();
  };
  return (
    <div
      className={`v4-remove-plate is-${plate.kind}${
        confirming ? " is-confirming" : ""
      }`}
      data-testid="shelf-remove-plate"
      data-shelf-id={shelf.id}
      data-kind={plate.kind}
      data-removable={plate.removable || undefined}
      data-confirming={confirming || undefined}
      aria-disabled={plate.removable ? undefined : true}
    >
      <button
        type="button"
        className="v4-remove-plate-pill"
        aria-label={
          confirming
            ? "Tap again to remove this shelf"
            : plate.removable
              ? "Remove this empty shelf"
              : `${plate.label}. ${plate.reason ?? ""}`
        }
        onPointerDown={stop}
        onClick={(event) => {
          event.stopPropagation();
          onTarget(shelf);
        }}
      >
        {confirming ? "Tap again to remove" : plate.label}
      </button>
      {confirming ? (
        <span className="v4-remove-plate-actions">
          <button
            type="button"
            className="v4-remove-plate-action is-confirm"
            data-testid="shelf-remove-plate-confirm"
            aria-label="Remove this shelf"
            onPointerDown={stop}
            onClick={(event) => {
              event.stopPropagation();
              onConfirm?.();
            }}
          >
            Remove
          </button>
          <button
            type="button"
            className="v4-remove-plate-action"
            data-testid="shelf-remove-plate-keep"
            aria-label="Keep this shelf"
            onPointerDown={stop}
            onClick={(event) => {
              event.stopPropagation();
              onKeep?.();
            }}
          >
            Keep
          </button>
        </span>
      ) : null}
    </div>
  );
}
