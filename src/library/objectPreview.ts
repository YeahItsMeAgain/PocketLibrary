import type {
  ShelfObject,
  ShelfObjectDepth,
  ShelfObjectKind,
} from "../platform";
import { anchorElement } from "./shelfObjectAnchor";
import {
  CASE_INTERIOR_MARGIN_PX,
  OBJECT_SIZES,
  anchorAtX,
  clampObjectLeftPx,
  objectXAtPoint,
} from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";

/**
 * Where a moving shelf object will land, and where its box may stand on the
 * board — the preview maths shared by the object drag, kept out of
 * `ShelfObjects.tsx` so that file stays the gesture and the view. Every
 * answer here keeps the object's whole box inside the drawn case interior.
 */

/** The gesture facts the preview maths reads. */
export interface ObjectPreviewGesture {
  object: ShelfObject;
  anchorBookId: number | null;
  x: number;
  stackTopFaces?: ReadonlyMap<number, number>;
}

/**
 * Whether a board piece of `kind` keeps its whole box inside the drawn case
 * interior at the seam after `anchorBookId` (the row's end when null):
 * existing board pieces at that seam paint first, then the seam gap, then
 * this box. Mirrors `previewFor`'s board seam so offer, preview and commit
 * agree.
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

/**
 * The row item under a client x, and the offset that centres an object of
 * `kind` on it. The pickup and every over-row move share this one rule, so the
 * carried preview and the committed seat cannot disagree.
 */
export function anchorForPoint(
  strip: HTMLElement,
  clientX: number,
  kind: ShelfObjectKind,
): { anchorBookId: number | null; x: number } {
  const stripRect = strip.getBoundingClientRect();
  const rowItems = Array.from(
    strip.querySelectorAll<HTMLElement>(
      ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
    ),
  );
  const anchorBookId = anchorAtX(
    rowItems.map((item) => ({
      bookId: Number(item.dataset.bookId),
      left: item.offsetLeft,
      right: item.offsetLeft + item.offsetWidth,
    })),
    clientX - stripRect.left,
  );
  if (anchorBookId === null) return { anchorBookId: null, x: 0 };
  const anchor = anchorElement(strip, anchorBookId);
  if (!anchor) return { anchorBookId, x: 0 };
  return {
    anchorBookId,
    x: objectXAtPoint(
      clientX - stripRect.left,
      OBJECT_SIZES[kind].width,
      anchor.element.offsetLeft,
      stripRect.width,
    ),
  };
}

/**
 * Where the object will land, in the layer's own coordinates.
 *
 * This is what makes the preview and the drop agree. A `board` object is
 * placed after the row's own items, so its landing point is the measured right
 * edge of the last one; an anchored object sits at its anchor's laid-out left
 * edge plus the offset frozen at pickup. Nothing here re-reads the finger, so
 * a trip to the control cannot move the answer.
 */
export function previewFor(
  gesture: ObjectPreviewGesture,
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  origin: { left: number; top: number },
): { left: number; top: number; width: number; height: number } {
  const size = OBJECT_SIZES[gesture.object.kind];
  const stripRect = strip.getBoundingClientRect();
  const height = size.height;
  if (depth === "board") {
    const items = Array.from(
      strip.querySelectorAll<HTMLElement>(
        ":scope > .spine, :scope > .v4-board-object, :scope > .v4-stack-item",
      ),
    );
    let right = 0;
    for (const item of items) {
      right = Math.max(right, item.offsetLeft + item.offsetWidth);
    }
    // A board object may now be inserted after the book it was picked up
    // against: the preview sits in that seam, not always at the row's end.
    const anchorItem =
      gesture.anchorBookId === null
        ? null
        : items.find(
            (item) =>
              item.dataset.bookId !== undefined &&
              Number(item.dataset.bookId) === gesture.anchorBookId,
          );
    if (anchorItem) {
      right = anchorItem.offsetLeft + anchorItem.offsetWidth;
    }
    return {
      // The board object is one more item in the row: its gap after the last
      // item is the same seam the row draws (SPINE_GAP_PX), or the preview and
      // the committed drop would disagree by the seam's width. The whole box
      // is clamped inside the drawn case interior either way.
      left:
        stripRect.left +
        clampObjectLeftPx(
          items.length > 0 ? right + SPINE_GAP_PX : 0,
          size.width,
          stripRect.width,
        ) -
        origin.left,
      top: stripRect.bottom - height - origin.top,
      width: size.width,
      height,
    };
  }
  const anchor = gesture.anchorBookId
    ? anchorElement(strip, gesture.anchorBookId)
    : null;
  // The anchored object is placed by `useAnchorObjects` at its anchor's
  // *layout* offset plus the frozen x, so the preview must use the same two
  // numbers rather than a painted rect a lean could have moved. A `top` object
  // sits on the pile's painted top face, exactly as `useAnchorObjects` seats it.
  const anchorLeft = anchor ? anchor.element.offsetLeft : 0;
  let seat = 0;
  if (depth === "top") {
    // The pile's own painted top face: the same number the pile renders, read
    // from the pure geometry so the preview cannot disagree with the drop.
    const stackId = gesture.anchorBookId;
    if (stackId !== null && gesture.stackTopFaces) {
      seat = gesture.stackTopFaces.get(stackId) ?? 0;
    }
    if (!seat) seat = Number(anchor?.pile?.dataset.stackTopFace ?? 0);
  }
  return {
    left: clampObjectLeftPx(
      anchorLeft + gesture.x,
      size.width,
      stripRect.width,
    ),
    top: stripRect.bottom - origin.top - height - seat,
    width: size.width,
    height,
  };
}
