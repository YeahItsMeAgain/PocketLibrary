import type {
  ShelfObject,
  ShelfObjectDepth,
  ShelfObjectKind,
} from "../platform";
import {
  CASE_INTERIOR_MARGIN_PX,
  OBJECT_SIZES,
  anchorAtX,
  clampToInteriorPx,
  type InteriorBounds,
} from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";
import type { ShelfSlotBox } from "./shelfObjectPlan";

/**
 * Where a moving shelf object will land, and where its box may stand on the
 * board — the preview maths shared by the object drag, kept out of
 * `ShelfObjects.tsx` so that file stays the gesture and the view. Every
 * answer here keeps the object's whole box inside the drawn case interior.
 *
 * The drag is free, as in the prototype: the preview follows the finger with
 * its grab offset preserved (the gesture carries `left`, the strip-relative
 * box edge under the finger), clamped only to the case interior. Anchors are
 * decided at commit from that box — the book under its centre for an
 * anchored depth, the seam under the finger for the board — so the preview
 * a reader watches is the pose the drop commits, pixel for pixel.
 */

/**
 * The drawn case interior, measured from the live back panel in
 * strip-relative px. This is the ONLY limit a free object drag or
 * placement knows: at the measured panel edges (±0 px), never the
 * stylesheet's arithmetic. Falls back to the 19 px stylesheet margin only
 * when a case has no back panel to measure.
 */
export function interiorBoundsOf(strip: HTMLElement): InteriorBounds {
  const stripRect = strip.getBoundingClientRect();
  const back = strip
    .closest<HTMLElement>(".v4-cavity")
    ?.querySelector<HTMLElement>(".v4-back");
  if (!back) {
    return {
      minLeft: CASE_INTERIOR_MARGIN_PX,
      maxRight: stripRect.width - CASE_INTERIOR_MARGIN_PX,
    };
  }
  const backRect = back.getBoundingClientRect();
  return {
    minLeft: backRect.left - stripRect.left,
    maxRight: backRect.right - stripRect.left,
  };
}

/** One row item (a standing spine, or a pile addressed by its base book). */
export interface RowItemBox extends ShelfSlotBox {
  width: number;
  /** True when the item is a pile: the only anchor an `on-top` object seats on. */
  isPile: boolean;
  /** A pile's painted top face in strip px (0 for a lone spine). */
  topFace: number;
  /**
   * The lean margin after this item's border box: in the flex row the next
   * item stands marginRight + gap past `right`, and a board seat must
   * count it or it lands a margin short of the row's own layout.
   */
  marginRight: number;
}

/** The shelf's addressable row items, in layout order, from its books strip. */
export function rowItemsOf(strip: HTMLElement): RowItemBox[] {
  return Array.from(
    strip.querySelectorAll<HTMLElement>(
      ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
    ),
  ).map((item) => ({
    bookId: Number(item.dataset.bookId),
    left: item.offsetLeft,
    right: item.offsetLeft + item.offsetWidth,
    width: item.offsetWidth,
    isPile: item.classList.contains("v4-stack-item"),
    topFace: Number(item.dataset.stackTopFace ?? 0),
    marginRight: Number.parseFloat(getComputedStyle(item).marginRight) || 0,
  }));
}

/** The row item a strip x belongs to (its slot, else the nearest one). */
export function centreAnchorOf(
  items: readonly RowItemBox[],
  centreX: number,
): RowItemBox | null {
  const bookId = anchorAtX(items, centreX);
  return items.find((item) => item.bookId === bookId) ?? null;
}

/**
 * Row items as they will stand once `moving`'s own board slot (if any) is
 * gone: items after its seam shift left by its width plus the seam gap.
 * Every commit and seat computation runs in this post-commit layout, so a
 * board piece carried to a front drop — or to another seam — lands where
 * its preview stood instead of a slot-width away from it. The lean margins
 * in the snapshot already match the post-commit plan (the signed board
 * reserve, below); only the flex slot itself needs removing arithmetically.
 */
export function withoutBoardSlot(
  items: readonly RowItemBox[],
  moving: ShelfObject | null | undefined,
): RowItemBox[] {
  if (!moving || moving.depth !== "board") {
    return items.map((item) => ({ ...item }));
  }
  const slotPx = OBJECT_SIZES[moving.kind].width + SPINE_GAP_PX;
  const after = moving.afterBookId ?? null;
  const seamAt = items.findIndex((item) => item.bookId === after);
  // `afterBookId: null` (or a deleted anchor) is the row's end: no item
  // stands after the slot, so nothing shifts.
  const cut = after === null || seamAt < 0 ? items.length - 1 : seamAt;
  return items.map((item, index) =>
    index > cut
      ? { ...item, left: item.left - slotPx, right: item.right - slotPx }
      : { ...item },
  );
}

