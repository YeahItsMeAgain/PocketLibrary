/**
 * The wall's one Edit entry: a brass-bordered pill fixed at the bottom-right
 * of the plain wall. It is the idle state of the same dock the Edit bar
 * expands into, so the two are never visible together — LibraryWall mounts
 * this only outside Edit mode, with no sheet, editor or placement open.
 * Bottom-right keeps it clear of the drawer pull, the spine/download chips
 * and the nearly full-width player MiniBar (above which it rises when the
 * bar is on).
 */
export function WallEditButton({ onEdit }: { onEdit: () => void }) {
  return (
    <button
      type="button"
      className="wall-edit-button"
      data-testid="shelf-edit"
      aria-label="Edit shelves"
      aria-pressed={false}
      onClick={onEdit}
    >
      <svg viewBox="0 0 24 24" focusable="false" aria-hidden="true">
        <path
          fill="currentColor"
          d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z"
        />
      </svg>
      <span>Edit</span>
    </button>
  );
}
