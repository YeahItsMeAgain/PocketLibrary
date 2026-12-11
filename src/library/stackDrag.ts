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
 * Deliberately forgiving: the old 40px-plus-clear-the-source's-head rule made
 * stacking hard on device (a natural pickup rarely clears the source's own
 * top before travelling sideways). A 24px upward displacement is a lift;
 * the release *zone* (see {@link inStackZone}) decides where it lands.
 */
export const STACK_LIFT_PX = 24;

/** How long a lifted finger must dwell over one target to mean "stack it". */
export const STACK_DWELL_MS = 150;

/** How far a target's drop zone extends past its painted box, each side. */
export const STACK_ZONE_EXPAND_PX = 20;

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

/**
 * How far an Edit-mode band drag must travel before it commits to one axis.
 * Below it the finger has not spoken yet; at it, the dominant axis owns the
 * gesture for its whole life.
 */
export const BAND_AXIS_LOCK_PX = 18;

/** The piled-book camera's turn rate: degrees of yaw per px of travel. */
export const BAND_YAW_DEG_PER_PX = 0.3;

/** The one degree of freedom an Edit band drag owns once its axis locks. */
export type BandAxis = "turn" | "slide";

/**
 * Which axis a band drag in Edit owns, from its travel so far: sideways
 * travel turns the band, vertical travel slides it. Until the travel is
 * unmistakable the drag owns nothing and poses nothing.
 *
 * Locking to the dominant axis — instead of posing yaw from the horizontal
 * travel and slide from the vertical travel at once — is what keeps a turn
 * in place: a turning finger arcs, and its vertical arc used to be written
 * into the band's `dxPx`, walking the band sideways out of pile alignment
 * while it turned.
 */
export function bandAxisForTravel(dx: number, dy: number): BandAxis | null {
  if (Math.max(Math.abs(dx), Math.abs(dy)) < BAND_AXIS_LOCK_PX) return null;
  return Math.abs(dx) >= Math.abs(dy) ? "turn" : "slide";
}

/**
 * The pose one locked band axis predicts: a turn changes only the yaw (the
 * slide stays at its stored `dxPx`), a slide changes only the `dxPx` (the
 * yaw stays at its stored turn). Both clamps are the stored pose's own
 * limits, so the preview can never promise a pose the commit would refuse.
 */
export function bandPoseForAxis(
  axis: BandAxis,
  baseYawDeg: number,
  baseDxPx: number,
  dx: number,
  dy: number,
): { yawDeg: number; dxPx: number } {
  if (axis === "turn") {
    return {
      yawDeg:
        Math.round(
          Math.max(
            -45,
            Math.min(45, baseYawDeg + dx * BAND_YAW_DEG_PER_PX),
          ) * 10,
        ) / 10,
      dxPx: baseDxPx,
    };
  }
  return {
    yawDeg: baseYawDeg,
    dxPx: Math.round(Math.max(-80, Math.min(80, baseDxPx + dy))),
  };
}

/** The peak upward travel of a gesture: the highest point, not the last one. */
export function peakLiftPx(startY: number, peakY: number): number {
  return Math.max(0, startY - peakY);
}

/**
 * Whether a gesture is a deliberate lift that means "pick this up": the
 * finger rose at least {@link STACK_LIFT_PX} at its peak.
 *
 * The old second condition — clearing the source book's own head — was
 * removed by the owner after device testing: a natural pickup travels
 * sideways before it clears a 200px-tall source, so stacks almost never
 * formed. What keeps a sideways reorder honest now is the release *zone*
 * (see {@link inStackZone}): a reorder drag releases low beside the target
 * or with no rise at all, and both stay reorders.
 *
 * `sourceTop` is retained in the signature for callers that measure it; the
 * rule no longer consults it.
 */
export function wantsStack(
  startY: number,
  peakY: number,
  _sourceTop: number,
): boolean {
  return peakLiftPx(startY, peakY) >= STACK_LIFT_PX;
}

/**
 * Whether a release at client y lands *on* this target rather than beside it.
 *
 * A standing book accepts a release across its **upper two-thirds** (and
 * anywhere above its head — the hand carries the book over the top), down to
 * a line a third of its height from the board; below that is beside.
 * A pile accepts anywhere on or above its painted box (the hand lays the
 * book down onto the pile). The old upper-half midline was halved by device
 * testing: aiming at a 30px-wide upright's head from a moving finger misses
 * the midline by a few px and silently reorders instead of stacking.
 */
export function targetAcceptsRelease(target: RowItem, y: number): boolean {
  if (target.top === undefined || target.height === undefined) return false;
  if (target.kind === "stack") {
    return y >= target.top - 36 && y <= target.top + target.height + 20;
  }
  return y >= target.top - 36 && y <= target.top + (2 * target.height) / 3;
}

