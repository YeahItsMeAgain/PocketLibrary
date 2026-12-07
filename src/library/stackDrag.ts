/**
 * The stack gesture's decisions, kept out of the drag hook so they can be
 * tested without a browser.
 *
 * Three gestures share a spine, and this module is where they are told apart
 * (`useShelfDrag.ts` wires it to the pointer):
 *
 * 1. **Foot** — a press in the bottom sliver of a spine slides that book's
 *    foot (`footDrag.ts`). Decided before any of this runs.
 * 2. **Reorder** — a sideways drag. Chosen when the gesture never rose
 *    {@link STACK_TRAVEL_PX} and its peak upward travel never reached
 *    {@link STACK_LIFT_PX}, so a 24 px nudge can only reorder and can never
 *    quietly lay a book flat.
 * 3. **Stack** — a *deliberate vertical lift* (the peak, not the finger's final
 *    y, so lowering the hand onto the target still counts), **or** a release
 *    that lands on a neighbouring book's upper half after the drag rose (the
 *    grab-and-lay feel: pick a book up, put it on another, done). A standing
 *    book dropped over another book forms a pile; dropped over a pile it joins
 *    at the seam under the finger. A band dragged out of its pile stands up;
 *    dragged sideways inside its pile it *places* (stores its own pose); dragged
 *    up or down it reorders.
 *
 * A band is already lying flat, so it needs no vertical intent: leaving its
 * pile's span stands it up. It is never silently moved to another pile — the
 * reader lays it down in a second, deliberate gesture.
 */

/**
 * How far the finger must rise above its press point to count as a lift.
 */
export const STACK_LIFT_PX = 40;

/**
 * How far a gesture must travel in one axis before the direction means
 * anything: below this the finger tapped, and the safe default (reorder)
 * stands.
 */
export const STACK_TRAVEL_PX = 8;

/**
 * The stagger a sideways lay may command, in CSS pixels. Mirrors
 * `pose_stack_band`'s `dx_px` limit in Rust and the mock; a gesture that
 * travels further is clamped rather than refused, so the reader always gets
 * the furthest legal stagger.
 */
export const STACK_DX_LIMIT_PX = 80;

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

/**
 * Whether the release point names the target book's **upper half**.
 *
 * This is the grab-and-lay path: the prototype's feel was "pick a book up, put
 * it on another", with no hold and no measurable lift. A release on the upper
 * half of a neighbour (above its painted vertical midline) is putting the book
 * down *onto* it; a release on the lower half is putting it down *beside* it,
 * which stays an ordinary reorder. Books stand 198–238 px tall, so the halves
 * are ~100 px each: the boundary sits far enough inside a target that a hand
 * aiming at the head cannot miss into "reorder" by a few px, and a hand aiming
 * at the row's body cannot accidentally stack.
 *
 * `y` is the release point in client y; `target.top`/`target.height` are the
 * painted box `rowItemAt` measured.
 */
export function droppedOnUpperHalf(target: RowItem, y: number): boolean {
  if (target.top === undefined || target.height === undefined) return false;
  return y <= target.top + target.height / 2;
}

