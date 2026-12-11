/**
 * Whether a pile would fit the **drawn** board, asked before the command.
 *
 * The service measures a shelf by its stored `width_px`. A phone draws the
 * case narrower than that floor plan (the prototype's 640 against ~352 css
 * px), so a form or an add that the service accepts can paint its pile past
 * the case's right edge. The wall already clamps room for moves and objects;
 * this is the same clamp for piles.
 *
 * It uses the same pure pile geometry (`bandOf`, `pileFootprint`) and row
 * arithmetic (`shelfItemsUsedPx`) as the mock and the plate, so the numbers it
 * names are the ones the reader sees. The command still runs through the
 * service, which remains the final arbiter; this only refuses a pile the case
 * cannot paint.
 */
import type { Book, ShelfObject, ShelfStack } from "../platform";
import {
  bandOf,
  defaultDxPx,
  defaultDzPx,
  defaultYawDeg,
  pileFootprint,
} from "./stackPose.ts";
import type { StackPlan } from "./stackDrag.ts";
import { SPINE_GAP_PX, bookWidthPx } from "./shelfRoom.ts";
import { shelfItemsUsedPx } from "./shelfObjectPlan.ts";

/** The stack plans that add a pile to the row. */
export type PilePlan = Extract<
  StackPlan,
  { action: "form" | "add" | "liftThenForm" | "liftThenAdd" }
>;

export interface StackBoardFit {
  fits: boolean;
  /** The row without the books this plan lies down. */
  usedPx: number;
  /** The new pile's footprint plus the seam before it. */
  neededPx: number;
  /** What the drawn board had left before the pile, px. */
  freePx: number;
}

function orderBands(stack: ShelfStack): ShelfStack["bands"] {
  return [...stack.bands].sort((left, right) => left.position - right.position);
}

function footprintOf(
  stack: ShelfStack,
  byId: ReadonlyMap<number, Book>,
): number {
  return pileFootprint(
    orderBands(stack).map((band) => bandOf(byId.get(band.bookId), band)),
  );
}

function defaultBand(
  bookId: number,
  position: number,
): ShelfStack["bands"][number] {
  return {
    bookId,
    position,
    yawDeg: defaultYawDeg(position),
    dxPx: defaultDxPx(position),
    dzPx: defaultDzPx(position),
  };
}

/** The pile a plan would make, in the shelf's own terms. */
export function stackBoardFit(args: {
  plan: PilePlan;
  /** The book the hand is carrying. */
  movingBookId: number;
  shelfId: number;
  /** The case's drawn width, px. */
  boardPx: number;
  books: readonly Book[];
  stacks: readonly ShelfStack[];
  objects: readonly ShelfObject[];
}): StackBoardFit | null {
  const { plan, movingBookId, shelfId, boardPx, books, stacks, objects } = args;
  const byId = new Map(books.map((book) => [book.id, book]));
  const onShelf = books.filter((book) => book.shelfId === shelfId);
  const piles = stacks.filter((stack) => stack.shelfId === shelfId);
  const objectsOnShelf = objects.filter(
    (object) => object.shelfId === shelfId && object.depth === "board",
  );
  const pileOf = (bookId: number) =>
    piles.find((stack) => stack.bands.some((band) => band.bookId === bookId));

  const widths: number[] = [];
  const excludedBooks = new Set<number>();
  const excludedPiles = new Set<number>();
  let newPile: ShelfStack | null = null;

  if (plan.action === "form") {
    // Two standing spines become one pile at the target's slot.
    excludedBooks.add(plan.baseBookId);
    excludedBooks.add(movingBookId);
    newPile = {
      stackId: plan.baseBookId,
      shelfId,
      bands: [
        defaultBand(plan.baseBookId, 0),
        defaultBand(movingBookId, 1),
      ],
    };
  } else if (plan.action === "add") {
    // A standing spine joins an existing pile at the seam under the finger.
    excludedBooks.add(movingBookId);
    const target = piles.find((stack) => stack.stackId === plan.stackId);
    if (!target) return null;
    excludedPiles.add(target.stackId);
    const order = orderBands(target);
    const at = Math.max(0, Math.min(order.length, plan.position));
    const grown = [
      ...order.slice(0, at),
      defaultBand(movingBookId, at),
      ...order.slice(at),
    ].map((band, index) => ({ ...band, position: index }));
    newPile = { ...target, bands: grown };
  } else if (plan.action === "liftThenForm") {
    // A band leaves its pile, stands up, then is laid onto a standing book.
    excludedBooks.add(plan.baseBookId);
    const source = pileOf(plan.bookId);
    if (source) {
      excludedPiles.add(source.stackId);
      const remaining = orderBands(source).filter(
        (band) => band.bookId !== plan.bookId,
      );
      if (remaining.length >= 2) {
        widths.push(
          pileFootprint(
            remaining.map((band) => bandOf(byId.get(band.bookId), band)),
          ),
        );
      } else if (remaining.length === 1) {
        const book = byId.get(remaining[0].bookId);
        widths.push(book ? bookWidthPx(book) : 0);
      }
    }
    newPile = {
      stackId: plan.baseBookId,
      shelfId,
      bands: [
        defaultBand(plan.baseBookId, 0),
        defaultBand(plan.bookId, 1),
      ],
    };
  } else {
    // liftThenAdd: a band leaves its pile, stands up, then joins another
    // pile at the seam. The source pile's remainder keeps spending its
    // (smaller) footprint or a lone spine; the target pile grows by the
    // band at its default pose for that seam.
    const source = pileOf(plan.bookId);
    if (source) {
      excludedPiles.add(source.stackId);
      const remaining = orderBands(source).filter(
        (band) => band.bookId !== plan.bookId,
      );
      if (remaining.length >= 2) {
        widths.push(
          pileFootprint(
            remaining.map((band) => bandOf(byId.get(band.bookId), band)),
          ),
        );
      } else if (remaining.length === 1) {
        const book = byId.get(remaining[0].bookId);
        widths.push(book ? bookWidthPx(book) : 0);
      }
    }
    const target = piles.find((stack) => stack.stackId === plan.stackId);
    if (!target) return null;
    excludedPiles.add(target.stackId);
    const order = orderBands(target);
    const at = Math.max(0, Math.min(order.length, plan.position));
    const grown = [
      ...order.slice(0, at),
      defaultBand(plan.bookId, at),
      ...order.slice(at),
    ].map((band, index) => ({ ...band, position: index }));
    newPile = { ...target, bands: grown };
  }

  if (!newPile) return null;
  const newWidth = footprintOf(newPile, byId);

  for (const book of onShelf) {
    const pile = pileOf(book.id);
    if (pile) {
      if (pile.stackId === book.id && !excludedPiles.has(pile.stackId)) {
        widths.push(footprintOf(pile, byId));
      }
      continue;
    }
    if (excludedBooks.has(book.id)) continue;
    widths.push(bookWidthPx(book));
  }

  const neededPx = newWidth + (widths.length > 0 ? SPINE_GAP_PX : 0);
  const usedPx = shelfItemsUsedPx(widths, objectsOnShelf);
  return {
    fits: usedPx + neededPx <= boardPx,
    usedPx,
    // The refusal names whole pixels (the board width it is measured
    // against is a fractional client width, the pile footprint a float).
    neededPx: Math.round(neededPx),
    freePx: Math.round(Math.max(0, boardPx - usedPx)),
  };
}

/** The pile's own width, for tests and for a caller that already has a pile. */
export function pileWidthOf(
  stack: ShelfStack,
  books: readonly Book[],
): number {
  return footprintOf(stack, new Map(books.map((book) => [book.id, book])));
}
