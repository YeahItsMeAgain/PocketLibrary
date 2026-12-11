/**
 * The transient Undo chip after a wall action, in either mode.
 *
 * Stacking, moving, reordering, leaning, placing and deleting all record
 * into the wall's one Undo ledger; this chip is how the newest action is
 * reversed, on the plain wall and inside Edit alike (there, docked
 * immediately above the Edit bar). It names the action, sits clear of the
 * player bar, and disappears on its own. Modal surfaces (the Decorate
 * sheet, the Edit picture page, a piece in hand) own the screen instead:
 * LibraryWall does not mount the chip while one is open.
 */
export function ShelfUndoToast({
  label,
  disabled,
  aboveEdit = false,
  onUndo,
}: {
  label: string;
  disabled: boolean;
  /** Edit is open: dock immediately above the Edit bar, not over it. */
  aboveEdit?: boolean;
  onUndo: () => void;
}) {
  return (
    <button
      type="button"
      className={`shelf-undo-toast${aboveEdit ? " is-above-edit" : ""}`}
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
