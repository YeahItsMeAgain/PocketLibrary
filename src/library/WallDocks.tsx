import { EditShelfPanel } from "./EditShelfBar";
import { ShelfUndoToast } from "./ShelfUndoToast";
import { WallEditButton } from "./WallEditButton";

/**
 * The wall's bottom dock surfaces, one owner at a time by priority: a lift
 * or a piece in hand, then a pinned object depth bar, then the Edit picture
 * page, then the Decorate sheet, then the Edit dock, then the Undo toast,
 * then the stack hint. The global Edit pill is the dock's idle state (never
 * shown with the bar), the Undo toast docks immediately above the Edit bar
 * in Edit mode and floats on the plain wall, and the stack hint sits under
 * both. Modal owners (sheet, picture page, placement), a pinned depth bar
 * and a reader/detail overlay hide the surfaces beneath them.
 */
export function WallDocks({
  editMode,
  suspended,
  decorateOpen,
  placing,
  pictureEditorOpen,
  lifting,
  addedCount,
  busy,
  undoToast,
  undoing,
  showStackHint,
  hasBooks,
  overlayOpen,
  pinnedDepthBar,
  removeArmed,
  removeConfirming,
  removeReason,
  onAddShelf,
  onDecorate,
  onExit,
  onEdit,
  onUndo,
  onRemoveToggle,
  onRemoveCancel,
  onRemoveConfirm,
  onRemoveKeep,
}: {
  editMode: boolean;
  /** A higher owner (lift, placing, sheet, picture page) holds the dock. */
  suspended: boolean;
  decorateOpen: boolean;
  placing: boolean;
  pictureEditorOpen: boolean;
  lifting: boolean;
  addedCount: number;
  busy: boolean;
  undoToast: string | null;
  undoing: boolean;
  showStackHint: boolean;
  hasBooks: boolean;
  /** A book detail, reader or label manager is open over the wall. */
  overlayOpen: boolean;
  /** A tap pinned an object's depth bar; it outranks every dock below. */
  pinnedDepthBar: boolean;
  /** Remove-shelf targeting is armed in the Edit dock. */
  removeArmed: boolean;
  /** A tapped empty shelf awaits its confirmation in the dock. */
  removeConfirming: boolean;
  /** The last muted plate's spoken reason, or null. */
  removeReason: string | null;
  onAddShelf: (widthPx: number) => Promise<string | null>;
  onDecorate: () => void;
  onExit: () => void;
  onEdit: () => void;
  onUndo: () => void;
  /** Arm or disarm Remove shelf. */
  onRemoveToggle: () => void;
  /** Disarm targeting and put the prompt away. */
  onRemoveCancel: () => void;
  /** Commit the confirmed shelf's removal. */
  onRemoveConfirm: () => void;
  /** Keep the confirmed shelf; stay in targeting. */
  onRemoveKeep: () => void;
}) {
  const modalOpen = decorateOpen || placing || pictureEditorOpen;
  return (
    <>
      {editMode ? (
        <EditShelfPanel
          suspended={suspended}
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
          onRemoveConfirm={onRemoveConfirm}
          onRemoveKeep={onRemoveKeep}
        />
      ) : null}
      {!editMode && !modalOpen && !lifting && !overlayOpen ? (
        <WallEditButton onEdit={onEdit} />
      ) : null}
      {undoToast && !modalOpen && !lifting && !overlayOpen && !pinnedDepthBar ? (
        <ShelfUndoToast
          label={undoToast}
          disabled={undoing}
          aboveEdit={editMode}
          onUndo={onUndo}
        />
      ) : null}
      {showStackHint &&
      hasBooks &&
      !undoToast &&
      !modalOpen &&
      !lifting &&
      !overlayOpen &&
      !pinnedDepthBar ? (
        <p
          className={`stack-hint${editMode ? " is-in-edit" : ""}`}
          data-testid="stack-hint"
          role="status"
        >
          Lift a book up and drop it on another to stack it.
        </p>
      ) : null}
    </>
  );
}
