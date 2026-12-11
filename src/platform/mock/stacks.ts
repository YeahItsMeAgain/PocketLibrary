import type { Book, Shelf, ShelfObject, ShelfStack, StackBand } from "../types";
import {
  defaultDxPx,
  defaultDzPx,
  defaultYawDeg,
  bandDepth,
  bandLength,
  pileFitsHeight,
  pileFootprint,
  pileHeight,
  type Band,
} from "../../library/stackPose";
import { bookWidthPx, freePx, neededPx, usedPx } from "../../library/shelfRoom";
import { shelfSpineStyle } from "../../library/spine";

/**
 * Stacks for the mock platform.
 *
 * The mock answers the same questions as the real core, from the same pure
 * arithmetic in `src/library/stackPose.ts`, so an e2e test that seeds a pile
 * sees the room and the refusal the shipped service applies. The command
 * bodies live here rather than in the platform closure so that closure stays
 * under its size budget.
 *
 * This mirrors `core/src/service/stack.rs`.
 */

/** What the stack commands need to know about the library. */
export interface StackContext {
  books(): Book[];
  shelves(): Shelf[];
  objects(): ShelfObject[];
  stacks(): ShelfStack[];
  setStacks(next: ShelfStack[]): void;
}

/** A refusal in the command API's shape. */
function stackError(code: string, message: string) {
  return { code, message };
}

function booksOn(context: StackContext, shelfId: number): Book[] {
  return context.books().filter((book) => book.shelfId === shelfId);
}

/** The width each item in a shelf's row spends, piles counted once. */
export function rowWidths(
  books: readonly Book[],
  objects: readonly ShelfObject[],
  stacks: readonly ShelfStack[],
): number[] {
  const baseOf = new Map<number, number>();
  for (const stack of stacks) {
    for (const band of stack.bands) baseOf.set(band.bookId, stack.stackId);
  }
  const widths: number[] = [];
  for (const book of books) {
    const base = baseOf.get(book.id);
    if (base === undefined) {
      widths.push(bookWidthPx(book));
    } else if (base === book.id) {
      const stack = stacks.find((candidate) => candidate.stackId === base);
      if (stack) widths.push(stackFootprint(stack, books));
    }
  }
  for (const object of objects) {
    if (object.depth === "board") {
      const width =
        object.kind === "plant"
          ? 72
          : object.kind === "candle"
            ? 50
            : object.kind === "frame"
              ? 70
              : object.kind === "skull"
                ? 128
                : 74;
      widths.push(width);
    }
  }
  return widths;
}

/** The bands of a pile in the physical terms the geometry needs. */
export function stackBands(stack: ShelfStack, books: readonly Book[]): Band[] {
  return stack.bands.map((band) => {
    const book = books.find((candidate) => candidate.id === band.bookId);
    const length = bandLength(book ? standingHeight(book) : 220);
    return {
      width: length,
      thickness: book ? bookWidthPx(book) : 30,
      depth: bandDepth(length),
      yaw: band.yawDeg,
      dx: band.dxPx,
      dz: band.dzPx,
    };
  });
}

/**
 * A book's standing height — the same number its spine draws.
 *
 * This deliberately calls the one implementation rather than repeating its
 * arithmetic: a hand-rolled copy here made the mock's pile length drift from
 * the wall's, which changes the footprint and therefore whether a pile fits.
 */
export function standingHeight(book: Book): number {
  return shelfSpineStyle(book).height;
}

/** The width a pile spends in the row: the union of its bands. */
export function stackFootprint(stack: ShelfStack, books: readonly Book[]): number {
  return pileFootprint(stackBands(stack, books));
}

/** The pile a book belongs to, if any. */
function stackOfBook(
  stacks: readonly ShelfStack[],
  bookId: number,
): ShelfStack | undefined {
  return stacks.find((stack) => stack.bands.some((band) => band.bookId === bookId));
}

/** Every pile on every shelf. */
export function listStacks(context: StackContext): ShelfStack[] {
  return context.stacks().map((stack) => ({ ...stack, bands: stack.bands.map((b) => ({ ...b })) }));
}

/**
 * Form a pile from `bookIds`, bottom-first.
 *
 * The pile spends its footprint once. The row is measured with the lifted
 * spines taken out and the pile put in, so a refusal names what the pile needs
 * and what the rest of the row leaves free — the same numbers the room report
 * gives once the pile exists.
 */