/**
 * The pile an `on-top` drop seats on and the height its painted top face
 * offers: the pile under the point when there is one, else the nearest
 * pile — a drop latched from the depth bar releases over the bar, not over
 * the pile, and the modelled seat is still that pile's top face. Pure over
 * already-measured items: this is the per-move form.
 */
export function topSeatForItems(
  items: readonly RowItemBox[],
  centreX: number,
  stackTopFaces?: ReadonlyMap<number, number>,
): { baseBookId: number; seat: number } | null {
  const piles = items.filter((item) => item.isPile);
  const pile =
    piles.find((item) => centreX >= item.left && centreX <= item.right) ??
    piles.reduce<RowItemBox | null>((best, item) => {
      const distance =
        centreX < item.left
          ? item.left - centreX
          : centreX > item.right
            ? centreX - item.right
            : 0;
      const bestDistance = best
        ? centreX < best.left
          ? best.left - centreX
          : centreX > best.right
            ? centreX - best.right
            : 0
        : Number.POSITIVE_INFINITY;
      return distance < bestDistance ? item : best;
    }, null);
  if (!pile) return null;
  return {
    baseBookId: pile.bookId,
    seat: stackTopFaces?.get(pile.bookId) ?? pile.topFace,
  };
}

/** The DOM form of `topSeatForItems`, for the discrete commit/preview reads. */
export function topSeatAt(
  strip: HTMLElement,
  centreX: number,
  stackTopFaces?: ReadonlyMap<number, number>,
): { baseBookId: number; seat: number } | null {
  return topSeatForItems(rowItemsOf(strip), centreX, stackTopFaces);
}

/**
 * Where a board piece lands at `seamBookId`'s seam, in the layout whose
 * items are `items` (already without the moving piece's own slot):
 * existing board pieces at that seam paint first, then the seam gap, then
 * this box. The seam BOOK is always decided by the caller against the
 * screen layout the finger actually points at (`null` = the row's end);
 * the seat arithmetic then runs in the post-commit layout — mixing the
 * two put a mid-row board piece's seam a slot-width out. `rawLeft` is
 * the unclamped seat (for the interior fit check); `left` is the same
 * seat clamped into the measured interior, which is what the live board
 * preview paints. The commit uses `afterBookId` and refuses when
 * `rawLeft` crosses the interior — preview and drop are the same seat,
 * so there is no release jump.
 */
export function boardSeatForItems(
  items: readonly RowItemBox[],
  objects: readonly ShelfObject[],
  kind: ShelfObjectKind,
  seamBookId: number | null,
  bounds: InteriorBounds,
): { left: number; rawLeft: number; afterBookId: number | null } {
  const last = items[items.length - 1] ?? null;
  const seam =
    seamBookId === null
      ? null
      : (items.find((item) => item.bookId === seamBookId) ?? null);
  const atEnd = !seam || seam.bookId === last?.bookId;
  const afterBookId = atEnd ? null : seam.bookId;
  // The seam book's lean margin stands between its border box and the
  // next row item; the seat starts after it, exactly where the flex row
  // will put the slot.
  const base = seam && !atEnd ? seam : last;
  let seamRight = base ? base.right + base.marginRight : 0;
  for (const object of objects) {
    if (object.depth !== "board") continue;
    const after = object.afterBookId ?? null;
    if (after !== afterBookId && !(atEnd && after === null)) continue;
    seamRight += SPINE_GAP_PX + OBJECT_SIZES[object.kind].width;
  }
  const rawLeft = seamRight + (items.length > 0 ? SPINE_GAP_PX : 0);
  return {
    left: clampToInteriorPx(rawLeft, OBJECT_SIZES[kind].width, bounds),
    rawLeft,
    afterBookId,
  };
}

/**
 * How much lean room a depth choice must simulate before the drop measures
 * its anchor. Joining the board spends the piece's width plus its seam gap
 * (positive); leaving it for an anchored depth gives that slot back
 * (negative), so the row the preview and the commit plan measure is the
 * row the drop will paint into — neighbours stop jumping at release.
 * `poseShelfLeans` reads a negative reserve as spend already removed.
 */
