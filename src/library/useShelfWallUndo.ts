import { useCallback, useRef } from "react";

import {
  isApiError,
  platform,
  type Shelf,
  type ShelfObject,
} from "../platform";
import { objectScalePct } from "./shelfObjectPlan";
import { objectUndo, type UndoEntry } from "./shelfUndo";
import { useShelfUndo } from "./useShelfUndo";

interface UseShelfWallUndoArgs {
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
 * The ledger itself is wall-wide and survives leaving and re-entering Edit.
 * Every recorded action — plain-wall or Edit — shows the transient Undo
 * chip; the Edit bar carries no Undo control of its own. Nothing here
 * records while an undo is applying, and the history is capped by
 * `useShelfUndo`.
 */
export function useShelfWallUndo({
  onAddShelf,
  refreshWall,
  refreshShelves,
  say,
}: UseShelfWallUndoArgs) {
  const { record, undo, applying, toast } = useShelfUndo({
    refreshWall,
    refreshShelves,
    say,
  });

  const recordUndo = useCallback(
    (entry: UndoEntry) => {
      record(entry, true);
    },
    [record],
  );

  const deletingRef = useRef(false);
  const deleteShelf = useCallback(
    async (shelf: Shelf) => {
      if (deletingRef.current) return;
      deletingRef.current = true;
      try {
        await platform.deleteShelf(shelf.id);
        await refreshShelves();
        // The Undo toast is this action's only receipt: no second notice
        // repeats it (errors below still speak through `say`).
        recordUndo({
          kind: "shelf-delete",
          label: "Removed a shelf",
          shelfId: shelf.id,
          ordinal: shelf.ordinal,
          widthPx: shelf.widthPx,
        });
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
      const resizedOnly =
        after !== null &&
        before.shelfId === after.shelfId &&
        before.depth === after.depth &&
        before.bookId === after.bookId &&
        before.x === after.x &&
        (before.afterBookId ?? null) === (after.afterBookId ?? null) &&
        objectScalePct(before) !== objectScalePct(after);
      recordUndo(
        objectUndo(
          before,
          after,
          after
            ? resizedOnly
              ? "Changed a shelf object's size"
              : "Moved a decoration"
            : "Took off a decoration",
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
          // The Undo toast is the only receipt here too (see deleteShelf).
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
    undoToast: toast,
    deleteShelf,
    objectCommitted,
    addShelf,
  };
}
