import type { Book, Room, Shelf, ShelfObject } from "../types";
import {
  bookWidthPx,
  fits,
  freePx,
  shelfUsedPx,
} from "../../library/shelfRoom";
import { shelfItemsUsedPx } from "../../library/shelfObjectPlan";

/**
 * Shelf room for the mock platform.
 *
 * The mock answers the same room questions as the real core, from the same
 * pure arithmetic in `src/library/shelfRoom.ts`. Kept apart from the command
 * closure so the mock's shelf rows read like the service's.
 */

/**
 * The width a shelf gets when the mock has to create one: the drawn phone
 * board, mirroring `DEFAULT_SHELF_WIDTH_PX` in the core. Automatic placement
 * caps at the same board, so a mock shelf stored wider is never packed past
 * what the case paints.
 */
export const DEFAULT_SHELF_WIDTH_PX = 352;

/** Whether automatic placement can spend `widthPx` more here, gap included. */
export function shelfHasRoom(
  shelf: Shelf,
  row: Book[],
  widthPx: number,
): boolean {
  const board = Math.min(shelf.widthPx, DEFAULT_SHELF_WIDTH_PX);
  return fits(board, row.length, shelfUsedPx(row), widthPx);
}

/** The lowest shelf with room for one more spine, in ordinal order. */
export function findShelfWithRoom(
  shelves: readonly Shelf[],
  books: readonly Book[],
  widthPx: number,
): Shelf | undefined {
  return shelves.find((shelf) =>
    shelfHasRoom(
      shelf,
      books.filter((book) => book.shelfId === shelf.id),
      widthPx,
    ),
  );
}

/** The room a shelf's row spends, spines and its board objects together. */
export function shelfUsedWithObjects(
  books: readonly Book[],
  objects: readonly ShelfObject[],
): number {
  if (objects.length === 0) return shelfUsedPx(books);
  return shelfItemsUsedPx(
    books.map(bookWidthPx),
    objects,
  );
}

/** One shelf's used and free room, as the command returns it. */
export function shelfRoomOf(
  shelf: Shelf,
  row: Book[],
  objects: readonly ShelfObject[] = [],
): Room {
  const used = shelfUsedWithObjects(row, objects);
  return {
    shelfId: shelf.id,
    widthPx: shelf.widthPx,
    usedPx: used,
    freePx: freePx(shelf.widthPx, used),
  };
}

/** The mock's error for an invalid shelf width, or null when it is valid. */
export function shelfWidthError(
  widthPx: number,
): { code: string; message: string } | null {
  return Number.isInteger(widthPx) && widthPx >= 1
    ? null
    : {
        code: "invalid_shelf_width",
        message: "A shelf needs a width of at least one pixel.",
      };
}

/** The mock's refusal for a shelf narrower than the books it holds. */
export function tooNarrowError(
  usedPx: number,
  widthPx: number,
): { code: string; message: string } {
  return {
    code: "shelf_too_narrow",
    message: `That shelf already holds ${Math.round(usedPx)} px of books, more than the ${Math.round(widthPx)} px asked for.`,
  };
}

/** The mock's refusal for a move onto a shelf with no room. */
export function noRoomError(
  books: number,
  widthPx: number,
  roomPx: number,
  usedPx: number,
): { code: string; message: string } {
  const needed = Math.round(widthPx + (books > 0 ? 1 : 0));
  return {
    code: "shelf_full",
    message: `That shelf has no room left: it needs ${needed} px and has ${Math.round(Math.max(0, roomPx - usedPx))} px free.`,
  };
}

/**
 * A downloaded book's spine width before it has an id: the identity the wall
 * will draw from its title and authors, since no content hash exists yet.
 */
export function downloadBookWidth(download: {
  format: Book["format"];
  title: string;
  authors: string[];
}): number {
  return bookWidthPx({
    id: 0,
    contentHash: "",
    format: download.format,
    title: download.title,
    authors: download.authors,
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: null,
    identifier: null,
    pageCount: null,
    addedAt: 0,
    shelfId: null,
    slotIndex: null,
    readingStatus: "unread",
    labels: [],
  });
}
