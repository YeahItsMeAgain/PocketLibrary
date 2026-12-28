import type { ShelfObject, ShelfObjectDepth, ShelfObjectKind, ShelfStack } from "../platform";
import { SPINE_GAP_PX, freePx, neededPx, usedPx } from "./shelfRoom.ts";

/**
 * Shelf objects: the little plant, candle, frame, skull, toy car, lantern,
 * hourglass, alarm clock, globe, owl, dragon on a skull and framed photo that stand on a shelf,
 * and the room they spend. A frame's cat print and a photo's dressing are
 * variants on their kinds; depths and sizes are kind-level, as before.
 *
 * A shelf object has a depth: `behind` or `front` of one book it is anchored
 * to, `board`, standing on the board as part of the row, or `top`, resting on
 * a stack's painted top face. A front, behind or top object spends no row
 * width — it overlaps the book or pile it describes. A board object spends
 * real width, exactly like a spine, and is refused when the board has none.
 * `top` is only ever offered for a pile's base book: a lone book has no
 * painted top face to rest on, so offering it would float the object.
 *
 * The sizes are the prototype's scene units, which happen to be the app's CSS
 * pixels at phone width (`ordered.html` measures a standing book at 228 scene
 * px and the wall draws one at 198–238 css px). The candle is the exception:
 * it is free.html's declared box, converted by free.html's own fitCase scale
 * (see the entry below). Rust mirrors the same table in
 * `core/src/models/shelf_object.rs::object_size_px`; a change here must change
 * both.
 */

/**
 * Group board objects by the row item they stand after.
 *
 * A board object is a row item at a position, not always at the end: it names
 * the book it follows (`afterBookId`) or nothing for the row's end. A book
 * lying in a pile is addressed by that pile's base, because the pile is the
 * row item; an anchor that is no longer on the shelf falls back to the end,
 * which is also what a deleted anchor's `SET NULL` leaves.
 */
export function boardObjectsByAnchor(
  rowIds: readonly number[],
  stacks: readonly ShelfStack[],
  objects: readonly ShelfObject[],
): Map<number | null, ShelfObject[]> {
  const onRow = new Set(rowIds);
  const groups = new Map<number | null, ShelfObject[]>();
  for (const object of objects) {
    if (object.depth !== "board") continue;
    let anchor = object.afterBookId ?? null;
    if (anchor !== null && !onRow.has(anchor)) {
      const pile = stacks.find((candidate) =>
        candidate.bands.some((band) => band.bookId === anchor),
      );
      anchor = pile ? pile.stackId : null;
    }
    const at = groups.get(anchor);
    if (at) at.push(object);
    else groups.set(anchor, [object]);
  }
  return groups;
}

export const OBJECT_KINDS: readonly ShelfObjectKind[] = [
  "plant",
  "candle",
  "frame",
  "skull",
  "car",
  "lantern",
  "hourglass",
  "alarmclock",
  "globe",
  "owl",
  "dragon",
  "photo",
];

/** Declared box of each kind, in css px, bottom edge on the shelf floor. */
export const OBJECT_SIZES: Record<
  ShelfObjectKind,
  { width: number; height: number }
> = {
  // 93% of a standing book's height, pot included.
  plant: { width: 72, height: 212 },
  // free.html's declared 46 × 143.75 scene box at its own fitCase scale
  // (358/586 = 0.6109 at the 390 phone) → 28 × 88 css px. The thin pillar is
  // the shape the reader approved; the old 50 × 176 was B's chunkier pillar.
  candle: { width: 28, height: 88 },
  // Medium black frame with the cat print: big enough to read as a picture.
  frame: { width: 70, height: 85 },
  skull: { width: 128, height: 128 },
  car: { width: 74, height: 36 },
  lantern: { width: 56, height: 110 },
  hourglass: { width: 54, height: 96 },
  alarmclock: { width: 84, height: 92 },
  globe: { width: 92, height: 128 },
  owl: { width: 64, height: 96 },
  // The surveyed wingspan prototype's 220 × 178 scene box, bottom on the
  // floor: wide enough for the spread bat wings, compact enough to sit on a
  // shelf beside the skull.
  dragon: { width: 220, height: 178 },
  // A photo wears the cat frame's box; only the print slot differs.
  photo: { width: 70, height: 85 },
};