export function reserveWidthFor(
  object: ShelfObject,
  depth: ShelfObjectDepth | null,
): number {
  const width = OBJECT_SIZES[object.kind].width;
  if (depth === "board" && object.depth !== "board") return width;
  if (depth !== null && depth !== "board" && object.depth === "board") {
    return -(width + SPINE_GAP_PX);
  }
  return 0;
}

/**
 * Everything a drag's pointermove may read, measured ONCE at pickup (and
 * re-measured only when the depth lane — and with it the lean reserve —
 * changes): the strip's client rect, the measured interior, and the row
 * items in their post-commit layout. A move handler that reads none of
 * these from the DOM cannot force a reflow mid-drag.
 */
export interface DragSnapshot {
  stripLeft: number;
  stripTop: number;
  stripWidth: number;
  stripBottom: number;
  bounds: InteriorBounds;
  /** Row items in the post-commit layout (the moving slot removed). */
  items: RowItemBox[];
  /** Row items as painted on screen (the finger's seam lookup). */
  screenItems: RowItemBox[];
  origin: { left: number; top: number };
}

export function snapshotOf(
  strip: HTMLElement,
  origin: { left: number; top: number },
  moving?: ShelfObject | null,
): DragSnapshot {
  const rect = strip.getBoundingClientRect();
  const screenItems = rowItemsOf(strip);
  return {
    stripLeft: rect.left,
    stripTop: rect.top,
    stripWidth: rect.width,
    stripBottom: rect.bottom,
    bounds: interiorBoundsOf(strip),
    items: withoutBoardSlot(screenItems, moving),
    screenItems,
    origin,
  };
}

/** The followed box's left edge for a finger at `clientX`, interior-clamped. */
export function followedLeftPx(
  snapshot: DragSnapshot,
  clientX: number,
  grabOffsetX: number,
  width: number,
): number {
  return clampToInteriorPx(
    clientX - snapshot.stripLeft - grabOffsetX,
    width,
    snapshot.bounds,
  );
}

export type CommitPlan =
  | {
      ok: true;
      depth: ShelfObjectDepth;
      anchorBookId: number | null;
      x: number;
      afterBookId: number | null;
    }
  | { ok: false; message: string };

/**
 * The commit a free drag makes for `depth`, from the followed box: the book
 * under the box's centre anchors a front/behind drop (its stored `x` may go
 * negative when the object is wider than that book — the paint clamp and
 * this box agree, so the drop lands where the preview stood); the board
 * stands after the book under the finger, refused only when that seam's
 * seat would cross the case interior; `on-top` needs the centre over a pile.
 */
export function commitPlanFor(
  gesture: {
    object: ShelfObject;
    left: number;
    fingerX: number;
    stackTopFaces?: ReadonlyMap<number, number>;
  },
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  objects: readonly ShelfObject[],
): CommitPlan {
  const size = OBJECT_SIZES[gesture.object.kind];
  const bounds = interiorBoundsOf(strip);
  const left = clampToInteriorPx(gesture.left, size.width, bounds);
  const centre = left + size.width / 2;
  // Post-commit layout: without the moving piece's own board slot, under
  // the lean plan the signed reserve already simulated. Measuring here is
  // what makes the drop land on the previewed box with no settle jump.
  // The board seam book, though, is the book under the finger on SCREEN.
  const screenItems = rowItemsOf(strip);
  const items = withoutBoardSlot(screenItems, gesture.object);
  if (depth === "board") {
    const seamBookId =
      centreAnchorOf(screenItems, gesture.fingerX)?.bookId ?? null;
    const seat = boardSeatForItems(
      items,
      objects.filter((entry) => entry.id !== gesture.object.id),
      gesture.object.kind,
      seamBookId,
      bounds,
    );
    if (seat.rawLeft + size.width > bounds.maxRight) {
      return {
        ok: false,
        message:
          "No room for it on the board here: its box would cross the case edge.",
      };
    }
    return { ok: true, depth, anchorBookId: null, x: 0, afterBookId: seat.afterBookId };
  }
  if (depth === "top") {
    const seat = topSeatForItems(items, centre, gesture.stackTopFaces);
    const pile = seat
      ? items.find((item) => item.bookId === seat.baseBookId)
      : undefined;
    if (!seat || !pile) {
      return {
        ok: false,
        message: "On top needs a stack: lay two books flat first.",
      };
    }
    return {
      ok: true,
      depth,
      anchorBookId: seat.baseBookId,
      x: Math.round(left - pile.left),
      afterBookId: null,
    };
  }
  const anchor = centreAnchorOf(items, centre);
  if (!anchor) {
    // No book anywhere under the centre (an empty shelf): the board is the
    // only honest seat, exactly as the depth plan withholds front there.
    return commitPlanFor(gesture, "board", strip, objects);
  }
  return {
    ok: true,
    depth,
    anchorBookId: anchor.bookId,
    x: Math.round(left - anchor.left),
    afterBookId: null,
  };
}

