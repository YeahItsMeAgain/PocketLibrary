/**
 * The transient Undo chip after a plain-wall action.
 *
 * Stacking, moving, reordering and object changes happen with Edit closed, so
 * there is no Edit bar to reach. The chip names the action and reverses it, sits
 * above the player bar and clear of the Edit strip, and disappears on its own.
 * It is never drawn while Edit is open: the bar owns Undo there.
 */
export function ShelfUndoToast({
  label,
  disabled,
  onUndo,
}: {
  label: string;
  disabled: boolean;
  onUndo: () => void;
}) {
  return (
    <button
      type="button"
      className="shelf-undo-toast"
      data-testid="undo-toast"
      aria-label={`Undo ${label}`}
      disabled={disabled}
      onClick={onUndo}
    >
      <span className="shelf-undo-toast-label">{label}</span>
      <span className="shelf-undo-toast-sep" aria-hidden="true">
        ·
      </span>
      <span className="shelf-undo-toast-action">Undo</span>
    </button>
  );
}
