import type { PointerEvent as ReactPointerEvent } from "react";

/**
 * The board's Delete shelf control, drawn only while the wall is in Edit.
 *
 * It sits beside the pencil plate on the same board, keeps the brass chrome and
 * is a full thumb target. A press must not enter or leave Edit and must not open
 * a book, so the pointer is stopped at the button itself; the wall owns the
 * actual delete and its notice.
 */
export function ShelfDeleteButton({
  shelfId,
  onDelete,
}: {
  shelfId: number;
  onDelete: () => void;
}) {
  const stop = (event: ReactPointerEvent<HTMLButtonElement>) => {
    event.stopPropagation();
  };
  return (
    <button
      type="button"
      className="v4-delete"
      data-testid="shelf-delete"
      data-shelf-id={shelfId}
      aria-label="Delete this shelf"
      onPointerDown={stop}
      onClick={(event) => {
        event.stopPropagation();
        onDelete();
      }}
    >
      <span className="v4-delete-pill" aria-hidden="true">
        <svg viewBox="0 0 24 24" focusable="false">
          <path
            fill="currentColor"
            d="M6 19a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z"
          />
        </svg>
      </span>
    </button>
  );
}
