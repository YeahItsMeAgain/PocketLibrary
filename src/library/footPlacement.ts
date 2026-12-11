/**
 * Foot placement: how far a book's foot may slide along the board without
 * ordering, squeezing or overlapping anything.
 *
 * This is pose, never placement: the row keeps its order and every spine keeps
 * its declared width. The only thing that moves is the book's own paint.
 *
 * The shipped row's seam is the hand-placed one (`SPINE_GAP_PX` in
 * `src/library/shelfRoom.ts`, 11 px at the phone viewport, the prototype's
 * Flush preset converted), so a middle book has about half a spine of
 * spendable travel per side. The clamp reports what is really there and
 * refuses the rest with the numbers, so the reader is told to move a book or
 * widen a gap instead of being quietly squeezed.
 */

/**
 * The closest two painted boxes may come: the same one px floor the row's own
 * seam never falls to (`.v4-books` draws 11 px), so a nudge may never paint
 * across a neighbour. (The lean tests assert a 0.9 px floor; keeping a full
 * pixel here leaves room for the browser's subpixel placement.)
 */
export const FOOT_SEPARATION = 1;

/** A book's painted span on the board, in scene px. */
export interface PaintedSpan {
  left: number;
  right: number;
}

/** The books either side of the one being placed. */
export interface FootNeighbours {
  left?: PaintedSpan;
  right?: PaintedSpan;
}

/** The inner edges of the strip the books stand on. */
export interface FootShelf {
  left: number;
  right: number;
}

/** One book as the clamp sees it. */
export interface FootBook {
  /** Its painted span with no foot offset applied. */
  span: PaintedSpan;
  /**
   * A leaning book has already spent its seam on the lean's foot-out, so the
   * two poses never stack: the foot offset applies to an upright book only.
   */
  leaning: boolean;
}

export interface FootClamp {
  /** The offset that was actually granted, rounded to 0.1 px. */
  offset: number;
  /** The most it may move left (<= 0). */
  lo: number;
  /** The most it may move right (>= 0). */
  hi: number;
  /** A sentence with the numbers when the request did not fit, else null. */
  refusal: string | null;
}

/** One book in the row as the row-wide settle sees it. */
export interface FootSlot extends PaintedSpan {
  id: number;
  /** A leaning book cannot be nudged: the lean has spent the seam. */
  leaning: boolean;
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}

/**
 * Floor a value toward zero at 0.1 px. Truncating (never rounding outwards)
 * means a granted or settled offset can only move a book *toward* upright, so
 * a row that was legal before trimming is still legal after it. The epsilon
 * keeps a value that is already on a tenth (0.6, 1.1) from losing one to float
 * noise.
 */
function trim(value: number): number {
  const magnitude = Math.floor(Math.abs(value) * 10 + 1e-6) / 10;
  return value < 0 ? -magnitude : magnitude;
}

/**
 * Clamp a requested foot offset into the seam this book actually has.
 *
 * The seam is bounded by the painted box of each immediate neighbour (a
 * rotated neighbour's bounding box, so a lean's head is respected) and by the
 * strip's own edges. Zero is always legal: a book that already overlaps is
 * left where it is rather than pushed further.
 */
export function clampFootOffset(
  book: FootBook,
  neighbours: FootNeighbours,
  shelf: FootShelf,
  requested: number,
): FootClamp {
  const { left, right } = book.span;
  if (book.leaning) {
    return {
      offset: 0,
      lo: 0,
      hi: 0,
      refusal: "This book is leaning, so its foot has already spent its seam.",
    };
  }

  // Negative offsets move left, so the left bound is the larger of the shelf
  // edge and the room past the left neighbour. Both bounds round the same way
  // as the offset, so a granted offset is always inside the seam it reports.
  const lo = trim(
    Math.min(
      0,
      Math.max(
        shelf.left - left,
        neighbours.left
          ? neighbours.left.right + FOOT_SEPARATION - left
          : Number.NEGATIVE_INFINITY,
      ),
    ),
  );
  const hi = trim(
    Math.max(
      0,
      Math.min(
        shelf.right - right,
        neighbours.right
          ? neighbours.right.left - FOOT_SEPARATION - right
          : Number.POSITIVE_INFINITY,
      ),
    ),
  );

  const offset = trim(Math.min(hi, Math.max(lo, trim(requested))));
  if (offset === trim(requested)) {
    return { offset, lo, hi, refusal: null };
  }

  const rightward = requested > hi;
  const free = rightward ? hi : Math.abs(lo);
  const need = Math.abs(trim(requested) - offset);
  return {
    offset,
    lo,
    hi,
    refusal:
      `Need ${round(need)} px; this book has ${trim(free)} px of seam ` +
      "on that side. Move a book or widen a gap.",
  };
}

/**
 * Make a whole row's requested offsets legal at once.
 *
 * A stored offset is not re-clamped book by book: two neighbours can each be
 * legal alone and still collide once both move toward each other. The rule is
 * the per-book-lean prototype's row-wide clamp: scale every request by one
 * common factor until the row is legal. A book therefore keeps the direction
 * and relative size of its pose, and nothing is ever pushed past what the
 * reader left — the row only shrinks toward upright, never grows.
 *
 * Leaning books stay at 0: the lean has already spent that book's seam.
 */
export function settleFootOffsets(
  slots: readonly FootSlot[],
  shelf: FootShelf,
  requested: ReadonlyMap<number, number>,
): Map<number, number> {
  const settled = new Map<number, number>();
  if (slots.length === 0) return settled;

  const wants = slots.map((slot) =>
    slot.leaning ? 0 : (requested.get(slot.id) ?? 0),
  );

  const legal = (scale: number): boolean =>
    slots.every((slot, index) => {
      const offset = wants[index] * scale;
      if (slot.left + offset < shelf.left - 0.001) return false;
      if (slot.right + offset > shelf.right + 0.001) return false;
      const next = slots[index + 1];
      if (!next) return true;
      return (
        next.left + wants[index + 1] * scale - (slot.right + offset) >=
        FOOT_SEPARATION - 0.001
      );
    });

  // The upright row always fits (the shelf would shrink the spines instead),
  // so zero is a feasible floor and the search always finds a scale.
  let scale = 1;
  if (!legal(1)) {
    let low = 0;
    let high = 1;
    for (let step = 0; step < 24; step += 1) {
      const mid = (low + high) / 2;
      if (legal(mid)) low = mid;
      else high = mid;
    }
    scale = low;
  }

  slots.forEach((slot, index) => {
    settled.set(slot.id, trim(wants[index] * scale));
  });
  return settled;
}
