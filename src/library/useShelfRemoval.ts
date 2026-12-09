import { useCallback, useEffect, useState } from "react";

import type {
  Book,
  Shelf,
  ShelfObject,
  ShelfObjectKind,
  ShelfStack,
} from "../platform";

/** One object's short spoken name, for the counts a muted plate recites. */
const OBJECT_NOUNS: Record<ShelfObjectKind, string> = {
  plant: "a plant",
  candle: "a candle",
  frame: "a framed print",
  skull: "a skull",
  car: "a toy car",
  lantern: "a lantern",
  hourglass: "an hourglass",
  alarmclock: "an alarm clock",
  globe: "a globe",
  owl: "an owl",
  photo: "a framed photo",
};

/** Join spoken parts the plain way: "a", "a and b", "a, b and c". */
function joinParts(parts: string[]): string {
  if (parts.length <= 1) return parts[0] ?? "";
  if (parts.length === 2) return `${parts[0]} and ${parts[1]}`;
  return `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}`;
}

/**
 * What a shelf still holds, spoken as counts: books by number, a lone object
 * by its kind ("a plant"), several as decorations, piles as piles. Composed
 * client-side from the wall's own lists; the backend's refusal stays the
 * authority if the lists ever disagree with it.
 */
export function describeShelfContents(
  books: readonly Book[],
  objects: readonly ShelfObject[],
  stacks: readonly ShelfStack[],
): string {
  const parts: string[] = [];
  if (books.length > 0) {
    parts.push(`${books.length} book${books.length === 1 ? "" : "s"}`);
  }
  if (objects.length === 1) {
    parts.push(OBJECT_NOUNS[objects[0].kind]);
  } else if (objects.length > 1) {
    parts.push(`${objects.length} decorations`);
  }
  if (stacks.length === 1) {
    parts.push("a pile");
  } else if (stacks.length > 1) {
    parts.push(`${stacks.length} piles`);
  }
  return joinParts(parts);
}

export type ShelfPlateKind = "remove" | "not-empty" | "last";

export interface ShelfPlateState {
  kind: ShelfPlateKind;
  /** The pill's own words: Remove, Not empty or Last shelf. */
  label: string;
  removable: boolean;
  /** Why not, spoken in the dock when a muted plate is tapped. */
  reason: string | null;
}

/**
 * One case's removal plate while the dock is armed. The last shelf (the
 * wall's only shelf) can never go, and that refusal outranks the counts,
 * exactly as the backend checks it first.
 */
export function shelfPlateState(
  books: readonly Book[],
  objects: readonly ShelfObject[],
  stacks: readonly ShelfStack[],
  isOnlyShelf: boolean,
): ShelfPlateState {
  if (isOnlyShelf) {
    return {
      kind: "last",
      label: "Last shelf",
      removable: false,
      reason: "Every library needs at least one shelf.",
    };
  }
  if (books.length > 0 || objects.length > 0 || stacks.length > 0) {
    const held = books.length + objects.length + stacks.length;
    const pronoun = held === 1 ? "it" : "them";
    return {
      kind: "not-empty",
      label: "Not empty",
      removable: false,
      reason: `This shelf still holds ${describeShelfContents(books, objects, stacks)}. Move ${pronoun} off first, then remove it.`,
    };
  }
  return { kind: "remove", label: "Remove", removable: true, reason: null };
}

interface UseShelfRemovalArgs {
  editMode: boolean;
  shelves: Shelf[] | null;
  booksByShelf: Map<number, Book[]>;
  objectsByShelf: Map<number, ShelfObject[]>;
  stacksByShelf: Map<number, ShelfStack[]>;
  /** Commit through the wall's existing delete (and its Undo ledger). */
  onRemoveShelf: (shelf: Shelf) => Promise<void> | void;
}

/**
 * The dock's Remove-shelf targeting state, kept out of the wall component:
 * armed or not, which empty shelf awaits confirmation, and the last refusal
 * a muted plate spoke. Leaving Edit disarms everything; confirming a
 * removal returns to targeting, so a second empty shelf can go without
 * re-arming from the dock.
 */
export function useShelfRemoval({
  editMode,
  shelves,
  booksByShelf,
  objectsByShelf,
  stacksByShelf,
  onRemoveShelf,
}: UseShelfRemovalArgs) {
  const [armed, setArmed] = useState(false);
  const [confirmShelfId, setConfirmShelfId] = useState<number | null>(null);
  const [reason, setReason] = useState<string | null>(null);

  useEffect(() => {
    if (!editMode) {
      setArmed(false);
      setConfirmShelfId(null);
      setReason(null);
    }
  }, [editMode]);

  const toggleArmed = useCallback(() => {
    setArmed((current) => !current);
    setConfirmShelfId(null);
    setReason(null);
  }, []);

  const cancelArmed = useCallback(() => {
    setArmed(false);
    setConfirmShelfId(null);
    setReason(null);
  }, []);

  /** A plate tap: an empty shelf asks in the dock, a muted one explains. */
  const targetShelf = useCallback(
    (shelf: Shelf) => {
      if (!shelves) return;
      const plate = shelfPlateState(
        booksByShelf.get(shelf.id) ?? [],
        objectsByShelf.get(shelf.id) ?? [],
        stacksByShelf.get(shelf.id) ?? [],
        shelves.length === 1,
      );
      if (plate.removable) {
        setConfirmShelfId(shelf.id);
        setReason(null);
      } else {
        setConfirmShelfId(null);
        setReason(plate.reason);
      }
    },
    [booksByShelf, objectsByShelf, shelves, stacksByShelf],
  );

  const confirmShelf =
    confirmShelfId === null
      ? null
      : (shelves?.find((shelf) => shelf.id === confirmShelfId) ?? null);

  /** Commit, then stay armed: the next empty shelf needs no re-arming. */
  const confirmRemove = useCallback(async () => {
    if (!confirmShelf) return;
    setConfirmShelfId(null);
    setReason(null);
    await onRemoveShelf(confirmShelf);
  }, [confirmShelf, onRemoveShelf]);

  /** Keep it: back to targeting, plates still showing. */
  const keepShelf = useCallback(() => {
    setConfirmShelfId(null);
    setReason(null);
  }, []);

  return {
    armed,
    confirmShelf,
    reason,
    toggleArmed,
    cancelArmed,
    targetShelf,
    confirmRemove,
    keepShelf,
  };
}
