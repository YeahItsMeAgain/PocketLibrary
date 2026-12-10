import type { PointerEvent as ReactPointerEvent } from "react";

import type { Book, Shelf, ShelfObject, ShelfStack } from "../platform";
import { shelfPlateState } from "./useShelfRemoval";

/**
 * One case's removal plate, shown on the board's right side only while the
 * Edit dock is armed for Remove shelf. An empty shelf offers a brass Remove
 * pill that deletes on that one tap — arming in the dock is the only
 * safeguard, and the Undo toast is the recovery path. A shelf still holding
 * something, or the wall's only shelf, wears a muted pill that is still
 * tappable: tapping it speaks the reason in the dock instead of failing
 * silently. A press must not enter or leave Edit or open a book, so the
 * pointer is stopped at the plate itself.
 */
export function ShelfRemovePlate({
  shelf,
  books,
  objects,
  stacks,
  isOnlyShelf,
  onTarget,
}: {
  shelf: Shelf;
  books: readonly Book[];
  objects: readonly ShelfObject[];
  stacks: readonly ShelfStack[];
  isOnlyShelf: boolean;
  onTarget: (shelf: Shelf) => void;
}) {
  const plate = shelfPlateState(books, objects, stacks, isOnlyShelf);
  const stop = (event: ReactPointerEvent<HTMLButtonElement>) => {
    event.stopPropagation();
  };
  return (
    <div
      className={`v4-remove-plate is-${plate.kind}`}
      data-testid="shelf-remove-plate"
      data-shelf-id={shelf.id}
      data-kind={plate.kind}
      data-removable={plate.removable || undefined}
      aria-disabled={plate.removable ? undefined : true}
    >
      <button
        type="button"
        className="v4-remove-plate-pill"
        aria-label={
          plate.removable
            ? "Remove this empty shelf"
            : `${plate.label}. ${plate.reason ?? ""}`
        }
        onPointerDown={stop}
        onClick={(event) => {
          event.stopPropagation();
          onTarget(shelf);
        }}
      >
        {plate.label}
      </button>
    </div>
  );
}
