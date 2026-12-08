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
  /** Edit mode is on; Decorate has no reach outside it. */
  editMode: boolean;
  exitEditMode: () => void;
  setShelfObjects: Dispatch<SetStateAction<ShelfObject[]>>;
  flashAdded: (objectId: number) => void;
  sayObject: (message: string | null, holdMs?: number) => void;
  /** Offer the placement's before/after object lists to the Undo ledger. */
  onPlaced?: (before: ShelfObject[], after: ShelfObject[]) => void;
}

/**
 * Decorate's small state machine: whether the catalogue is open, which kind is
 * in hand, and how many pieces this Edit session has added.
 *
 * The wall owns the persistent object list; this hook owns only the act between
 * the sheet and `placeShelfObject`. Nothing is written while a piece is in hand,
 * so closing the sheet, cancelling or pressing Escape leaves the shelves exactly
 * as they were. The catalogue is wall-wide: the placement layer resolves the
 * target shelf from the tap, and the session's receipt is never per case.
 */
export function useDecorate({
  editMode,
  exitEditMode,
  setShelfObjects,
  flashAdded,
  sayObject,
  onPlaced,
}: UseDecorateArgs) {
  const [decorateOpen, setDecorateOpen] = useState(false);
  const [placingKind, setPlacingKind] = useState<ShelfObjectKind | null>(null);
  const [addedCount, setAddedCount] = useState(0);

  useEffect(() => {
    setDecorateOpen(false);
    setPlacingKind(null);
    setAddedCount(0);
  }, [editMode]);

  /** Leave Edit mode and close every Decorate surface with it. */
  const leaveEditMode = useCallback(() => {
    setDecorateOpen(false);
    setPlacingKind(null);
    exitEditMode();
  }, [exitEditMode]);

  const openDecorate = useCallback(() => {
    if (!editMode) return;
    // A piece still in hand has written nothing; opening the catalogue is a
    // fresh act, so the draft is discarded rather than silently committed.
    setPlacingKind(null);
    setDecorateOpen(true);
  }, [editMode]);

  const closeDecorate = useCallback(() => setDecorateOpen(false), []);

  /** A card tap closes the sheet and leaves that kind in hand. */
  const pickDecorateKind = useCallback((kind: ShelfObjectKind) => {
    setDecorateOpen(false);
    setPlacingKind(kind);
  }, []);

  const cancelPlacement = useCallback(() => setPlacingKind(null), []);

  /**
   * Write the piece the reader placed. The placement layer has already used
   * the drawn board's own plan for the shelf the tap named, so this is the
   * platform's commit, not a second room guess; a refusal is said in the notice
   * and nothing is appended.
   */
  const placeDecorateObject = useCallback(
    async (input: PlaceShelfObjectInput) => {
      try {
        // Keep the wall as it stood immediately before the placement. A piece
        // can bump an occupant, so the exact Undo needs both lists, not just
        // the row it created.
        const before = await platform.listShelfObjects();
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
        const after = await platform.listShelfObjects();
        setShelfObjects(after);
        flashAdded(created.id);
        onPlaced?.(before, after);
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
    [flashAdded, onPlaced, sayObject, setShelfObjects],
  );

  return {
    decorateOpen,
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
