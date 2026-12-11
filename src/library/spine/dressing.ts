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

/**
 * The furthest a reader may set a book's lean, in degrees.
 *
 * At 8° a 198–238 px spine already costs a whole spine of room; a limit near
 * ±10° is the honest edge of "a hand-placed book" rather than a spinning
 * display. Anything beyond is refused, never silently clamped.
 */
export const MAX_LEAN_DEGREES = 10;

/** A requested angle below this folds to upright instead of reserving a sliver. */
const MIN_LEAN_DEGREES = 0.5;

/** A reader-set pose: signed degrees, positive tips right. */
export type BookPoses = ReadonlyMap<number, number>;

function leanDegrees(id: number): number {
  return 4 + ((id * 7) % 5);
}

/** The horizontal room a leaning head needs, in px. */
export function leanFootOut(height: number, degrees: number): number {
  return Math.ceil(Math.sin((degrees * Math.PI) / 180) * height);
}

/** What the row could apply from the angles the reader asked for. */
export interface PoseRoom {
  /** Applied signed degrees per posed book. Absent or 0 stays upright. */
  row: Map<number, number>;
  /** Total `footOut` the requested angles need, px. */
  needPx: number;
  /** Room the row can give leans, after its upright row and fit margin, px. */
  freePx: number;
  /**
   * The one common factor applied to every requested angle. `1` means every
   * angle was applied whole; less means the whole row shrank together.
   */
  scale: number;
}

function uprightRow(
  boxes: readonly SpineBox[],
  gap: number,
): number {
  return (
    Math.max(0, boxes.length - 1) * gap +
    boxes.reduce((sum, item) => sum + item.width, 0)
  );
}

function normalisePose(value: number | undefined): number | undefined {
  if (value === undefined || !Number.isFinite(value)) return undefined;
  const bounded = Math.max(
    -MAX_LEAN_DEGREES,
    Math.min(MAX_LEAN_DEGREES, value),
  );
  return Math.abs(bounded) < MIN_LEAN_DEGREES ? undefined : bounded;
}

/**
 * Clamp the reader's angles to the room the row actually has.
 *
 * A pose drops the row planner's vetoes: no taller neighbour is needed, and
 * two adjacent books may lean toward each other because both heads land in the
 * same inter-book gap, which then has to hold both wedges. The cost of a pair
 * therefore doubles rather than becoming infinite.
 *
 * The whole row shrinks by one common factor, never book by book: a per-book
 * clamp lets a stored preset overflow the case while each book looks
 * individually legal. The factor is found against `footOut = ceil(h·sin θ)`,
 * so the reserved margins are exactly the room the clamp assumed.
 */
export function clampPoses(
  boxes: readonly SpineBox[],
  availableWidth: number,
  gap: number,
  poses: BookPoses,
): PoseRoom {
  const row = new Map<number, number>();
  const occupied = uprightRow(boxes, gap);
  const freePx =
    boxes.length === 0 || availableWidth <= 0 || occupied > availableWidth
      ? 0
      : Math.max(0, availableWidth - occupied - FIT_MARGIN);

  const asked: Array<{ id: number; height: number; degrees: number }> = [];
  for (const item of boxes) {
    const degrees = normalisePose(poses.get(item.id));
    if (degrees === undefined) continue;
    asked.push({ id: item.id, height: item.height, degrees });
  }
  if (asked.length === 0) {
    return { row, needPx: 0, freePx, scale: 1 };
  }

  const reserveAt = (factor: number) =>
    asked.reduce(
      (sum, item) =>
        sum + leanFootOut(item.height, Math.abs(item.degrees) * factor),
      0,
    );
  const needPx = asked.reduce(
    (sum, item) => sum + leanFootOut(item.height, Math.abs(item.degrees)),
    0,
  );

  let scale = 1;
  if (reserveAt(1) > freePx) {
    // footOut is monotone in the angle, so bisect the largest factor that fits.
    let low = 0;
    let high = 1;
    for (let step = 0; step < 32; step += 1) {
      const mid = (low + high) / 2;
      if (reserveAt(mid) <= freePx) low = mid;
      else high = mid;
    }
    scale = low;
  }

  for (const item of asked) {
    const applied = item.degrees * scale;
    row.set(
      item.id,
      Math.abs(applied) < MIN_LEAN_DEGREES ? 0 : applied,
    );
  }
  return { row, needPx, freePx, scale };
}

const NO_POSES: BookPoses = new Map();

/** The row's leans plus the room figures behind any clamp. */
export interface LeanPlan {
  leans: Map<number, Lean>;
  /** The pose clamp, empty when no book has a reader-set angle. */
  room: PoseRoom;
}

/**
 * Plan a row's leans: the reader's own poses first, then the scattered leans
 * the row still affords.
 *
 * The returned map is keyed by book id. A book absent from the map stays
 * upright. The plan never changes a spine's width: it only reports the room a
 * leaning head needs. `gap` is the shelf's measured space between two mounted
 * spines, so the row that fits is the row actually on screen rather than one
 * with an assumed gap.
 *
 * An unposed book keeps the id-derived scatter exactly as before; a pose is an
 * override, not a new default.
 */
export function planLeanRow(
  boxes: readonly SpineBox[],
  availableWidth: number,
  gap: number,
  poses: BookPoses = NO_POSES,
): LeanPlan {
  const plan = new Map<number, Lean>();
  const emptyRoom: PoseRoom = {
    row: new Map(),
    needPx: 0,
    freePx: 0,
    scale: 1,
  };
  if (boxes.length === 0 || availableWidth <= 0) {
    return { leans: plan, room: emptyRoom };
  }

  let occupied = uprightRow(boxes, gap);
  // A row that does not fit upright already uses the shelf's shrink
  // behaviour; decorating it would only take more room.
  if (occupied > availableWidth) return { leans: plan, room: emptyRoom };

  const room = clampPoses(boxes, availableWidth, gap, poses);
  if (room.row.size > 0) {
    const byId = new Map(boxes.map((box) => [box.id, box]));
    for (const [id, degrees] of room.row) {
      if (degrees === 0) continue;
      const item = byId.get(id);
      if (!item) continue;
      const magnitude = Math.abs(degrees);
      const lean: Lean = {
        direction: degrees > 0 ? 1 : -1,
        degrees: magnitude,
        footOut: leanFootOut(item.height, magnitude),
      };
      plan.set(id, lean);
      occupied += lean.footOut;
    }
  }

  let skipNext = false;
  for (let index = 0; index < boxes.length; index += 1) {
    if (skipNext) {
      skipNext = false;
      continue;
    }
    const item = boxes[index];
    // A posed book already has its angle; it neither scatters nor holds a pair.
    if (plan.has(item.id)) continue;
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
  return { leans: plan, room };
}

/** The planned leans alone, for callers that do not report the clamp. */
export function planLeans(
  boxes: readonly SpineBox[],
  availableWidth: number,
  gap: number,
  poses: BookPoses = NO_POSES,
): Map<number, Lean> {
  return planLeanRow(boxes, availableWidth, gap, poses).leans;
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
