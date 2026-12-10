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
import type { DecorateSelection } from "./DecorateSheet";

/** One piece in hand: its kind and any dressing its card carried. */
export interface PlacingSelection extends DecorateSelection {
  kind: ShelfObjectKind;
}
import type { PlaceShelfObjectInput } from "./DecoratePlacement";
import { landedDriftPx } from "./objectPreview";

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
  // A queue, not a single kind: placing always advances through it one
  // piece at a time, each placed by its own tap on a shelf.
  const [placingQueue, setPlacingQueue] = useState<PlacingSelection[]>([]);
  const [addedCount, setAddedCount] = useState(0);
  const placingSelection = placingQueue[0] ?? null;
  const placingKind = placingSelection?.kind ?? null;

  useEffect(() => {
    setDecorateOpen(false);
    setPlacingQueue([]);
    setAddedCount(0);
  }, [editMode]);

  /** Leave Edit mode and close every Decorate surface with it. */
  const leaveEditMode = useCallback(() => {
    setDecorateOpen(false);
    setPlacingQueue([]);
    exitEditMode();
  }, [exitEditMode]);

  const openDecorate = useCallback(() => {
    if (!editMode) return;
    // A piece still in hand has written nothing; opening the catalogue is a
    // fresh act, so the draft is discarded rather than silently committed.
    setPlacingQueue([]);
    setDecorateOpen(true);
  }, [editMode]);

  const closeDecorate = useCallback(() => setDecorateOpen(false), []);

  /** A card tap closes the sheet and leaves that piece in hand. */
  const pickDecorateKind = useCallback(
    (kind: ShelfObjectKind, selection?: DecorateSelection) => {
      setDecorateOpen(false);
      setPlacingQueue([{ kind, ...selection }]);
    },
    [],
  );

  const cancelPlacement = useCallback(() => setPlacingQueue([]), []);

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
          {
            printVariant: input.printVariant,
            finish: input.picture?.finish,
            mat: input.picture?.mat,
            cropZoom: input.picture?.cropZoom,
            panX: input.picture?.panX,
            panY: input.picture?.panY,
            imageDataUrl: input.picture?.imageDataUrl,
          },
        );
        // Placing onto an occupied anchor can bump that occupant onto the
        // board. The created row is not the whole answer then, so read the
        // list back rather than appending and leaving a stale depth behind.
        let after = await platform.listShelfObjects();
        setShelfObjects(after);
        flashAdded(created.id);
        // As with a drag, the row's lean re-settle can shift the anchor
        // under the new piece; correct the offset once the paint is stable
        // so the piece stands exactly where its preview stood.
        if (
          input.depth !== "board" &&
          input.previewLeftStrip !== undefined
        ) {
          const drift = await landedDriftPx(
            input.shelfId,
            created.id,
            input.previewLeftStrip,
          );
          if (drift !== 0) {
            await platform.moveShelfObject(
              created.id,
              input.depth,
              input.anchorBookId,
              input.x + drift,
              input.afterBookId,
            );
            after = await platform.listShelfObjects();
            setShelfObjects(after);
          }
        }
        // The Undo toast ("Placed a decoration") is the placement's only
        // receipt; refusals below still speak through `sayObject`.
        onPlaced?.(before, after);
        setAddedCount((count) => count + 1);
        // The next queued piece, if any, goes straight into hand.
        setPlacingQueue((queue) => queue.slice(1));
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
    placingSelection,
    addedCount,
    openDecorate,
    closeDecorate,
    pickDecorateKind,
    cancelPlacement,
    placeDecorateObject,
    leaveEditMode,
  };
}
