import type { Book } from "../platform";
import { shelfSpineStyle } from "./spine.ts";

/**
 * How much of a shelf a row of books spends, in CSS pixels.
 *
 * A shelf's `widthPx` is a budget, not a slot count, and the wall packs spines
 * left with the hand-placed seam between them (`.v4-books` in
 * `src/styles/wall.css`). The seam is the prototype's Flush preset converted to
 * css px: 16 scene px on the prototype's 560 scene-px case, at the phone's
 * ~0.6607 scale (README, "a packed row leaves ~10px of seam"), which lands at
 * 10.57 ≈ 11 css px. The Rust side (`core/src/shelf_room.rs`) applies the same
 * rule when it decides whether a move fits; keeping this module pure means the
 * wall, the drag and the unit tests all ask one question without a browser.
 */
export const SPINE_GAP_PX = 11;

/** The gaps a row of `books` spines spends. */
export function gapsFor(books: number): number {
  return books <= 0 ? 0 : (books - 1) * SPINE_GAP_PX;
}

/** The room a row of spines spends: widths plus the gaps between them. */
export function usedPx(widths: readonly number[]): number {
  return widths.reduce((total, width) => total + width, gapsFor(widths.length));
}

/**
 * What is left of a shelf's budget, never negative. Rounded to whole px:
 * a measured room (a strip's client width) is fractional, but every room
 * number a reader sees — and the core's `free_px` on the wire — is a whole
 * pixel, so the fraction never leaks into a notice.
 */
export function freePx(roomPx: number, used: number): number {
  return Math.round(Math.max(0, roomPx - used));
}

/** What adding one spine to a row of `books` would spend, gap included. */
export function neededPx(books: number, widthPx: number): number {
  return widthPx + (books > 0 ? SPINE_GAP_PX : 0);
}

/** Whether a shelf holding `books` spines can take another of `widthPx`. */
export function fits(
  roomPx: number,
  books: number,
  used: number,
  widthPx: number,
): boolean {
  return used + neededPx(books, widthPx) <= roomPx;
}

/** The width one book's spine is drawn at, from its binding identity. */
export function bookWidthPx(book: Book): number {
  return shelfSpineStyle(book).width;
}

/** What a shelf's books spend right now. */
export function shelfUsedPx(books: readonly Book[]): number {
  return usedPx(books.map(bookWidthPx));
}

/** The room a shelf needs to hold a set of books, never below 1. */
export function requiredRoomPx(widths: readonly number[]): number {
  return Math.max(1, usedPx(widths));
}
