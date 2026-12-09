import type { Shelf } from "../platform";
import { SHELF_UNIT_PX } from "./window";

export interface ShelfGeometry {
  left: number;
  top: number;
  right: number;
  bottom: number;
  /**
   * The drawn board's width, in css px (the flex row's own box). A stored
   * shelf width can be wider than the case, so room checks clamp to this.
   */
  boardWidth: number;
  slots: Array<{ bookId: number; center: number }>;
  /** Every row item, standing spine or pile, in row order. */
  items: Array<{
    kind: "spine" | "stack";
    bookId: number;
    stackId: number | null;
    left: number;
    right: number;
    /** The item's painted top, in client coordinates. */
    top: number;
    /**
     * The item's painted bottom, in client coordinates. The drop rule reads
     * the release zone reads off it (`targetAcceptsRelease`).
     */
    bottom: number;
  }>;
}

/**
 * Measure the mounted shelves around the current scroll position. The wall
 * mounts a scroll window and reuses slot nodes, so only the few visible cases
 * are measured; a lift never forces layout across the whole library.
 */
export function measureShelfGeometry(
  wall: HTMLElement | null,
  shelves: readonly Shelf[],
): Map<number, ShelfGeometry> {
  const next = new Map<number, ShelfGeometry>();
  if (!wall) return next;
  const startedAt = performance.now();
  const firstSection = wall.querySelector<HTMLElement>(
    "section[data-shelf-id]",
  );
  if (!firstSection || shelves.length === 0) return next;
  const firstId = Number(firstSection.dataset.shelfId);
  const firstIndex = Math.max(
    0,
    shelves.findIndex((shelf) => shelf.id === firstId),
  );
  const scrollY = window.scrollY;
  const viewport = window.innerHeight || 844;
  const firstTop = firstSection.getBoundingClientRect().top + scrollY;
  // Shelf heights are fixed for a non-empty case, so the visible window can
  // be selected arithmetically. Only those few sections are measured; the
  // former whole-library sweep forced layout for every skipped shelf.
  const startIndex = Math.max(
    0,
    firstIndex + Math.floor((scrollY - firstTop) / SHELF_UNIT_PX) - 1,
  );
  const endIndex = Math.min(
    shelves.length,
    firstIndex +
      Math.ceil((scrollY + viewport - firstTop) / SHELF_UNIT_PX) +
      2,
  );
  for (let index = startIndex; index < endIndex; index += 1) {
    const shelf = shelves[index];
    if (!shelf) continue;
    const section = wall.querySelector<HTMLElement>(
      `section[data-shelf-id="${shelf.id}"]`,
    );
    if (!section) continue;
    const rect = section.getBoundingClientRect();
    if (rect.bottom < -240 || rect.top > viewport + 240) continue;
    // Derive slot centres from the laid-out spines themselves instead of
    // re-deriving the flex distribution. That keeps drag geometry in step
    // with the packed-left shelf, with flex shrink, and with the preview
    // reorder that replaces the DOM order mid-gesture. offsetLeft and
    // offsetWidth are layout values, so the lean rotation and the FLIP
    // transforms never skew the measurement.
    const strip = section.querySelector<HTMLElement>(".spines");
    const stripRect = strip ? strip.getBoundingClientRect() : rect;
    const elements = strip
      ? Array.from(strip.querySelectorAll<HTMLElement>(":scope > .spine"))
      : [];
    const slots: ShelfGeometry["slots"] = elements.map((element) => ({
      bookId: Number(element.dataset.bookId),
      center: stripRect.left + element.offsetLeft + element.offsetWidth / 2,
    }));
    // A pile is a row item too: it is addressed by its base book and occupies
    // its footprint, so a lifted book dropped on it joins the pile.
    const items: ShelfGeometry["items"] = rowsOf(strip ?? section, stripRect);
    next.set(shelf.id, {
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
      boardWidth: stripRect.width,
      slots,
      items: items.map((entry) => ({
        kind: entry.kind,
        bookId: entry.bookId,
        stackId: entry.stackId,
        left: entry.left,
        right: entry.right,
        top: entry.top,
        bottom: stripRect.bottom,
      })),
    });
  }
  try {
    performance.measure("pocketlibrary:measure-wall", {
      start: startedAt,
      end: performance.now(),
    });
  } catch {
    // Performance measurement is diagnostic only.
  }
  return next;
}

/** The row's items, spines and piles, in the order the flex row lays them. */
export function rowsOf(
  strip: HTMLElement,
  stripRect: { left: number; top: number; width: number; height: number; bottom: number },
): ShelfGeometry["items"] {
  const rows: ShelfGeometry["items"] = [];
  for (const child of Array.from(strip.children)) {
    const element = child as HTMLElement;
    if (element.matches(".v4-stack-item")) {
      const stackId = Number(element.dataset.bookId);
      rows.push({
        kind: "stack",
        bookId: stackId,
        stackId,
        left: stripRect.left + element.offsetLeft,
        right: stripRect.left + element.offsetLeft + element.offsetWidth,
        top: stripRect.bottom - element.offsetHeight,
        bottom: stripRect.bottom,
      });
      continue;
    }
    if (element.matches(".spine[data-book-id]")) {
      rows.push({
        kind: "spine",
        bookId: Number(element.dataset.bookId),
        stackId: null,
        left: stripRect.left + element.offsetLeft,
        right: stripRect.left + element.offsetLeft + element.offsetWidth,
        top: stripRect.bottom - element.offsetHeight,
        bottom: stripRect.bottom,
      });
    }
  }
  return rows.sort((left, right) => left.left - right.left);
}