export function formStack(
  context: StackContext,
  bookIds: number[],
): ShelfStack {
  if (bookIds.length < 2) {
    throw stackError("stack_too_short", "A stack needs at least two books lying flat.");
  }
  const books = context.books();
  const chosen = bookIds.map((id) => {
    const book = books.find((candidate) => candidate.id === id);
    if (!book) throw stackError("book_not_found", "That book could not be found.");
    return book;
  });
  const shelfId = chosen[0].shelfId;
  if (shelfId === null || chosen.some((book) => book.shelfId !== shelfId)) {
    throw stackError("stack_needs_one_shelf", "A stack is made from books on one shelf.");
  }
  for (const book of chosen) {
    if (stackOfBook(context.stacks(), book.id)) {
      throw stackError("already_stacked", "That book is already in a stack.");
    }
  }
  const shelf = context.shelves().find((candidate) => candidate.id === shelfId);
  if (!shelf) throw stackError("shelf_not_found", "That shelf could not be found.");

  const bands: StackBand[] = chosen.map((book, position) => ({
    bookId: book.id,
    position,
    yawDeg: defaultYawDeg(position),
    dxPx: defaultDxPx(position),
    dzPx: defaultDzPx(position),
  }));
  const probe: ShelfStack = { stackId: chosen[0].id, shelfId, bands };
  const shapes = stackBands(probe, books);
  if (!pileFitsHeight(pileHeight(shapes))) {
    throw stackError(
      "stack_too_tall",
      "That pile is taller than the shelf head.",
    );
  }

  const row = booksOn(context, shelfId);
  const objects = context.objects().filter((object) => object.shelfId === shelfId);
  const stacks = context.stacks().filter((stack) => stack.shelfId === shelfId);
  const widthsWithout = rowWidths(
    row.filter((book) => !bookIds.includes(book.id)),
    objects,
    stacks,
  );
  const usedWithout = usedPx(widthsWithout);
  const needed = neededPx(widthsWithout.length, stackFootprint(probe, books));
  if (usedWithout + needed > shelf.widthPx) {
    throw stackError(
      "shelf_full",
      `That shelf has no room left: it needs ${Math.round(needed)} px and has ${freePx(
        shelf.widthPx,
        usedWithout,
      )} px free.`,
    );
  }

  context.setStacks([...context.stacks(), probe]);
  return { ...probe, bands: bands.map((band) => ({ ...band })) };
}

/** Move one band to a new bottom-first position. */
export function moveStackBand(
  context: StackContext,
  bookId: number,
  position: number,
): ShelfStack {
  const stack = stackOfBook(context.stacks(), bookId);
  if (!stack) throw stackError("stack_not_found", "That stack could not be found.");
  if (!Number.isInteger(position) || position < 0 || position >= stack.bands.length) {
    throw stackError("invalid_target", "That band cannot go there.");
  }
  const order = [...stack.bands].sort((left, right) => left.position - right.position);
  const at = order.findIndex((band) => band.bookId === bookId);
  const [moved] = order.splice(at, 1);
  order.splice(position, 0, moved);
  const next: ShelfStack = {
    ...stack,
    bands: order.map((band, index) => ({ ...band, position: index })),
  };
  context.setStacks(context.stacks().map((candidate) => (candidate.stackId === next.stackId ? next : candidate)));
  return { ...next, bands: next.bands.map((band) => ({ ...band })) };
}

/**
 * Lay a standing book onto an existing pile at `position`.
 *
 * The pile's **new** footprint is re-checked against the row: a turn or a
 * longer book can widen it, and a pile that no longer fits is refused with the
 * numbers. Mirrors `add_to_stack` in `core/src/service/stack.rs`.
 */