/**
 * The depth options a shelf object can actually have, in fan order.
 *
 * `top` is last because it is the only option that needs something else on the
 * shelf: a pile to rest on. `depthPlan` offers it only when the anchor names a
 * pile's base, never a lone book.
 */
export const DEPTH_ORDER: readonly ShelfObjectDepth[] = [
  "behind",
  "board",
  "front",
  "top",
];

/**
 * The depth bar's lane labels: the prototype's short, physical words
 * (free.html's depth guide), not the longer sentences the object's title
 * tooltip uses.
 */
export const DEPTH_LANE_LABELS: Record<ShelfObjectDepth, string> = {
  behind: "Behind",
  board: "Board",
  front: "Front",
  top: "On top",
};

/** The prototype's one-line explanation under each lane name. */
export const DEPTH_SUBTITLES: Record<ShelfObjectDepth, string> = {
  behind: "tuck into the back row",
  board: "stand it on the shelf",
  front: "in front of the row",
  top: "rest it on the pile",
};

export const DEPTH_LABELS: Record<ShelfObjectDepth, string> = {
  behind: "Behind",
  board: "On the board",
  front: "In front",
  top: "On top",
};

/** The declared box of one object kind. */
export function objectSize(kind: ShelfObjectKind): {
  width: number;
  height: number;
} {
  return OBJECT_SIZES[kind];
}

export const OBJECT_SCALE_MIN_PCT = 40;
export const OBJECT_SCALE_MAX_PCT = 200;

/** An object's stored scale percent; rows written before scale read 100. */
export function objectScalePct(object: ShelfObject): number {
  return object.scalePct ?? 100;
}

/** One kind's box at a scale percent, proportions kept, px rounded. */
export function scaledSize(
  kind: ShelfObjectKind,
  scalePct: number,
): { width: number; height: number } {
  const base = OBJECT_SIZES[kind];
  return {
    width: Math.round((base.width * scalePct) / 100),
    height: Math.round((base.height * scalePct) / 100),
  };
}

/** The box one object actually paints and spends room at. */
export function sizeOfObject(object: ShelfObject): {
  width: number;
  height: number;
} {
  return scaledSize(object.kind, objectScalePct(object));
}

/** The objects standing on the board, in creation order. */
export function boardObjects(
  objects: readonly ShelfObject[],
): ShelfObject[] {
  return objects.filter((object) => object.depth === "board");
}

/** The widths of the objects that spend row width, at their scales. */
export function boardObjectWidths(objects: readonly ShelfObject[]): number[] {
  return boardObjects(objects).map((object) => sizeOfObject(object).width);
}

/**
 * What a shelf's row spends: its spines plus its board objects.
 *
 * A board object is another item in the same 1px-gapped row, so the gaps are
 * counted between *all* items, not per kind. A front or behind object spends
 * nothing and must not appear here.
 */
export function shelfItemsUsedPx(
  bookWidths: readonly number[],
  objects: readonly ShelfObject[],
): number {
  return usedPx([...bookWidths, ...boardObjectWidths(objects)]);
}

/** What one more item of `width` would need, its separating gap included. */
export function itemNeededPx(items: number, width: number): number {
  return neededPx(items, width);
}

/** What a shelf has left for one more board item, never negative. */
export function boardFreePx(
  roomPx: number,
  bookWidths: readonly number[],
  objects: readonly ShelfObject[],
  ignoreObjectId?: number,
): number {
  const others = objects.filter((object) => object.id !== ignoreObjectId);
  return freePx(roomPx, shelfItemsUsedPx(bookWidths, others));
}

export interface DepthPlan {
  /** The options the reader may travel to, in fan order. */
  options: ShelfObjectDepth[];
  /**
   * The one sentence explaining an option that is *not* offered, so the
   * reader is never invited to a control that cannot be honoured. `null` when
   * nothing was withheld.
   */
  withheld: string | null;
}

