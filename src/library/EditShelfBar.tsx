/**
 * The wall's Edit dock: one slim row at the bottom of the screen, in the
 * iPhone Home Screen sense — the wall's dressing is changed from the wall
 * itself, in one place. It holds only Decorate and Done: adding a shelf is
 * the in-flow "+ Add shelf" button under the last case, and removing one is
 * the trash on each empty shelf's own lip (see ShelfRemoveTrash), so no
 * shelf structure lives in the dock any more.
 *
 * The dock unmounts while a higher owner holds the bottom of the screen
 * (WallDocks): a lift, a foot drag, an object drag, a lean in flight, a
 * pinned depth bar, the Decorate sheet, the picture page, placement, or a
 * reader/detail overlay.
 */
export function EditShelfBar({
  addedCount,
  onDecorate,
  onExit,
}: {
  /** Pieces added this Edit session; the Decorate slot says Add another. */
  addedCount: number;
  /** Open the Decorate catalogue over the wall. */
  onDecorate: () => void;
  /** Leave Edit mode and put the bar away. */
  onExit: () => void;
}) {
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
        className="edit-shelf-decorate"
        data-testid="edit-decorate"
        aria-label={decorateName}
        aria-haspopup="dialog"
        onClick={onDecorate}
      >
        <svg
          viewBox="0 0 24 24"
          width="19"
          height="19"
          fill="none"
          focusable="false"
          aria-hidden="true"
        >
          <rect
            x="3"
            y="4"
            width="18"
            height="16"
            rx="1.5"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinejoin="round"
          />
          <circle
            cx="9"
            cy="9.3"
            r="1.5"
            stroke="currentColor"
            strokeWidth="1.3"
          />
          <path
            d="M5 18.2 10 12.8l3.2 3 2.6-2.5 3.2 4.9"
            stroke="currentColor"
            strokeWidth="1.3"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        <span className="edit-shelf-btn-label">{decorateName}</span>
      </button>
      <span className="edit-shelf-spacer" aria-hidden="true" />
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
  onDecorate,
  onExit,
}: {
  /** A higher dock owner is open; leave the slot to it. */
  suspended: boolean;
  addedCount: number;
  onDecorate: () => void;
  onExit: () => void;
}) {
  if (suspended) return null;
  return (
    <EditShelfBar
      addedCount={addedCount}
      onDecorate={onDecorate}
      onExit={onExit}
    />
  );
}
