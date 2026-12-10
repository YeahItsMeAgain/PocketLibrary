import type { PointerEvent as ReactPointerEvent } from "react";

import type { Shelf } from "../platform";

/**
 * The trash for one empty shelf, worn on the board's right lip in Edit mode
 * (the wall mounts it only when the shelf holds no books, objects or stacks
 * and is not the library's only shelf). One tap deletes the shelf at once —
 * there is no arming and no confirmation; the Undo toast above the dock is
 * the recovery path. The button is the 44px hit area; the plum badge inside
 * is what it looks like. A press must not enter or leave Edit or open a book,
 * so the pointer is stopped here.
 */
export function ShelfRemoveTrash({
  shelf,
  onRemove,
}: {
  shelf: Shelf;
  onRemove: (shelf: Shelf) => void;
}) {
  const stop = (event: ReactPointerEvent<HTMLButtonElement>) => {
    event.stopPropagation();
  };
  return (
    <button
      type="button"
      className="v4-remove-trash"
      data-testid="shelf-remove-trash"
      data-shelf-id={shelf.id}
      aria-label="Remove this empty shelf"
      onPointerDown={stop}
      onClick={(event) => {
        event.stopPropagation();
        onRemove(shelf);
      }}
    >
      <span className="v4-remove-trash-badge" aria-hidden="true">
        <svg
          viewBox="0 0 24 24"
          width="17"
          height="17"
          fill="none"
          focusable="false"
          aria-hidden="true"
        >
          <path
            d="M9.8 6.6V5a1 1 0 0 1 1-1h2.4a1 1 0 0 1 1 1v1.6"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M4 6.6h16"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
          />
          <path
            d="M6.9 6.6l1 12.1a1.9 1.9 0 0 0 1.9 1.7h4.4a1.9 1.9 0 0 0 1.9-1.7l1-12.1"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M10 10.4v6.4M14 10.4v6.4"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
          />
        </svg>
      </span>
    </button>
  );
}
