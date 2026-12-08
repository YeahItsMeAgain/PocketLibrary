import { useCallback, useRef, type RefObject } from "react";

import {
  isApiError,
  platform,
  type Shelf,
  type ShelfObject,
} from "../platform";
import { objectUndo, type UndoEntry } from "./shelfUndo";
import { useShelfUndo } from "./useShelfUndo";

interface UseShelfWallUndoArgs {
  /** A plain-wall action shows the chip; an Edit action uses the bar. */
  editModeRef: RefObject<boolean>;
  onAddShelf: (widthPx: number) => Promise<string | null>;
  refreshWall: () => Promise<void>;
  refreshShelves: () => Promise<Shelf[]>;
  say: (message: string | null, holdMs?: number) => void;
}

/**
 * The wall's Undo wiring: the ledger, the Delete control's handler, the object
 * pair and the Add-shelf receipt all in one place, outside the already-large
 * wall component.
 *
 * The ledger itself is wall-wide and survives leaving and re-entering Edit. A
 * plain-wall move, stack or object change also shows the transient chip; Edit
 * actions are reversed from the bar. Nothing here records while an undo is
 * applying, and the history is capped by `useShelfUndo`.
 */
export function useShelfWallUndo({
  editModeRef,
  onAddShelf,
  refreshWall,
  refreshShelves,
  say,
}: UseShelfWallUndoArgs) {
  const {
    record,
    undo,
    applying,
    canUndo,
    nextLabel,
    toast,
  } = useShelfUndo({ refreshWall, refreshShelves, say });

  const recordUndo = useCallback(
    (entry: UndoEntry) => {
      record(entry, !editModeRef.current);
    },
    [editModeRef, record],
  );

  const deletingRef = useRef(false);
  const deleteShelf = useCallback(
    async (shelf: Shelf) => {
      if (deletingRef.current) return;
      deletingRef.current = true;
      try {
        await platform.deleteShelf(shelf.id);
        await refreshShelves();
        recordUndo({
          kind: "shelf-delete",
          label: "Deleted a shelf",
          shelfId: shelf.id,
          ordinal: shelf.ordinal,
          widthPx: shelf.widthPx,
        });
        say(
          `Deleted the ${shelf.widthPx} px shelf. Undo brings it back.`,
          3600,
        );
      } catch (error) {
        say(
          isApiError(error)
            ? error.message
            : "That shelf could not be deleted.",
        );
      } finally {
        deletingRef.current = false;
      }
    },
    [recordUndo, refreshShelves, say],
  );

  /** Object moves and removals are the same gesture; the pair names the undo. */
  const objectCommitted = useCallback(
    (before: ShelfObject, after: ShelfObject | null) => {
      recordUndo(
        objectUndo(
          before,
          after,
          after ? "Moved a decoration" : "Took off a decoration",
        ),
      );
    },
    [recordUndo],
  );

  /** Add reuses the shell's append; the wall finds the new id to undo it. */
  const addShelf = useCallback(
    async (widthPx: number): Promise<string | null> => {
      const error = await onAddShelf(widthPx);
      if (error) return error;
      try {
        const next = await refreshShelves();
        const created = next[next.length - 1];
        if (created) {
          recordUndo({
            kind: "shelf-add",
            label: "Added a shelf",
            shelfId: created.id,
          });
        }
      } catch {
        // The wall's own reload still retries the list.
      }
      return null;
    },
    [onAddShelf, recordUndo, refreshShelves],
  );

  return {
    recordUndo,
    undo,
    applying,
    canUndo,
    undoLabel: nextLabel,
    undoToast: toast,
    deleteShelf,
    objectCommitted,
    addShelf,
  };
}
