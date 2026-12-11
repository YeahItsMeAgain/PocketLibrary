/**
 * Foot placement in the DOM: one place that knows how a book's foot offset and
 * its lean share the same paint transform.
 *
 * The lean is `rotate(var(--lean))` on `.spine`, with `transform-origin` moved
 * to the foot corner on the lean's side. The offset is a `translateX` in that
 * same transform, written *before* the rotation, so the book slides along the
 * board and then tips about its own foot. A separate `transform` declaration
 * would simply lose to the stylesheet's.
 *
 * The offset is applied here, after `poseShelfLeans()` writes its margins, and
 * is never a margin itself: the planner clears margins on every re-plan.
 */

import {
  settleFootOffsets,
  type FootShelf,
  type FootSlot,
} from "../footPlacement";

/** The custom property the stylesheet's transform reads. */
export const FOOT_VAR = "--foot";

/** The bottom share of a spine that places the foot instead of the order. */
export const FOOT_ZONE = 0.18;

/** Write one book's foot offset, in scene px. */
export function writeFootOffset(element: HTMLElement, offset: number): void {
  element.style.setProperty(FOOT_VAR, `${offset}px`);
}

/** Read the offset back from the element (0 when it has none). */
export function readFootOffset(element: HTMLElement): number {
  const raw = element.style.getPropertyValue(FOOT_VAR).trim();
  const value = Number.parseFloat(raw);
  return Number.isFinite(value) ? value : 0;
}

/** The signed lean the planner wrote, in degrees (0 when upright). */
export function spineLeanDegrees(element: HTMLElement): number {
  const raw = getComputedStyle(element).getPropertyValue("--lean");
  const value = Number.parseFloat(raw);
  return Number.isFinite(value) ? value : 0;
}

export interface PaintedSpan {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/**
 * A book's painted box in *layout* terms, with its own foot offset excluded.
 *
 * Layout (`offsetLeft`/`offsetWidth`) and the planned lean only, never
 * `getBoundingClientRect`: a running FLIP or the drag's own slide must not
 * widen the room a foot drag measures. A leaning book pivots on the foot corner
 * on the lean's side (the planner writes that origin), so its painted box is
 * the four rotated corners' bounding box — the box a nudged neighbour must not
 * cross.
 *
 * `withFoot` re-includes the book's own offset: the *neighbour* boxes a clamp
 * measures against are where the paint actually is, offset foot included.
 */
export function layoutPaintedSpan(
  element: HTMLElement,
  stripLeft: number,
  stripTop: number,
  withFoot = false,
): PaintedSpan {
  const width = element.offsetWidth;
  const height = element.offsetHeight;
  const top = stripTop + element.offsetTop;
  const boxLeft = stripLeft + element.offsetLeft;
  const degrees = spineLeanDegrees(element);
  if (degrees === 0) {
    const offset = withFoot ? readFootOffset(element) : 0;
    return {
      left: boxLeft + offset,
      right: boxLeft + offset + width,
      top,
      bottom: top + height,
    };
  }
  const radians = (degrees * Math.PI) / 180;
  const cos = Math.cos(radians);
  const sin = Math.sin(radians);
  // The planner's origin is the foot corner on the lean's side; upright books
  // fall back to the stylesheet's centre-bottom, which the branch above skips.
  const origin = getComputedStyle(element).transformOrigin.split(/\s+/);
  const ox = Number.parseFloat(origin[0]) || width / 2;
  const oy = Number.parseFloat(origin[1]) || height;
  const corners: Array<[number, number]> = [
    [0, 0],
    [width, 0],
    [width, height],
    [0, height],
  ];
  const xs: number[] = [];
  const ys: number[] = [];
  const offset = withFoot ? readFootOffset(element) : 0;
  for (const [x, y] of corners) {
    xs.push(boxLeft + offset + ox + (x - ox) * cos - (y - oy) * sin);
    ys.push(top + oy + (x - ox) * sin + (y - oy) * cos);
  }
  return {
    left: Math.min(...xs),
    right: Math.max(...xs),
    top: Math.min(...ys),
    bottom: Math.max(...ys),
  };
}

/** A spine as the row reads it: its painted span with the foot offset at 0. */
export interface MeasuredFootRow {
  /** The strip's own layout box: the row may not paint past the case. */
  shelf: FootShelf;
  /** Every book in visual order, with its painted span at offset 0. */
  slots: FootSlot[];
}

/** Measure a row's books as they sit, independent of any running animation. */
export function measureFootRow(strip: HTMLElement): MeasuredFootRow {
  const stripBox = strip.getBoundingClientRect();
  const slots: FootSlot[] = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  ).map((spine) => {
    const span = layoutPaintedSpan(spine, stripBox.left, stripBox.top);
    return {
      id: Number(spine.dataset.bookId),
      left: span.left,
      right: span.right,
      leaning: spineLeanDegrees(spine) !== 0,
    };
  });
  return {
    shelf: { left: stripBox.left, right: stripBox.left + strip.clientWidth },
    slots,
  };
}

/**
 * Apply a whole row's stored offsets, settled against each other and the
 * shelf. Returns the offsets actually painted, so the caller can persist or
 * report what the reader sees.
 *
 * The transform transition is suspended for the write: a persisted offset
 * appears with the row, and a re-settle after a resize must not animate.
 */
export function applyFootOffsets(
  strip: HTMLElement,
  requested: ReadonlyMap<number, number>,
): Map<number, number> {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  const transitions = spines.map((spine) => spine.style.transition);
  for (const spine of spines) spine.style.transition = "none";
  try {
    const row = measureFootRow(strip);
    const settled = settleFootOffsets(row.slots, row.shelf, requested);
    for (const spine of spines) {
      writeFootOffset(spine, settled.get(Number(spine.dataset.bookId)) ?? 0);
    }
    return settled;
  } finally {
    for (const spine of spines) void spine.offsetWidth;
    spines.forEach((spine, index) => {
      spine.style.transition = transitions[index];
    });
  }
}