export interface DepthPlanArgs {
  /** Every object on the shelf, including the one being moved. */
  objects: readonly ShelfObject[];
  /** The object being moved (its id is ignored when counting room). */
  moving: ShelfObject;
  /** The book the moved object is anchored to, or null when the shelf has none. */
  anchorBookId: number | null;
  /** The shelf's width budget. */
  roomPx: number;
  /** Widths of the books currently on the shelf. */
  bookWidths: readonly number[];
  /**
   * The base book ids of the piles on this shelf. A `top` object rests on the
   * pile whose base is here; a lone book has no top face to rest on. Absent
   * means no shelf has a pile, so `top` is withheld.
   */
  stackBases?: readonly number[];
  /**
   * Whether the object's whole box fits the drawn case interior at the
   * specific board seam the gesture names. When given, it replaces the
   * global row fit for the `board` lane: a piece inserted mid-row can sit
   * wholly inside the interior even when the whole row (books included)
   * runs past it, and a piece at the row's end is refused when its own box
   * would cross the interior edge even if the strip could hold it.
   */
  boardSeamFit?: boolean;
}

function findOccupant(
  objects: readonly ShelfObject[],
  anchorBookId: number,
  depth: ShelfObjectDepth,
  movingId: number,
): ShelfObject | undefined {
  return objects.find(
    (object) =>
      object.id !== movingId &&
      object.bookId === anchorBookId &&
      object.depth === depth,
  );
}

/**
 * Which depths the reader may be offered for one shelf object.
 *
 * An option is offered only when the drop can be honoured: a board option needs
 * the object's width plus its gap; an anchored option needs a book to stand
 * against and room on the board for the object it would bump out of the way
 * (one object per anchor per depth); and `top` needs the anchor to be a pile's
 * base, because a lone book has no painted top face to rest on. The first
 * withheld option's reason is returned once, for the reader to read where they
 * already are — never as a struck-through target to travel to.
 */
export function depthPlan({
  objects,
  moving,
  anchorBookId,
  roomPx,
  bookWidths,
  stackBases = [],
  boardSeamFit,
}: DepthPlanArgs): DepthPlan {
  const others = objects.filter((object) => object.id !== moving.id);
  // The gaps are counted against the items already there, so removing the
  // moving object's own width from the sum is enough: its gap was one of them.
  const used = shelfItemsUsedPx(bookWidths, others);
  const items = bookWidths.length + others.filter((object) => object.depth === "board").length;
  const width = sizeOfObject(moving).width;
  const needed = itemNeededPx(items, width);
  const free = freePx(roomPx, used);
  const boardFits = used + needed <= roomPx;

  const options: ShelfObjectDepth[] = [];
  let withheld: string | null = null;
  // A bump refusal outranks the board's own: when standing here would push
  // an occupant onto a full board, the sentence must name the OCCUPANT's
  // width, never the candidate's — the candidate's number is what made a
  // front placement look refused by a board check that never ran for it.
  let bumpWithheld: string | null = null;

  if (anchorBookId === null) {
    withheld = "Behind and in front need a book to stand against.";
  }

  for (const depth of DEPTH_ORDER) {
    if (depth === "top") {
      // On top needs a pile, and only the pile's base names one. Resting on a
      // lone book is the prototype's floating skull, so it is never offered.
      if (anchorBookId !== null && stackBases.includes(anchorBookId)) {
        options.push(depth);
      } else if (!withheld) {
        withheld =
          "On top needs a stack: lay two books flat first.";
      }
      continue;
    }
    if (depth === "board") {
      // Both fits must hold: the whole row spends the strip (global room),
      // and this piece's own box stays inside the interior at its seam.
      const fitsHere =
        boardFits && (boardSeamFit === undefined || boardSeamFit);
      if (fitsHere) options.push(depth);
      else if (!withheld) {
        withheld = boardFits
          ? "No room for it on the board here: its box would cross the case edge."
          : `The board needs ${Math.round(needed)} px and has ${Math.round(free)} px free.`;
      }
      continue;
    }
    if (anchorBookId === null) continue;
    const occupant = findOccupant(others, anchorBookId, depth, moving.id);
    if (!occupant) {
      options.push(depth);
      continue;
    }
    // Attaching here bumps the occupant onto the board. Never offer that when
    // the board cannot take it; the bump would silently become something else.
    const occupantWidth = sizeOfObject(occupant).width;
    const bumpNeeded = itemNeededPx(items, occupantWidth);
    if (used + bumpNeeded <= roomPx) {
      options.push(depth);
    } else if (!bumpWithheld) {
      bumpWithheld = `Standing here would push the ${occupant.kind} onto a full board: it needs ${Math.round(bumpNeeded)} px and has ${Math.round(free)} px free.`;
    }
  }

  return { options, withheld: bumpWithheld ?? withheld };
}