/**
 * Whether a pointer at (x, y) is inside a target's forgiving drop zone: the
 * painted box expanded by {@link STACK_ZONE_EXPAND_PX} on each side, with
 * the y rule of {@link targetAcceptsRelease} (expanded zone, upper two-thirds
 * for an upright, anywhere on/above a pile).
 */
export function inStackZone(target: RowItem, x: number, y: number): boolean {
  if (x < target.left - STACK_ZONE_EXPAND_PX || x > target.right + STACK_ZONE_EXPAND_PX) {
    return false;
  }
  return targetAcceptsRelease(target, y);
}

/** The nearest row item whose drop zone contains (x, y), or null. */
export function stackZoneTarget(
  items: readonly RowItem[],
  x: number,
  y: number,
): RowItem | null {
  return itemAtX(
    items.filter((item) => inStackZone(item, x, y)),
    x,
  );
}

/** One measured shelf item, as `shelfGeometry` reports it. */
export interface MeasuredRowItem {
  kind: "spine" | "stack";
  bookId: number;
  stackId: number | null;
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/** Measured items as planner RowItems, excluding the dragged book itself. */
export function rowItemsOf(
  items: readonly MeasuredRowItem[],
  movingBookId: number,
): RowItem[] {
  return items
    .filter((item) => item.kind === "stack" || item.bookId !== movingBookId)
    .map((item) => ({
      kind: item.kind,
      bookId: item.bookId,
      stackId: item.stackId,
      left: item.left,
      right: item.right,
      top: item.top,
      height: item.bottom - item.top,
    }));
}

/** The row item whose forgiving drop zone contains (x, y), if any. */
export function rowItemInZone(
  items: readonly MeasuredRowItem[],
  x: number,
  y: number,
  movingBookId: number,
): RowItem | null {
  return stackZoneTarget(rowItemsOf(items, movingBookId), x, y);
}

/** The dwell state a drag gesture carries across pointer moves. */
export interface DwellState {
  dwellKey: string | null;
  dwellSince: number;
}

export function zoneKeyOf(target: RowItem | null): string | null {
  return target ? `${target.kind}:${target.bookId}` : null;
}

/** Track dwell over one zone target; true once it reaches the dwell. */
export function noteDwell(
  state: DwellState,
  target: RowItem | null,
  now: number,
): boolean {
  const key = zoneKeyOf(target);
  if (key !== state.dwellKey) {
    state.dwellKey = key;
    state.dwellSince = now;
    return false;
  }
  return key !== null && now - state.dwellSince >= STACK_DWELL_MS;
}

export function dwellSatisfied(
  state: DwellState,
  target: RowItem | null,
  now: number,
): boolean {
  return (
    target !== null &&
    state.dwellKey === zoneKeyOf(target) &&
    now - state.dwellSince >= STACK_DWELL_MS
  );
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
  | { action: "liftThenAdd"; bookId: number; stackId: number; position: number }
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
  /**
   * The lifted finger dwelled over this target for at least
   * {@link STACK_DWELL_MS}: a slow, deliberate hover means stack even with
   * little rise. The caller tracks the dwell; the zone decides where.
   */
  dwelled?: boolean;
}): StackIntent {
  if (args.dwelled) return STACK_INTENT.lift;
  if (wantsStack(args.startY, args.peakY, args.sourceTop)) {
    return STACK_INTENT.lift;
  }
  if (
    args.direct &&
    args.target &&
    peakLiftPx(args.startY, args.peakY) >= STACK_TRAVEL_PX &&
    targetAcceptsRelease(args.target, args.releaseY)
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
    // book (grab-and-lay: lift then form) or another pile (lift then add):
    // the band joins it without a second gesture. Storage has no direct
    // band-to-book/pile command, so the caller composes lift + form/add; the
    // plan just names it. (The cf0a6b9 "already in a stack" dead-end came
    // from planning a bare `add` for a band that was still in its own pile:
    // the service rightly refused a book already stacked. Lifting first is
    // the actionable path — top, middle, or bottom band alike.)
    if (!withinSourceSpan) {
      const inZone =
        !!target &&
        targetAcceptsRelease(target, clientY ?? Number.NEGATIVE_INFINITY) &&
        sameShelf;
      if (inZone && target.kind === "spine" && target.bookId !== source.bookId) {
        return { action: "liftThenForm", baseBookId: target.bookId, bookId: source.bookId };
      }
      if (
        inZone &&
        target.kind === "stack" &&
        (target.stackId ?? target.bookId) !== source.stackId
      ) {
        return {
          action: "liftThenAdd",
          bookId: source.bookId,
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
    (clientY === undefined || !targetAcceptsRelease(target, clientY))
  ) {
    // The grab-and-lay path never fires outside the release zone: a release
    // low beside the target is putting the book down beside it, which stays
    // an ordinary reorder. ("lift" intent is zone-resolved by the caller —
    // a null zone target never reaches this plan.)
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
