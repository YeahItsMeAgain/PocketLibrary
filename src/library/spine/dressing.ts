/**
 * Shelf dressing: the decorative decisions a shelf makes from the row it has
 * actually laid out.
 *
 * A lean is a property of the row, not of a book. The planner walks the
 * measured spines left to right and returns the books that may tip onto a
 * taller neighbour. The shelf component applies the plan as direct DOM writes,
 * so nothing here touches React, the DOM or the platform.
 *
 * Wear is the opposite: a property of the binding, seeded from its identity
 * and never from the slot it happens to occupy.
 */

import type { Book } from "../../platform";
import { spineIdentitySeed } from "../spine.ts";

/** One mounted spine, as the shelf measures it. */
export interface SpineBox {
  id: number;
  width: number;
  height: number;
}

/** A book only rests on a neighbour this much taller. */
export interface Lean {
  /** +1 tips right, -1 tips left. */
  direction: 1 | -1;
  /** 4..8 degrees, derived from the book id. */
  degrees: number;
  /** The horizontal room the leaning head needs, in px. */
  footOut: number;
}

/** A neighbour must be at least this much taller to catch a leaning book. */
export const MIN_SUPPORT = 8;

/** A lean is only kept while the row stays inside this margin. */
const FIT_MARGIN = 2;

function leanDegrees(id: number): number {
  return 4 + ((id * 7) % 5);
}

function leanFootOut(height: number, degrees: number): number {
  return Math.ceil(Math.sin((degrees * Math.PI) / 180) * height);
}

/**
 * Plan the scattered leans for an ordered row.
 *
 * The returned map is keyed by book id. A book absent from the map stays
 * upright. The plan never changes a spine's width: it only reports the room a
 * leaning head needs, and drops any lean the available width cannot hold.
 * `gap` is the shelf's measured space between two mounted spines, so the row
 * that fits is the row actually on screen rather than one with an assumed gap.
 */
export function planLeans(
  boxes: readonly SpineBox[],
  availableWidth: number,
  gap: number,
): Map<number, Lean> {
  const plan = new Map<number, Lean>();
  if (boxes.length === 0 || availableWidth <= 0) return plan;

  let occupied =
    Math.max(0, boxes.length - 1) * gap +
    boxes.reduce((sum, item) => sum + item.width, 0);
  // A row that does not fit upright already uses the shelf's shrink
  // behaviour; decorating it would only take more room.
  if (occupied > availableWidth) return plan;

  let skipNext = false;
  for (let index = 0; index < boxes.length; index += 1) {
    if (skipNext) {
      skipNext = false;
      continue;
    }
    const item = boxes[index];
    const left = index > 0 ? boxes[index - 1] : null;
    const right = index < boxes.length - 1 ? boxes[index + 1] : null;
    const canLeft = left !== null && left.height >= item.height + MIN_SUPPORT;
    const canRight =
      right !== null && right.height >= item.height + MIN_SUPPORT;
    if (!canLeft && !canRight) continue;

    // Lean toward the taller neighbour; on a tie the row tips right.
    const direction: 1 | -1 =
      canRight && (!canLeft || right.height >= left.height) ? 1 : -1;
    const degrees = leanDegrees(item.id);
    const footOut = leanFootOut(item.height, degrees);
    if (occupied + footOut > availableWidth - FIT_MARGIN) continue;

    plan.set(item.id, { direction, degrees, footOut });
    occupied += footOut;
    // One lean per pair: the neighbour after a leaning book never leans too.
    skipNext = true;
  }
  return plan;
}

/** One book's age, as the stylesheet reads it. */
export interface SpineWear {
  /** 0.4..1: every volume looks lived-in, none is a ruin. */
  wear: number;
  /** 0, 0.5 or 1: drives the sun-fade and the chipped head corner. */
  fade: 0 | 0.5 | 1;
}

/** A book is never cleaner than this, however new its binding looks. */
const MIN_WEAR = 0.4;
const WEAR_STEPS = 60;

/**
 * Derive a book's wear from its binding identity.
 *
 * Both values come from the same seed as the book's width and palette, never
 * from `slotIndex`, so a moved book keeps the age the reader already saw. The
 * stylesheet applies them; nothing here is stored on the book.
 */
export function spineWear(book: Book): SpineWear {
  const seed = spineIdentitySeed(book);
  const wear =
    MIN_WEAR +
    (1 - MIN_WEAR) * ((seed % (WEAR_STEPS + 1)) / WEAR_STEPS);
  return {
    wear: Math.round(wear * 1000) / 1000,
    fade: (((seed >>> 6) % 3) * 0.5) as SpineWear["fade"],
  };
}
