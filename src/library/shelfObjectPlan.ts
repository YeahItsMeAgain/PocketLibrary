import type { ShelfObject, ShelfObjectDepth, ShelfObjectKind } from "../platform";
import { SPINE_GAP_PX, freePx, neededPx, usedPx } from "./shelfRoom.ts";

/**
 * Shelf objects: the little plant, candle, frame, skull and toy car that stand
 * on a shelf, and the room they spend.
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

export const OBJECT_KINDS: readonly ShelfObjectKind[] = [
  "plant",
  "candle",
  "frame",
  "skull",
  "car",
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

/** The objects standing on the board, in creation order. */
export function boardObjects(
  objects: readonly ShelfObject[],
): ShelfObject[] {
  return objects.filter((object) => object.depth === "board");
}

/** The widths of the objects that spend row width. */
export function boardObjectWidths(objects: readonly ShelfObject[]): number[] {
  return boardObjects(objects).map((object) => objectSize(object.kind).width);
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
}: DepthPlanArgs): DepthPlan {
  const others = objects.filter((object) => object.id !== moving.id);
  // The gaps are counted against the items already there, so removing the
  // moving object's own width from the sum is enough: its gap was one of them.
  const used = shelfItemsUsedPx(bookWidths, others);
  const items = bookWidths.length + others.filter((object) => object.depth === "board").length;
  const width = objectSize(moving.kind).width;
  const needed = itemNeededPx(items, width);
  const free = freePx(roomPx, used);
  const boardFits = used + needed <= roomPx;

  const options: ShelfObjectDepth[] = [];
  let withheld: string | null = null;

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
      if (boardFits) options.push(depth);
      else if (!withheld) {
        withheld = `The board needs ${needed} px and has ${free} px free.`;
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
    const occupantWidth = objectSize(occupant.kind).width;
    const bumpNeeded = itemNeededPx(items, occupantWidth);
    if (used + bumpNeeded <= roomPx) {
      options.push(depth);
    } else if (!withheld) {
      withheld = `Standing here would push the ${occupant.kind} onto a full board: it needs ${bumpNeeded} px and has ${free} px free.`;
    }
  }

  return { options, withheld };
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
 * The horizontal offset of an object from its anchor's left edge, kept inside
 * the strip. A negative offset would be clipped by the cavity's `overflow:
 * hidden`, so the object never hangs past the shelf's own edge.
 */
export function clampObjectX(
  x: number,
  width: number,
  anchorLeft: number,
  stripWidth: number,
): number {
  const min = -anchorLeft;
  const max = stripWidth - anchorLeft - width;
  if (max <= min) return Math.round(min);
  return Math.round(Math.max(min, Math.min(max, x)));
}

/** The x that centres an object's box on a point, relative to its anchor. */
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

/** One option's minimum touch target, on both axes. */
export const OPTION_MIN_PX = 44;

/**
 * How far the reader's finger may travel to an option: they are already holding
 * the object with one hand, so an option further than this is a trip, not a
 * choice. B measured 127–147 px and called it "a bit hard to use".
 */
export const REACH_BUDGET_PX = 60;

/** Space between the control's boxes, and between a box and the anchor. */
const OPTION_GAP_PX = 6;
/** Air kept between a box and the cavity's edge. */
const EDGE_AIR_PX = 4;

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface DepthOptionBox {
  depth: ShelfObjectDepth;
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface DepthFan {
  boxes: DepthOptionBox[];
  /** The box nearest to the grab point, i.e. the one the finger is choosing. */
  active: ShelfObjectDepth;
}

export interface DepthFanArgs {
  options: readonly ShelfObjectDepth[];
  /** The point the finger grabbed the object at, in client coordinates. */
  grab: { x: number; y: number };
  /** The book the object describes, in client coordinates. */
  anchor: Rect;
  /** The room the control may occupy: the case's cavity, in client coords. */
  bounds: Rect;
}

function intersects(a: Rect, b: Rect): boolean {
  return !(
    a.left + a.width <= b.left ||
    b.left + b.width <= a.left ||
    a.top + a.height <= b.top ||
    b.top + b.height <= a.top
  );
}

/** The distance from a point to the nearest edge (or inside) of a box. */
export function distanceToRect(
  point: { x: number; y: number },
  rect: Rect,
): number {
  const dx = Math.max(rect.left - point.x, 0, point.x - (rect.left + rect.width));
  const dy = Math.max(rect.top - point.y, 0, point.y - (rect.top + rect.height));
  return Math.hypot(dx, dy);
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

/**
 * Lay the depth options out around the grab point, never over the anchor.
 *
 * B's control sat in a strip above the case: 127 px from the finger, 76×24 px,
 * and it floated over the very books being chosen between. This fan keeps the
 * options at the finger instead: it is a compact cluster of 44×44 boxes beside
 * the anchor's box, placed on whichever side of the anchor the finger already
 * is, and every box is chosen from positions that clear the anchor and lie
 * within {@link REACH_BUDGET_PX} of the grab point.
 *
 * A column of three 44 px boxes cannot fit in a 60 px band, so the cluster is
 * searched rather than assumed: candidate positions around the grab are sorted
 * by distance and the nearest three that do not overlap each other are kept.
 * When the anchor sits at the cavity's edge, the far side is out of bounds and
 * the search still finds three on the inside because the anchor is only one
 * spine wide.
 *
 * The finger chooses the nearest box, not the box it happens to be inside:
 * two adjacent boxes share an edge, and a release exactly there must be
 * predictable.
 */
export function planDepthFan({
  options,
  grab,
  anchor,
  bounds,
}: DepthFanArgs): DepthFan {
  const size = OPTION_MIN_PX;
  const gap = OPTION_GAP_PX;
  const padding = 2;

  // The anchor's box, padded so a box may sit near it but never on it.
  const blocked: Rect = {
    left: anchor.left - gap / 2,
    top: anchor.top - gap / 2,
    width: anchor.width + gap,
    height: anchor.height + gap,
  };
  // The cavity's inner box, padded so a box never touches the clip.
  const inner: Rect = {
    left: bounds.left + EDGE_AIR_PX,
    top: bounds.top + EDGE_AIR_PX,
    width: Math.max(size, bounds.width - 2 * EDGE_AIR_PX),
    height: Math.max(size, bounds.height - 2 * EDGE_AIR_PX),
  };
  const inside = (rect: Rect) =>
    rect.left >= inner.left &&
    rect.top >= inner.top &&
    rect.left + rect.width <= inner.left + inner.width &&
    rect.top + rect.height <= inner.top + inner.height;

  // x positions on both sides of the anchor, inner edge first.
  const anchorRight = anchor.left + anchor.width;
  const leftEdges = [
    anchor.left - gap - size,
    anchor.left - gap - size * 2 - gap,
    anchor.left - gap - size * 3 - gap * 2,
  ];
  const rightEdges = [
    anchorRight + gap,
    anchorRight + gap + size + gap,
    anchorRight + gap + (size + gap) * 2,
  ];
  const xs = [...leftEdges, ...rightEdges];

  // Vertical offsets relative to the grab's own y, keeping the grab point
  // within the middle band wherever the bounds allow it.
  const tops = [
    grab.y - size / 2,
    grab.y - size - gap - size / 2,
    grab.y + size / 2 + gap,
    grab.y - 2 * size - 2 * gap - size / 2,
    grab.y + size / 2 + 2 * gap + size,
  ];

  const candidates: Rect[] = [];
  for (const left of xs) {
    for (const top of tops) {
      const rect: Rect = { left, top, width: size, height: size };
      if (!inside(rect)) continue;
      if (intersects(rect, blocked)) continue;
      candidates.push(rect);
    }
  }
  // A compact fallback for a shelf so short that nothing above fits: slide the
  // boxes into the bounds around the grab point.
  if (candidates.length < options.length) {
    for (const left of xs) {
      const clampedTop = clamp(
        grab.y - size / 2,
        inner.top,
        inner.top + inner.height - size,
      );
      const rect: Rect = { left, top: clampedTop, width: size, height: size };
      if (!inside(rect) || intersects(rect, blocked)) continue;
      if (!candidates.some((other) => sameRect(other, rect))) {
        candidates.push(rect);
      }
    }
  }

  candidates.sort(
    (a, b) => distanceToRect(grab, a) - distanceToRect(grab, b) || a.left - b.left,
  );

  const chosen: Rect[] = [];
  for (const candidate of candidates) {
    if (chosen.length === options.length) break;
    // Keep a small air gap between boxes so two targets never share an edge
    // and a finger cannot sit on the seam.
    const spaced: Rect = {
      left: candidate.left - padding,
      top: candidate.top - padding,
      width: candidate.width + padding * 2,
      height: candidate.height + padding * 2,
    };
    if (chosen.some((rect) => intersects(rect, spaced))) continue;
    chosen.push(candidate);
  }
  // Never hide an option: if the search ran short, fill with the remaining
  // nearest candidates even if they touch, so every offered depth has a box.
  for (const candidate of candidates) {
    if (chosen.length === options.length) break;
    if (!chosen.some((rect) => sameRect(rect, candidate))) chosen.push(candidate);
  }

  const boxes: DepthOptionBox[] = options.map((depth, index) => {
    const rect = chosen[index] ?? {
      left: clamp(grab.x - size / 2, inner.left, inner.left + inner.width - size),
      top: clamp(grab.y - size / 2, inner.top, inner.top + inner.height - size),
      width: size,
      height: size,
    };
    return { depth, ...rect };
  });

  let active = options[0];
  let best = Number.POSITIVE_INFINITY;
  for (const box of boxes) {
    const distance = distanceToRect(grab, box);
    if (distance < best) {
      best = distance;
      active = box.depth;
    }
  }
  return { boxes, active };
}

function sameRect(a: Rect, b: Rect): boolean {
  return (
    a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height
  );
}

/** Whether a box would cover the anchor it describes. */
export function coversAnchor(box: Rect, anchor: Rect): boolean {
  return intersects(box, anchor);
}

