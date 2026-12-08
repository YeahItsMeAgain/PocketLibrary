import type { Shelf } from "../types";

/**
 * Deleting a shelf in the mock: the same rules and the same ordinal order as
 * the core.
 *
 * The last shelf always stays. Anything standing on a shelf blocks the delete
 * rather than being carried off or destroyed, and the refusal names the counts.
 * A deleted middle shelf closes its gap, so ordinal order stays the wall's
 * order and no ordinal is duplicated.
 */

/** One counted noun in a refusal, e.g. `1 book` or `2 books`. */
function counted(count: number, singular: string, plural: string): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

/** The mock's refusal for deleting the last shelf in the library. */
export function lastShelfError(): { code: string; message: string } {
  return {
    code: "last_shelf",
    message: "The last shelf cannot be deleted.",
  };
}

/** The mock's refusal for a shelf that still has something standing on it. */
export function shelfNotEmptyError(
  books: number,
  stacks: number,
  objects: number,
): { code: string; message: string } {
  const parts: string[] = [];
  if (books > 0) parts.push(counted(books, "book", "books"));
  if (stacks > 0) parts.push(counted(stacks, "stack", "stacks"));
  if (objects > 0) parts.push(counted(objects, "object", "objects"));
  return {
    code: "shelf_not_empty",
    message: `That shelf is not empty: ${parts.join(", ") || "something"} still on it.`,
  };
}

/** The mock's refusal for deleting one shelf, or null when it may be deleted. */
export function shelfDeleteRefusal(
  shelfCount: number,
  books: number,
  stacks: number,
  objects: number,
): { code: string; message: string } | null {
  if (shelfCount <= 1) return lastShelfError();
  if (books + stacks + objects > 0) {
    return shelfNotEmptyError(books, stacks, objects);
  }
  return null;
}

/**
 * Remove one shelf and close its ordinal gap, as the core transaction does.
 *
 * Later shelves move down one place, so the wall stays `0..len` and no two
 * shelves share an ordinal. The caller has already checked that the shelf
 * exists and is empty.
 */
export function shelvesAfterDelete(
  shelves: readonly Shelf[],
  shelfId: number,
): Shelf[] {
  const target = shelves.find((shelf) => shelf.id === shelfId);
  if (!target) return [...shelves];
  return shelves
    .filter((shelf) => shelf.id !== shelfId)
    .map((shelf) =>
      shelf.ordinal > target.ordinal
        ? { ...shelf, ordinal: shelf.ordinal - 1 }
        : shelf,
    );
}