/** One row item that a lifted or dropped book can be laid onto. */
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
  /** The item's painted top, in client y (`rowItemAt` fills it). */
  top?: number;
  /** The item's painted height, in client px (`rowItemAt` fills it). */
  height?: number;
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
 * leaves the ordinary reorder/home path to run; `place` poses one band inside
 * its own pile (ticket 03's overhang gap, carried by `poseStackBand`).
 */
export type StackPlan =
  | { action: "none" }
  | { action: "form"; baseBookId: number }
  | { action: "add"; stackId: number; position: number }
  | { action: "lift"; bookId: number }
  | { action: "place"; bookId: number; stackId: number; yawDeg: number; dxPx: number }
  | { action: "liftThenForm"; bookId: number; baseBookId: number }
  | { action: "reorder"; position: number };

/**
 * What the gesture did vertically, told apart on release:
 *
 * - `"lift"`: the peak cleared {@link STACK_LIFT_PX} above the source's own
 *   head — the deliberate "pick this up";
 * - `"droppedOn"`: the finger rose a little and came down on a neighbour's
 *   upper half — the grab-and-lay path;
 * - `"none"`: a sideways nudge, which can only ever reorder.
 */
export type StackIntent = "lift" | "droppedOn" | "none";

/** The three intent names, so callers never spell one wrong. */
export const STACK_INTENT = {
  lift: "lift",
  droppedOn: "droppedOn",
  none: "none",
} as const satisfies Record<StackIntent, StackIntent>;

/**
 * Classify a finished standing-book drag.
 *
 * A sideways drag stays a reorder even when the row's heights put the release
 * point inside the target's upper half: the finger must also have **risen**
 * by at least {@link STACK_TRAVEL_PX} at some point, which is what "lift this
 * up and lay it on that" looks like. Without that rise the gesture never meant
 * to stack, and this is the rule the "a sideways drag only reorders" spec
 * pins.
 */
export function stackIntentFor(args: {
  startY: number;
  peakY: number;
  sourceTop: number;
  releaseY: number;
  target: RowItem | null;
  /**
   * Whether the first sideways movement lifted the book (a direct drag) rather
   * than the long hold. A hold means "move this"; only a direct drag may lay
   * the book onto a neighbour without a measurable lift.
   */
  direct: boolean;
}): StackIntent {
  if (wantsStack(args.startY, args.peakY, args.sourceTop)) {
    return STACK_INTENT.lift;
  }
  if (
    args.direct &&
    args.target &&
    peakLiftPx(args.startY, args.peakY) >= STACK_TRAVEL_PX &&
    droppedOnUpperHalf(args.target, args.releaseY)
  ) {
    return STACK_INTENT.droppedOn;
  }
  return STACK_INTENT.none;
}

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
  /**
   * How the gesture meant to stack. A sideways drag (`"none"`) never forms,
   * adds or places: that guarantee is tested, and the prototype broke it once.
   */
  stackIntent: StackIntent;
  /** A band's finger is still inside its own pile's span. */
  withinSourceSpan: boolean;
  /** The seam under the finger in the target, bottom-first. */
  position: number;
  /** The target sits on the source shelf. */
  sameShelf: boolean;
  /**
   * The release point's client y. The book branch reads it against the
   * target's painted midline when the intent is `"droppedOn"`, so the rule and
   * the numbers live in one place.
   */
  clientY?: number;
  /**
   * The band gesture's travel: the release's offset from the press, in client
   * px. The `withinSourceSpan` branch reads its direction — the larger of the
   * two was the finger's intent — and its horizontal part becomes the placed
   * band's stagger, clamped to {@link STACK_DX_LIMIT_PX}.
   */
  travel?: { dx: number; dy: number };
  /**
   * The dragged band's stored yaw, when the caller can read it. A place keeps
   * the band's turn: the gesture only staggers it sideways, so resetting the
   * yaw would silently flatten a band the reader had already turned.
   */
  bandYawDeg?: number;
}): StackPlan {
  const {
    source,
    target,
    stackIntent,
    withinSourceSpan,
    position,
    sameShelf,
    clientY,
    travel,
    bandYawDeg,
  } = args;

  if (source.kind === "band") {
    // A band leaving its pile stands up — unless the release named a standing
    // book's upper half, which is the grab-and-lay path: the band joins that
    // book as a new pile, without a second gesture. Storage has no direct
    // band-to-standing-book command, so the caller composes lift + form; the
    // plan just names it.
    if (!withinSourceSpan) {
      const onUpperHalf =
        !!target &&
        droppedOnUpperHalf(target, clientY ?? Number.NEGATIVE_INFINITY) &&
        sameShelf;
      if (onUpperHalf && target.kind === "spine" && target.bookId !== source.bookId) {
        return { action: "liftThenForm", baseBookId: target.bookId, bookId: source.bookId };
      }
      if (onUpperHalf && target.kind === "stack") {
        return {
          action: "add",
          stackId: target.stackId ?? target.bookId,
          position,
        };
      }
      return { action: "lift", bookId: source.bookId };
    }
    // Inside the pile, the travel direction decides: more sideways than
    // vertical was a *place* (turn or stagger one band, the ticket's
    // overhang-against-real-neighbours case); more vertical was a lift and
    // drop, which reorders exactly as before.
    if (travel) {
      const sideways =
        Math.abs(travel.dx) > Math.abs(travel.dy) &&
        Math.abs(travel.dx) >= STACK_TRAVEL_PX;
      if (sideways) {
        return {
          action: "place",
          bookId: source.bookId,
          stackId: source.stackId,
          yawDeg: bandYawDeg ?? 0,
          dxPx: Math.max(
            -STACK_DX_LIMIT_PX,
            Math.min(STACK_DX_LIMIT_PX, travel.dx),
          ),
        };
      }
    }
    return { action: "reorder", position };
  }

  if (stackIntent === "none" || !target || !sameShelf) return NONE;
  if (
    stackIntent === "droppedOn" &&
    (clientY === undefined || !droppedOnUpperHalf(target, clientY))
  ) {
    // The grab-and-lay path never fires without the midline under the finger:
    // a release on the lower half is putting the book down beside it, which
    // stays an ordinary reorder.
    return NONE;
  }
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
