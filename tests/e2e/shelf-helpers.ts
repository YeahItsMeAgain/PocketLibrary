import type { Shelf } from "../../src/platform";

/**
 * A shelf for a mock config, in the room model.
 *
 * A test that just needs furniture wants a board wide enough for its books,
 * not a slot count. Tests that exercise refusal use a narrow width on purpose.
 */
export function shelf(id: number, ordinal: number, widthPx = 640): Shelf {
  return { id, ordinal, widthPx };
}

/** A wall of `count` identical shelves, one per ordinal. */
export function shelves(count: number, widthPx = 640): Shelf[] {
  return Array.from({ length: count }, (_, index) =>
    shelf(index + 1, index, widthPx),
  );
}
