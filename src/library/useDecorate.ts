import {
  useCallback,
  useEffect,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";

import {
  isApiError,
  platform,
  type ShelfObject,
  type ShelfObjectKind,
} from "../platform";
import { KIND_LABELS } from "./DecorateSheet";
import type { PlaceShelfObjectInput } from "./DecoratePlacement";

interface UseDecorateArgs {
  /** The case in Edit mode; Decorate has no reach outside it. */
  editShelfId: number | null;
  exitEditMode: () => void;
  setShelfObjects: Dispatch<SetStateAction<ShelfObject[]>>;
  flashAdded: (objectId: number) => void;
  sayObject: (message: string | null, holdMs?: number) => void;
}

/**
 * Decorate's small state machine: which catalogue is open, which kind is in
 * hand, and how many pieces this Edit session has added.
 *
 * The wall owns the persistent object list; this hook owns only the act between
 * the sheet and `placeShelfObject`. Nothing is written while a piece is in hand,
 * so closing the sheet, cancelling or pressing Escape leaves the shelf exactly
 * as it was. Switching the Edit case clears the session's receipt.
 */
export function useDecorate({
  editShelfId,
  exitEditMode,
  setShelfObjects,
  flashAdded,
  sayObject,
}: UseDecorateArgs) {
  const [decorateShelfId, setDecorateShelfId] = useState<number | null>(null);
  const [placingKind, setPlacingKind] = useState<ShelfObjectKind | null>(null);
  const [addedCount, setAddedCount] = useState(0);

  useEffect(() => {
    setDecorateShelfId(null);
    setPlacingKind(null);
    setAddedCount(0);
  }, [editShelfId]);

  /** Leave Edit mode and close every Decorate surface with it. */
  const leaveEditMode = useCallback(() => {
    setDecorateShelfId(null);
    setPlacingKind(null);
    exitEditMode();
  }, [exitEditMode]);

  const openDecorate = useCallback(() => {
    if (editShelfId === null) return;
    // A piece still in hand has written nothing; opening the catalogue is a
    // fresh act, so the draft is discarded rather than silently committed.
    setPlacingKind(null);
    setDecorateShelfId(editShelfId);
  }, [editShelfId]);

  const closeDecorate = useCallback(() => setDecorateShelfId(null), []);

  /** A card tap closes the sheet and leaves that kind in hand. */
  const pickDecorateKind = useCallback((kind: ShelfObjectKind) => {
    setDecorateShelfId(null);
    setPlacingKind(kind);
  }, []);

  const cancelPlacement = useCallback(() => setPlacingKind(null), []);

  /**
   * Write the piece the reader placed. The placement layer has already used
   * the drawn board's own plan, so this is the platform's commit, not a second
   * room guess; a refusal is said in the notice and nothing is appended.
   */
  const placeDecorateObject = useCallback(
    async (input: PlaceShelfObjectInput) => {
      try {
        const created = await platform.placeShelfObject(
          input.shelfId,
          input.kind,
          input.depth,
          input.anchorBookId,
          input.x,
          input.afterBookId,
        );
        // Placing onto an occupied anchor can bump that occupant onto the
        // board. The created row is not the whole answer then, so read the
        // list back rather than appending and leaving a stale depth behind.
        const objects = await platform.listShelfObjects();
        setShelfObjects(objects);
        flashAdded(created.id);
        sayObject(`${KIND_LABELS[input.kind]} placed.`, 2600);
        setAddedCount((count) => count + 1);
        setPlacingKind(null);
        return true;
      } catch (error) {
        sayObject(
          isApiError(error)
            ? error.message
            : "That object could not be placed on the shelf.",
        );
        return false;
      }
    },
    [flashAdded, sayObject, setShelfObjects],
  );

  return {
    decorateShelfId,
    placingKind,
    addedCount,
    openDecorate,
    closeDecorate,
    pickDecorateKind,
    cancelPlacement,
    placeDecorateObject,
    leaveEditMode,
  };
}
