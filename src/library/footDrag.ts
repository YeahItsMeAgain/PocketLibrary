/**
 * The foot drag: a reader grabs the bottom sliver of a spine and slides that
 * book's foot along the board.
 *
 * This is pose, never placement. It writes `--foot` on the spine (composed into
 * the paint transform) and commits one `footOffset` into the book state when
 * the finger lifts. It never lifts a ghost, reorders, or changes a slot.
 *
 * The clamp is measured on the *painted* boxes of the immediate neighbours, so
 * a leaning neighbour's rotated head is respected, and it refuses with the
 * numbers rather than squeezing the book.
 */

import type { Dispatch, PointerEvent as ReactPointerEvent, SetStateAction } from "react";

import type { Book } from "../platform";
import { measureWithoutTransform } from "./domLayout";
import {
  clampFootOffset,
  type FootNeighbours,
  type FootShelf,
} from "./footPlacement";
import {
  FOOT_ZONE,
  layoutPaintedSpan,
  readFootOffset,
  spineLeanDegrees,
  writeFootOffset,
} from "./spine/footPaint";

const DRAG_THRESHOLD = 8;

/** A foot drag that is live on the page. */
interface FootGesture {
  book: Book;
  element: HTMLLIElement;
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  /** The offset when the finger went down. */
  startOffset: number;
  /** The span at offset 0, with the lean applied. */
  baseLeft: number;
  baseRight: number;
  neighbours: FootNeighbours;
  shelf: FootShelf;
  leaning: boolean;
  active: boolean;
  cleanup: () => void;
}

/** The painted neighbours either side of one book, on a laid-out strip. */
export function footNeighbours(
  strip: HTMLElement,
  bookId: number,
): { neighbours: FootNeighbours; shelf: FootShelf; baseLeft: number; baseRight: number } {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  const index = spines.findIndex(
    (spine) => Number(spine.dataset.bookId) === bookId,
  );
  const stripBox = strip.getBoundingClientRect();
  const shelf: FootShelf = {
    left: stripBox.left,
    right: stripBox.left + strip.clientWidth,
  };
  const neighbourSpan = (element: HTMLElement) =>
    layoutPaintedSpan(element, stripBox.left, stripBox.top, true);
  const ownSpan = (element: HTMLElement) =>
    layoutPaintedSpan(element, stripBox.left, stripBox.top);
  if (index < 0) {
    return { neighbours: {}, shelf, baseLeft: 0, baseRight: 0 };
  }
  const previous = index > 0 ? spines[index - 1] : null;
  const next = index < spines.length - 1 ? spines[index + 1] : null;
  const own = ownSpan(spines[index]);
  return {
    neighbours: {
      left: previous ? neighbourSpan(previous) : undefined,
      right: next ? neighbourSpan(next) : undefined,
    },
    shelf,
    baseLeft: own.left,
    baseRight: own.right,
  };
}

/** Is this pointer inside the bottom sliver of the book's own box? */
export function inFootZone(element: HTMLElement, y: number): boolean {
  // The zone is the bottom 18% of the book's *own* box, measured with its lean
  // suspended: a leaning spine's rotated bounding box is taller and wider, and
  // its lower edge is not where the foot sits.
  const rect = measureWithoutTransform(element, (box) => box);
  const height = rect.height * FOOT_ZONE;
  return y >= rect.bottom - height && y <= rect.bottom;
}

export interface FootDragOptions {
  setBooks: Dispatch<SetStateAction<Book[]>>;
  setNotice: (notice: string | null) => void;
  /**
   * Persist the pose the gesture just committed. Called once, on release,
   * after the book state is updated. The wall owns the store call so this
   * module stays a gesture.
   */
  persist: (bookId: number, offset: number) => void;
  /** Called when a drag should suppress the click that would otherwise open. */
  suppressClick: (until: number) => void;
}

/**
 * Start a foot drag for one spine. The caller has already decided the pointer
 * is in the foot zone; this owns the gesture, its listeners and its commit.
 */
export function startFootDrag(
  book: Book,
  element: HTMLLIElement,
  event: ReactPointerEvent<HTMLLIElement>,
  options: FootDragOptions,
): void {
  const strip = element.closest<HTMLElement>(".spines");
  if (!strip) return;
  const startOffset = readFootOffset(element);
  const { neighbours, shelf, baseLeft, baseRight } = footNeighbours(
    strip,
    book.id,
  );
  const gesture: FootGesture = {
    book,
    element,
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    lastX: event.clientX,
    startOffset,
    baseLeft,
    baseRight,
    neighbours,
    shelf,
    leaning: spineLeanDegrees(element) !== 0,
    active: false,
    cleanup: () => {},
  };
  const savedTransition = element.style.transition;

  const clampAt = (requested: number) =>
    clampFootOffset(
      {
        span: { left: gesture.baseLeft, right: gesture.baseRight },
        leaning: gesture.leaning,
      },
      gesture.neighbours,
      gesture.shelf,
      requested,
    );

  const onMove = (next: PointerEvent) => {
    if (next.pointerId !== gesture.pointerId) return;
    gesture.lastX = next.clientX;
    const dx = next.clientX - gesture.startX;
    const dy = next.clientY - gesture.startY;
    if (!gesture.active) {
      // Only a deliberate sideways gesture places a foot; a vertical swipe
      // still belongs to the wall's scroll.
      if (Math.abs(dx) < DRAG_THRESHOLD || Math.abs(dx) <= Math.abs(dy)) {
        return;
      }
      gesture.active = true;
      // The foot drag itself must not animate, and reduced motion is the same
      // rule: suspend the spine's transform transition for the drag.
      element.style.transition = "none";
      document.documentElement.classList.add("is-placing-foot");
    }
    if (next.cancelable) next.preventDefault();
    // Move the paint only. The reason for a clamped drag is shown once, on
    // release: re-rendering the wall on every pointermove to rewrite live
    // numbers would cost more than it tells the reader.
    writeFootOffset(element, clampAt(gesture.startOffset + dx).offset);
  };

  const onUp = (next: PointerEvent) => {
    if (next.type !== "pointercancel" && next.pointerId !== gesture.pointerId) {
      return;
    }
    gesture.cleanup();
    document.documentElement.classList.remove("is-placing-foot");
    element.style.transition = savedTransition;
    if (!gesture.active) return;
    if (next.cancelable) next.preventDefault();
    options.suppressClick(performance.now() + 700);
    if (next.type === "pointercancel") {
      // The gesture was taken away (scroll takeover, a system edge). Put the
      // book back where it was rather than committing a half drag.
      writeFootOffset(element, gesture.startOffset);
      options.setNotice(null);
      return;
    }
    const clamp = clampAt(
      gesture.startOffset + (gesture.lastX - gesture.startX),
    );
    writeFootOffset(element, clamp.offset);
    // Commit the pose into the book's state: one write at the end of the
    // gesture, not one per frame. Storage gets the same single commit.
    const nextOffset = clamp.offset;
    options.setBooks((current) =>
      current.map((candidate) =>
        candidate.id === book.id
          ? { ...candidate, footOffset: nextOffset }
          : candidate,
      ),
    );
    options.persist(book.id, nextOffset);
    options.setNotice(clamp.refusal);
  };

  const onTouchMove = (next: TouchEvent) => {
    if (gesture.active && next.cancelable) next.preventDefault();
  };
  window.addEventListener("pointermove", onMove, { passive: false });
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onUp);
  window.addEventListener("touchmove", onTouchMove, { passive: false });
  gesture.cleanup = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onUp);
    window.removeEventListener("touchmove", onTouchMove);
  };
}