/**
 * How far the painted object landed from the previewed strip-relative left,
 * once the row has re-settled. Leaving or joining the board re-plans the
 * lean margins, which can shift the anchor book's layout offset by a few
 * dozen px after the drop; the stored offset was computed against the
 * pre-commit layout, so the paint would sit drifted from the finger. The
 * commit paths measure the drift once the paint is stable and re-issue the
 * move with the offset corrected, so the object stands where the preview
 * stood — on screen now and after a reload.
 */
export async function landedDriftPx(
  shelfId: number,
  objectId: number,
  expectedLeftStrip: number,
): Promise<number> {
  const frame = () =>
    new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  let last: number | null = null;
  let stable = 0;
  for (let attempt = 0; attempt < 40; attempt += 1) {
    await frame();
    const section = document.querySelector(
      `section[data-shelf-id="${shelfId}"]`,
    );
    const strip =
      section?.querySelector<HTMLElement>(".v4-books") ?? null;
    const element =
      section?.querySelector<HTMLElement>(`[data-object-id="${objectId}"]`) ??
      null;
    if (!strip || !element) continue;
    const landed =
      element.getBoundingClientRect().left -
      strip.getBoundingClientRect().left;
    const drift = Math.round(expectedLeftStrip - landed);
    if (drift === last) {
      stable += 1;
      // Four equal frames: the row's resize-observer settle lands a frame
      // or two after the first paint, and correcting against the
      // intermediate layout would leave a few px of drift behind.
      if (stable >= 4) return drift;
    } else {
      stable = 0;
      last = drift;
    }
  }
  return last ?? 0;
}

/** The gesture facts the preview maths reads. */
export interface ObjectPreviewGesture {
  object: ShelfObject;
  /** The finger-followed box's left edge, strip-relative (layer-relative). */
  left: number;
  /** The finger's strip-relative x (the board seam's book). */
  fingerX?: number;
  /** Every object on the shelf, for the board seat's seam neighbours. */
  objects?: readonly ShelfObject[];
  stackTopFaces?: ReadonlyMap<number, number>;
}

/**
 * Where the object will land, in the layer's own coordinates. Anchored
 * depths show the finger-followed box itself; the board shows its SEAT —
 * the seam the finger is over, in the post-commit layout — because a
 * board piece is a row item and its seam is the only pose the model can
 * store. The seat steps only when the finger crosses a book, and it is
 * the pose the release commits, so there is no release jump. Seated on
 * the strip floor (or on the pile's painted top face for `on-top`).
 * Discrete form (lift, lane change, pin): the per-move form paints the
 * same numbers imperatively from the pickup snapshot.
 */
export function previewFor(
  gesture: ObjectPreviewGesture,
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  origin: { left: number; top: number },
): { left: number; top: number; width: number; height: number } {
  const size = OBJECT_SIZES[gesture.object.kind];
  const stripRect = strip.getBoundingClientRect();
  const bounds = interiorBoundsOf(strip);
  const screenItems = rowItemsOf(strip);
  const items = withoutBoardSlot(screenItems, gesture.object);
  let left = clampToInteriorPx(gesture.left, size.width, bounds);
  if (depth === "board") {
    const seamBookId =
      centreAnchorOf(screenItems, gesture.fingerX ?? gesture.left)?.bookId ??
      null;
    left = boardSeatForItems(
      items,
      (gesture.objects ?? []).filter(
        (entry) => entry.id !== gesture.object.id,
      ),
      gesture.object.kind,
      seamBookId,
      bounds,
    ).left;
  }
  let seat = 0;
  if (depth === "top") {
    seat =
      topSeatForItems(items, left + size.width / 2, gesture.stackTopFaces)
        ?.seat ?? 0;
  }
  return {
    left,
    top: stripRect.bottom - origin.top - size.height - seat,
    width: size.width,
    height: size.height,
  };
}