export function addToStack(
  context: StackContext,
  bookId: number,
  stackId: number,
  position: number,
): ShelfStack {
  const stack = context.stacks().find((candidate) => candidate.stackId === stackId);
  if (!stack) throw stackError("stack_not_found", "That stack could not be found.");
  const books = context.books();
  const joining = books.find((book) => book.id === bookId);
  if (!joining) throw stackError("book_not_found", "That book could not be found.");
  if (joining.shelfId !== stack.shelfId) {
    throw stackError("stack_needs_one_shelf", "That book is not on this shelf.");
  }
  if (stackOfBook(context.stacks(), bookId)) {
    throw stackError("already_stacked", "That book is already in a stack.");
  }
  if (!Number.isInteger(position) || position < 0 || position > stack.bands.length) {
    throw stackError("invalid_target", "That band cannot go there.");
  }
  const shelf = context.shelves().find((candidate) => candidate.id === stack.shelfId);
  if (!shelf) throw stackError("shelf_not_found", "That shelf could not be found.");

  const order = [...stack.bands].sort((left, right) => left.position - right.position);
  const grown: ShelfStack = {
    ...stack,
    bands: [
      ...order.slice(0, position),
      {
        bookId,
        position,
        yawDeg: defaultYawDeg(position),
        dxPx: defaultDxPx(position),
        dzPx: defaultDzPx(position),
      },
      ...order.slice(position),
    ].map((band, index) => ({ ...band, position: index })),
  };

  // Height first: the drawn pile must fit the case's head.
  const shapes = stackBands(grown, books);
  if (!pileFitsHeight(pileHeight(shapes))) {
    throw stackError("stack_too_tall", "That pile is taller than the shelf head.");
  }
  // Then room: the old pile's footprint comes out, the new one goes in once,
  // and the joining book stops spending its own spine.
  const row = booksOn(context, stack.shelfId);
  const objects = context.objects().filter((object) => object.shelfId === stack.shelfId);
  const others = context
    .stacks()
    .filter((candidate) => candidate.shelfId === stack.shelfId && candidate.stackId !== stackId);
  const widthsWithout = rowWidths(
    row.filter((book) => book.id !== bookId),
    objects,
    others,
  );
  const usedWithout = usedPx(widthsWithout);
  const needed = neededPx(widthsWithout.length, stackFootprint(grown, books));
  if (usedWithout + needed > shelf.widthPx) {
    throw stackError(
      "shelf_full",
      `That shelf has no room left: it needs ${Math.round(needed)} px and has ${freePx(
        shelf.widthPx,
        usedWithout,
      )} px free.`,
    );
  }

  context.setStacks(
    context.stacks().map((candidate) => (candidate.stackId === stackId ? grown : candidate)),
  );
  return { ...grown, bands: grown.bands.map((band) => ({ ...band })) };
}

/** Set one band's turn and stagger, refusing anything outside the camera. */
export function poseStackBand(
  context: StackContext,
  bookId: number,
  yawDeg: number,
  dxPx: number,
  dzPx: number,
): StackBand {
  const stack = stackOfBook(context.stacks(), bookId);
  if (!stack) throw stackError("stack_not_found", "That stack could not be found.");
  if (
    !Number.isFinite(yawDeg) ||
    Math.abs(yawDeg) > 45 ||
    !Number.isFinite(dxPx) ||
    Math.abs(dxPx) > 80 ||
    !Number.isFinite(dzPx) ||
    Math.abs(dzPx) > 160
  ) {
    throw stackError("invalid_band_pose", "That band cannot be turned or shifted that far.");
  }
  const band = stack.bands.find((candidate) => candidate.bookId === bookId);
  if (!band) throw stackError("stack_not_found", "That stack could not be found.");
  const next: StackBand = { ...band, yawDeg, dxPx, dzPx };
  const updated: ShelfStack = {
    ...stack,
    bands: stack.bands.map((candidate) => (candidate.bookId === bookId ? next : candidate)),
  };
  context.setStacks(
    context.stacks().map((candidate) => (candidate.stackId === updated.stackId ? updated : candidate)),
  );
  return { ...next };
}

/** Lift one band out; a pile of one is dissolved. */
export function liftStackBand(context: StackContext, bookId: number): void {
  const stack = stackOfBook(context.stacks(), bookId);
  if (!stack) throw stackError("stack_not_found", "That stack could not be found.");
  const remaining = stack.bands.filter((band) => band.bookId !== bookId);
  const rest = context.stacks().filter((candidate) => candidate.stackId !== stack.stackId);
  if (remaining.length <= 1) {
    context.setStacks(rest);
    return;
  }
  const order = remaining
    .sort((left, right) => left.position - right.position)
    .map((band, index) => ({ ...band, position: index }));
  context.setStacks([...rest, { ...stack, bands: order }]);
}

/** Keep a pile legal when one of its books is deleted. */
export function stackBeforeDelete(
  stacks: readonly ShelfStack[],
  bookId: number,
): ShelfStack[] {
  const stack = stackOfBook(stacks, bookId);
  if (!stack) return [...stacks];
  const remaining = stack.bands.filter((band) => band.bookId !== bookId);
  const rest = stacks.filter((candidate) => candidate.stackId !== stack.stackId);
  if (remaining.length <= 1) return rest;
  const order = remaining
    .sort((left, right) => left.position - right.position)
    .map((band, index) => ({ ...band, position: index }));
  return [...rest, { ...stack, stackId: order[0].bookId, bands: order }];
}