/** One spine, as the drag and the placement maths see it. */
export interface ShelfSlotBox {
  bookId: number;
  left: number;
  right: number;
}

/**
 * The book a point belongs to: the slot containing it, else the nearest one.
 * This is the anchor rule, taken once at pickup so the drop cannot re-decide
 * which book an object describes.
 */
export function anchorAtX(
  slots: readonly ShelfSlotBox[],
  x: number,
): number | null {
  if (slots.length === 0) return null;
  let best: number | null = null;
  let bestDistance = Number.POSITIVE_INFINITY;
  for (const slot of slots) {
    const distance =
      x < slot.left ? slot.left - x : x > slot.right ? x - slot.right : 0;
    if (distance < bestDistance) {
      bestDistance = distance;
      best = slot.bookId;
    }
  }
  return best;
}

/**
 * Last-resort interior margin inside the books strip, in css px, used only
 * when a case has neither pilasters nor a back panel to measure (the live
 * measured bounds in `interiorBoundsOf` supersede it everywhere else).
 *
 * The strip (`.v4-books`, and the anchored-object layer with the same box)
 * is inset 7 px inside the cavity, while the case's drawn back panel
 * (`.v4-back`) is inset 26 px a side — the pilasters and frame live in
 * between. As a fallback this keeps a box inside that back panel, so
 * inside the strip it keeps 26 − 7 = 19 px clear on each side. Clamping
 * to the strip alone let an owl or clock at either end paint over the
 * frame.
 */
export const CASE_INTERIOR_MARGIN_PX = 19;

/**
 * A strip-relative box left kept so the whole box (`left` … `left + width`)
 * stays inside the drawn case interior. When the strip cannot hold the box
 * inside the interior at all, the left interior edge wins.
 */
export function clampObjectLeftPx(
  left: number,
  width: number,
  stripWidth: number,
): number {
  const min = CASE_INTERIOR_MARGIN_PX;
  const max = stripWidth - CASE_INTERIOR_MARGIN_PX - width;
  if (max <= min) return Math.round(min);
  return Math.round(Math.max(min, Math.min(max, left)));
}

/**
 * The drawn case interior in strip-relative px: the pilasters' inner
 * edges (`minLeft` … `maxRight` — `.v4-pil-l`'s right edge to
 * `.v4-pil-r`'s left edge), measured from the live case — never a
 * constant. The stylesheet insets happen to make the frame margins 6 px
 * at every width (13 px pilaster − 7 px strip inset), 13 px outside the
 * back panel's 19 px, but the drag, the paint clamp and the placement
 * all read the measured frame so a case restyle cannot silently strand
 * a box short of the frame or over a pilaster.
 */
export interface InteriorBounds {
  minLeft: number;
  maxRight: number;
}

/** A strip-relative box left kept inside measured interior bounds. */
export function clampToInteriorPx(
  left: number,
  width: number,
  bounds: InteriorBounds,
): number {
  const max = bounds.maxRight - width;
  if (max <= bounds.minLeft) return Math.round(bounds.minLeft);
  return Math.round(Math.max(bounds.minLeft, Math.min(max, left)));
}

/**
 * One strip-relative interval a board box must not paint over: a book's
 * layout box, or another board piece's painted box.
 */
export interface ObstacleInterval {
  left: number;
  right: number;
}

/** A feasible strip-relative range for a board box's left edge. */
export interface BoardLeftRange {
  min: number;
  max: number;
}

/**
 * The left-edge ranges where a box of `width` fits inside the interior
 * without intersecting any obstacle: the complement of the obstacles,
 * each expanded left by the box width. Touching an obstacle's edge is
 * feasible (the intervals are closed at their ends); a gap narrower
 * than the box yields no range. Obstacles may overlap each other (a
 * legacy stored pair does) — they are merged first.
 */
