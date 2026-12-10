import type {
  ShelfObject,
  ShelfObjectDepth,
  ShelfObjectKind,
} from "../platform";
import {
  CASE_INTERIOR_MARGIN_PX,
  OBJECT_SIZES,
  anchorAtX,
  clampObjectLeftPx,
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

/** One row item (a standing spine, or a pile addressed by its base book). */
export interface RowItemBox extends ShelfSlotBox {
  width: number;
  /** True when the item is a pile: the only anchor an `on-top` object seats on. */
  isPile: boolean;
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
 * The pile an `on-top` drop seats on and the height its painted top face
 * offers: the pile under the point when there is one, else the nearest
 * pile — a drop latched from the depth bar releases over the bar, not over
 * the pile, and the modelled seat is still that pile's top face.
 */
export function topSeatAt(
  strip: HTMLElement,
  centreX: number,
  stackTopFaces?: ReadonlyMap<number, number>,
): { baseBookId: number; seat: number } | null {
  const piles = rowItemsOf(strip).filter((item) => item.isPile);
  const pile =
    piles.find(
      (item) => centreX >= item.left && centreX <= item.right,
    ) ??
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
  const element = strip.querySelector<HTMLElement>(
    `:scope > .v4-stack-item[data-book-id="${pile.bookId}"]`,
  );
  const seat =
    stackTopFaces?.get(pile.bookId) ??
    Number(element?.dataset.stackTopFace ?? 0);
  return { baseBookId: pile.bookId, seat };
}

/**
 * Whether a board piece of `kind` keeps its whole box inside the drawn case
 * interior at the seam after `anchorBookId` (the row's end when null):
 * existing board pieces at that seam paint first, then the seam gap, then
 * this box.
 */
export function boardSeamFitsAt(
  strip: HTMLElement,
  objects: readonly ShelfObject[],
  kind: ShelfObjectKind,
  anchorBookId: number | null,
): boolean {
  const items = Array.from(
    strip.querySelectorAll<HTMLElement>(
      ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
    ),
  );
  let maxRight = 0;
  let anchorRight: number | null = null;
  let lastBookId: number | null = null;
  for (const item of items) {
    maxRight = Math.max(maxRight, item.offsetLeft + item.offsetWidth);
    lastBookId = Number(item.dataset.bookId);
    if (Number(item.dataset.bookId) === anchorBookId) {
      anchorRight = item.offsetLeft + item.offsetWidth;
    }
  }
  let seamRight = anchorRight ?? maxRight;
  const atEnd = anchorBookId === null || anchorBookId === lastBookId;
  for (const object of objects) {
    if (object.depth !== "board") continue;
    const after = object.afterBookId ?? null;
    if (after !== anchorBookId && !(atEnd && after === null)) continue;
    seamRight += SPINE_GAP_PX + OBJECT_SIZES[object.kind].width;
  }
  const seamLeft = seamRight + (items.length > 0 ? SPINE_GAP_PX : 0);
  return (
    seamLeft + OBJECT_SIZES[kind].width <=
    strip.clientWidth - CASE_INTERIOR_MARGIN_PX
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
  const stripWidth = strip.getBoundingClientRect().width;
  const left = clampObjectLeftPx(gesture.left, size.width, stripWidth);
  const centre = left + size.width / 2;
  const items = rowItemsOf(strip);
  if (depth === "board") {
    const seam = centreAnchorOf(items, gesture.fingerX);
    const last = items[items.length - 1] ?? null;
    const afterBookId =
      !seam || seam.bookId === last?.bookId ? null : seam.bookId;
    if (
      !boardSeamFitsAt(
        strip,
        objects.filter((entry) => entry.id !== gesture.object.id),
        gesture.object.kind,
        afterBookId,
      )
    ) {
      return {
        ok: false,
        message:
          "No room for it on the board here: its box would cross the case edge.",
      };
    }
    return { ok: true, depth, anchorBookId: null, x: 0, afterBookId };
  }
  if (depth === "top") {
    const seat = topSeatAt(strip, centre, gesture.stackTopFaces);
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
  stackTopFaces?: ReadonlyMap<number, number>;
}

/**
 * Where the object will land, in the layer's own coordinates: the followed
 * box, clamped into the drawn case interior, seated on the strip floor (or
 * on the pile's painted top face for `on-top`, when the box centre is over
 * a pile). The committed paint uses the same clamp and seat, so preview and
 * drop cannot disagree.
 */
export function previewFor(
  gesture: ObjectPreviewGesture,
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  origin: { left: number; top: number },
): { left: number; top: number; width: number; height: number } {
  const size = OBJECT_SIZES[gesture.object.kind];
  const stripRect = strip.getBoundingClientRect();
  const left = clampObjectLeftPx(gesture.left, size.width, stripRect.width);
  let seat = 0;
  if (depth === "top") {
    seat =
      topSeatAt(strip, left + size.width / 2, gesture.stackTopFaces)?.seat ??
      0;
  }
  return {
    left,
    top: stripRect.bottom - origin.top - size.height - seat,
    width: size.width,
    height: size.height,
  };
}
