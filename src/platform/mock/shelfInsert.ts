import type { Shelf } from "../types";

/**
 * Insert one shelf at its ordinal and shift later shelves up, as the core
 * transaction does.
 *
 * This is the mock side of `create_shelf_at`: Undo restores a deleted shelf to
 * the place it stood, so a restored middle shelf moves the later cases down one
 * ordinal rather than appending.
 */

/** Stamped with the id the caller allocated, after width and ordinal checks. */
export function shelfForInsert(
  shelves: readonly Shelf[],
  widthPx: number,
  ordinal: number,
  id: number,
): Shelf {
  if (!Number.isInteger(widthPx) || widthPx < 1) {
    throw {
      code: "invalid_shelf_width",
      message: "A shelf needs a width of at least one pixel.",
    };
  }
  if (!Number.isInteger(ordinal) || ordinal < 0 || ordinal > shelves.length) {
    throw {
      code: "invalid_shelf_ordinal",
      message: "That shelf position does not exist.",
    };
  }
  return { id, ordinal, widthPx };
}

/** Put the stamped shelf in place, moving every later ordinal up one. */
export function shelvesAfterInsert(
  shelves: readonly Shelf[],
  shelf: Shelf,
): Shelf[] {
  return [
    ...shelves.map((candidate) =>
      candidate.ordinal >= shelf.ordinal
        ? { ...candidate, ordinal: candidate.ordinal + 1 }
        : candidate,
    ),
    { ...shelf },
  ].sort((left, right) => left.ordinal - right.ordinal);
}
