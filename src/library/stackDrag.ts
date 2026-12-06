import type { ShelfStack } from "../platform";

/**
 * The stack gesture's decisions, kept out of the drag hook so they can be
 * tested without a browser.
 *
 * Three gestures share a spine, and this module is where they are told apart
 * (`useShelfDrag.ts` wires it to the pointer):
 *
 * 1. **Foot** — a press in the bottom sliver of a spine slides that book's
 *    foot (`footDrag.ts`). Decided before any of this runs.
 * 2. **Reorder** — a long-press then a *sideways* drag. Chosen when the peak
 *    upward travel never reaches {@link STACK_LIFT_PX}, so a 24 px nudge can
 *    only reorder and can never quietly lay a book flat.
 * 3. **Stack** — a long-press then a *deliberate vertical lift* (the peak, not
 *    the finger's final y, so lowering the hand onto the target still counts).
 *    A standing book dropped over another book forms a pile; dropped over a
 *    pile it joins at the seam under the finger. A band dragged out of its pile
 *    stands up; dragged within its pile it reorders.
 *
 * A band is already lying flat, so it needs no vertical intent: leaving its
 * pile's span stands it up. It is never silently moved to another pile — the
 * reader lays it down in a second, deliberate gesture.
 */

/**
 * How far the finger must rise above its press point to count as a lift.
 */
export const STACK_LIFT_PX = 40;

/** The peak upward travel of a gesture: the highest point, not the last one. */
export function peakLiftPx(startY: number, peakY: number): number {
  return Math.max(0, startY - peakY);
}

/**
 * Whether a gesture is a deliberate lift that means "pick this up".
 *
 * Two conditions, because either alone lies:
 *
 * - the finger must rise at least {@link STACK_LIFT_PX}; and
 * - the highest point must be **above the source book's own head**.
 *
 * The second is what keeps a sideways reorder honest. Books are bottom-aligned
 * and 198–238 px tall, so dragging from a short book to a taller neighbour's
 * head rises ~40 px without ever leaving the book's own height — the exact move
 * `tests/e2e/shelf-lean.spec.ts` makes, which must stay a reorder. Requiring
 * the finger to clear the source's own top edge means the book is visibly
 * picked up out of the row. The prototype fired on a 24 px nudge because it
 * tested the bare rise alone.
 *
 * `sourceTop` is the source element's layout top in client y.
 */
export function wantsStack(
  startY: number,
  peakY: number,
  sourceTop: number,
): boolean {
  return (
    peakLiftPx(startY, peakY) >= STACK_LIFT_PX && peakY < sourceTop - 2
  );
}

/** One row item that a lifted book can be laid onto. */
export interface RowItem {
  kind: "spine" | "stack";
  /** A spine's book id, or a pile's base book id (its `stackId`). */
  bookId: number;
  /** The pile's id, or null for a standing spine. */
  stackId: number | null;
  /** Layout left edge inside the strip. */
  left: number;
  /** Layout right edge inside the strip. */
  right: number;
}

/**
 * The row item nearest a horizontal point. A lifted finger is usually above the
 * row by the time it is over the destination, so only x is consulted — the same
 * rule the prototype found predictable. Ties go to the nearer item, then left.
 */
export function itemAtX(
  items: readonly RowItem[],
  x: number,
): RowItem | null {
  let best: RowItem | null = null;
  let bestDistance = Number.POSITIVE_INFINITY;
  for (const item of items) {
    const distance =
      x < item.left ? item.left - x : x > item.right ? x - item.right : 0;
    if (distance < bestDistance) {
      bestDistance = distance;
      best = item;
    }
  }
  return best;
}

/**
 * The bottom-first insertion seam at a screen y inside a pile.
 *
 * Bands are drawn bottom-first, so a band's centre y *decreases* as its
 * position rises. The seam a finger is pointing at is the number of bands whose
 * centre sits below it: at the very bottom that is 0 (the base), at the very
 * top it is `count` (on top). The moving band is excluded from `centresY` so a
 * reorder names a seam in the pile it will have once the band is out.
 */
export function bandPositionAt(
  centresY: readonly number[],
  clientY: number,
): number {
  let position = 0;
  for (const centre of centresY) {
    if (centre > clientY) position += 1;
  }
  return position;
}

/** What the pointer was carrying. */
export type DragSource =
  | { kind: "book"; bookId: number }
  | { kind: "band"; bookId: number; stackId: number };

/**
 * The action a stack gesture commits. `none` means "not a stack gesture" and
 * leaves the ordinary reorder/home path to run.
 */
export type StackPlan =
  | { action: "none" }
  | { action: "form"; baseBookId: number }
  | { action: "add"; stackId: number; position: number }
  | { action: "lift"; bookId: number }
  | { action: "reorder"; position: number };

const NONE: StackPlan = { action: "none" };

/**
 * Decide what a finished stack gesture commits.
 *
 * `target` is the row item under the finger's x on the destination shelf, or
 * null when the finger left the row. `position` is the seam under the finger in
 * that target (see {@link bandPositionAt}). `withinSourceSpan` says whether a
 * dragged band is still horizontally inside its own pile. `sameShelf` is
 * required for forming or joining: a pile is made of books on one shelf, and a
 * cross-shelf drop stays an ordinary move.
 */
export function planStackDrop(args: {
  source: DragSource;
  target: RowItem | null;
  /** The peak lift passed {@link STACK_LIFT_PX}. */
  stackIntent: boolean;
  /** A band's finger is still inside its own pile's span. */
  withinSourceSpan: boolean;
  /** The seam under the finger in the target, bottom-first. */
  position: number;
  /** The target sits on the source shelf. */
  sameShelf: boolean;
}): StackPlan {
  const {
    source,
    target,
    stackIntent,
    withinSourceSpan,
    position,
    sameShelf,
  } = args;

  if (source.kind === "band") {
    // A band leaving its pile stands up. Sideways travel is enough: the book is
    // already lying flat, so no lift is needed to say "take it out".
    if (!withinSourceSpan) return { action: "lift", bookId: source.bookId };
    return { action: "reorder", position };
  }

  if (!stackIntent || !target || !sameShelf) return NONE;
  if (target.kind === "stack") {
    return {
      action: "add",
      stackId: target.stackId ?? target.bookId,
      position,
    };
  }
  if (target.bookId === source.bookId) return NONE;
  return { action: "form", baseBookId: target.bookId };
}

/** The pile on a shelf with this id, if any. */
export function stackById(
  stacks: readonly ShelfStack[],
  stackId: number,
): ShelfStack | undefined {
  return stacks.find((stack) => stack.stackId === stackId);
}