export function boardLeftRanges(
  obstacles: readonly ObstacleInterval[],
  width: number,
  bounds: InteriorBounds,
): BoardLeftRange[] {
  const maxLeft = bounds.maxRight - width;
  if (maxLeft < bounds.minLeft) return [];
  const sorted = [...obstacles].sort((a, b) => a.left - b.left);
  const merged: ObstacleInterval[] = [];
  for (const obstacle of sorted) {
    const last = merged[merged.length - 1];
    if (last && obstacle.left <= last.right) {
      last.right = Math.max(last.right, obstacle.right);
    } else {
      merged.push({ ...obstacle });
    }
  }
  const ranges: BoardLeftRange[] = [];
  let cursor = bounds.minLeft;
  for (const obstacle of merged) {
    const end = Math.min(obstacle.left - width, maxLeft);
    if (end >= cursor) ranges.push({ min: cursor, max: end });
    cursor = Math.max(cursor, obstacle.right);
    if (cursor > maxLeft) break;
  }
  if (cursor <= maxLeft) ranges.push({ min: cursor, max: maxLeft });
  return ranges;
}

/**
 * Pin a board box's left edge into the feasible ranges beside its
 * neighbours, statefully: the range the previous left (`prev`) stands
 * in owns the box, so a finger pushing into a neighbour stops the box
 * at that range's edge and reversing brings it straight back — no
 * teleport across the obstacle, no snap-back past it. When `prev`
 * itself intersects an obstacle (a front box flipping to the board
 * over a book, a legacy stored pair at settle) the nearest range to
 * `prev` owns it, ties going to the range on the right. With no
 * feasible range at all (a box wider than the interior) the interior
 * clamp stands, as before.
 */
export function pinBoardLeftPx(
  desired: number,
  prev: number,
  width: number,
  obstacles: readonly ObstacleInterval[],
  bounds: InteriorBounds,
): number {
  const ranges = boardLeftRanges(obstacles, width, bounds);
  if (ranges.length === 0) return clampToInteriorPx(desired, width, bounds);
  const wanted = clampToInteriorPx(desired, width, bounds);
  const previous = clampToInteriorPx(prev, width, bounds);
  const containing = ranges.find(
    (range) => previous >= range.min && previous <= range.max,
  );
  if (containing) {
    return Math.round(
      Math.max(containing.min, Math.min(containing.max, wanted)),
    );
  }
  let best: BoardLeftRange | null = null;
  let bestDistance = Number.POSITIVE_INFINITY;
  for (const range of ranges) {
    const distance =
      previous < range.min
        ? range.min - previous
        : previous - range.max;
    // Strictly nearer wins; an equal distance keeps the earlier (left)
    // range unless the candidate is to the right, which is the side a
    // later piece is pushed to at settle and a centred box exits to.
    if (
      distance < bestDistance ||
      (distance === bestDistance &&
        best !== null &&
        range.min > previous &&
        best.min <= previous)
    ) {
      best = range;
      bestDistance = distance;
    }
  }
  if (!best) return wanted;
  return Math.round(Math.max(best.min, Math.min(best.max, wanted)));
}

/**
 * The horizontal offset of an object from its anchor's left edge, kept so the
 * object's full box stays inside the drawn case interior (see
 * `CASE_INTERIOR_MARGIN_PX`), not merely inside the wider strip.
 */
export function clampObjectX(
  x: number,
  width: number,
  anchorLeft: number,
  stripWidth: number,
): number {
  const min = CASE_INTERIOR_MARGIN_PX - anchorLeft;
  const max = stripWidth - CASE_INTERIOR_MARGIN_PX - anchorLeft - width;
  if (max <= min) return Math.round(min);
  return Math.round(Math.max(min, Math.min(max, x)));
}

/**
 * The x that centres an object's box on a point, relative to its anchor.
 * All coordinates are strip-relative (0 at the strip's left edge): callers
 * convert client points with the strip's own rect before asking. (Passing a
 * client anchorLeft here once shifted the clamp by the strip's screen x,
 * letting a box paint past the case's left frame while over-clamping the
 * right — the owl/clock screenshot bug.)
 */
export function objectXAtPoint(
  x: number,
  width: number,
  anchorLeft: number,
  stripWidth: number,
): number {
  return clampObjectX(x - anchorLeft - width / 2, width, anchorLeft, stripWidth);
}

/** The gap a board object leaves between itself and the next object. */
export const OBJECT_GAP_PX = SPINE_GAP_PX;

/** One depth lane's minimum touch target, on both axes. */
export const OPTION_MIN_PX = 44;

/** A client-space rectangle, for the depth bar's placement. */
export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}


