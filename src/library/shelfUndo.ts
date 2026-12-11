import type { Book, ShelfObject, ShelfStack, StackBand } from "../platform";

/**
 * The shelf wall's Undo ledger entries, as pure data.
 *
 * Every entry carries the *previous* state of exactly what an action touched,
 * so Undo can put the wall back without guessing. The history itself lives in
 * `useShelfUndo`; this module only snapshots, orders the restore, and names the
 * action. Keeping it pure is what lets the stack/layout diff be tested without
 * a browser or a database.
 */

/** One book's stored row place and lean. */
export interface BookPlacement {
  id: number;
  shelfId: number | null;
  slotIndex: number | null;
  leanDeg: number;
}

/** One pile's stored bands, bottom-first. */
export interface StackSnapshot {
  stackId: number;
  shelfId: number;
  bands: StackBand[];
}

/** A book move or a pile change: restore placements and piles together. */
export interface WallUndo {
  kind: "wall";
  label: string;
  /** Previous book placements, in restore order. */
  books: BookPlacement[];
  /** Previous piles that must be rebuilt, bottom-first. */
  stacks: StackSnapshot[];
  /** Whether the action changed piles (different from a plain book move). */
  stacksChanged: boolean;
  /** Every book the action touched, for stale checks and dissolving piles. */
  bookIds: number[];
}

export interface LeanUndo {
  kind: "lean";
  label: string;
  bookId: number;
  previousLean: number;
  appliedLean: number;
}

/** An object move (`before` and `after`), removal (`after` null) or placement. */
export interface ObjectUndo {
  kind: "object";
  label: string;
  before: ShelfObject | null;
  after: ShelfObject | null;
}

/**
 * One placement, reconciled as a whole object list.
 *
 * Placing a piece can bump an occupant (a candle in `front` of a book moves to
 * the board). Removing only the new row would leave the wall changed, so the
 * ledger keeps the list on both sides and restores every affected seat.
 */
export interface ObjectsUndo {
  kind: "objects";
  label: string;
  before: ShelfObject[];
  after: ShelfObject[];
}

export interface ShelfAddUndo {
  kind: "shelf-add";
  label: string;
  shelfId: number;
}

export interface ShelfDeleteUndo {
  kind: "shelf-delete";
  label: string;
  shelfId: number;
  ordinal: number;
  widthPx: number;
}

export type UndoEntry =
  | WallUndo
  | LeanUndo
  | ObjectUndo
  | ObjectsUndo
  | ShelfAddUndo
  | ShelfDeleteUndo;

/** The history is small and local: one wall session, most recent last. */
export const UNDO_LIMIT = 20;

/** One book's current placement and lean, copied off the live row. */
export function bookPlacement(book: Book): BookPlacement {
  return {
    id: book.id,
    shelfId: book.shelfId,
    slotIndex: book.slotIndex,
    leanDeg: book.leanDeg ?? 0,
  };
}

/**
 * The order an undo must write placements in: by shelf, then by slot.
 *
 * `moveBook` inserts at an index among the books already there, so restoring
 * left-to-right rebuilds each row deterministically. A cross-shelf restore
 * likewise leaves the source shelf before the target is rebuilt.
 */
export function restoreOrder(
  books: readonly BookPlacement[],
): BookPlacement[] {
  return [...books].sort((left, right) => {
    const shelf = (left.shelfId ?? Number.MAX_SAFE_INTEGER) -
      (right.shelfId ?? Number.MAX_SAFE_INTEGER);
    if (shelf !== 0) return shelf;
    return (left.slotIndex ?? 0) - (right.slotIndex ?? 0);
  });
}

/** Snapshot the current placements of a set of books, in restore order. */
export function moveUndo(
  beforeBooks: readonly Book[],
  label = "Moved a book",
): WallUndo {
  const books = restoreOrder(beforeBooks.map(bookPlacement));
  return {
    kind: "wall",
    label,
    books,
    stacks: [],
    stacksChanged: false,
    bookIds: books.map((book) => book.id),
  };
}

/** Copy the piles that touch `bookIds`, so later mutations cannot reach them. */
export function stackSnapshots(
  stacks: readonly ShelfStack[],
  bookIds: readonly number[],
): StackSnapshot[] {
  const touched = new Set(bookIds);
  return stacks
    .filter((stack) => stack.bands.some((band) => touched.has(band.bookId)))
    .map((stack) => ({
      stackId: stack.stackId,
      shelfId: stack.shelfId,
      bands: stack.bands.map((band) => ({ ...band })),
    }));
}

/** Snapshot the piles an action touched, for the Undo ledger. */
export function stackUndo(
  beforeStacks: readonly ShelfStack[],
  bookIds: readonly number[],
  label: string,
): WallUndo {
  const ids = [...new Set(bookIds)];
  return {
    kind: "wall",
    label,
    books: [],
    stacks: stackSnapshots(beforeStacks, ids),
    stacksChanged: true,
    bookIds: ids,
  };
}

/** The stored lean before an Edit pose, so Undo can put it back. */
export function leanUndo(
  bookId: number,
  previousLean: number,
  appliedLean: number,
  label = "Leaned a book",
): LeanUndo {
  return { kind: "lean", label, bookId, previousLean, appliedLean };
}

/** A decoration's previous and committed state, or one side of it. */
export function objectUndo(
  before: ShelfObject | null,
  after: ShelfObject | null,
  label: string,
): ObjectUndo {
  return {
    kind: "object",
    label,
    before: before ? { ...before } : null,
    after: after ? { ...after } : null,
  };
}

/**
 * A placement that may have bumped other objects. Both lists are copied so the
 * ledger keeps the wall exactly as it stood before and after the one action.
 */
export function objectsUndo(
  before: readonly ShelfObject[],
  after: readonly ShelfObject[],
  label: string,
): ObjectsUndo {
  return {
    kind: "objects",
    label,
    before: before.map((object) => ({ ...object })),
    after: after.map((object) => ({ ...object })),
  };
}

/** Keep the most recent `cap` entries, oldest first. */
export function trimHistory(
  history: readonly UndoEntry[],
  cap = UNDO_LIMIT,
): UndoEntry[] {
  return history.length > cap ? history.slice(history.length - cap) : [...history];
}
