/**
 * Arithmetic shelf window.
 *
 * Every shelf has the same outer height, so the visible range can be derived
 * from scroll position without measuring the wall. The renderer keeps one
 * overscan shelf on each side and reuses a small slot pool; placeholders
 * reserve the exact height of every shelf outside that range.
 */
export const SHELF_UNIT_PX = 358;

/** Shelves at or below this count stay mounted: no window to manage. */
export const EAGER_SHELF_LIMIT = 12;

/**
 * The width a new shelf gets when the reader does not pick a number. Both
 * entry points — the wall's + button and Settings' numeric form — start from
 * this, so a shelf added either way is the same shape.
 *
 * 352 is the phone's drawn board (390 viewport, the case's 19 px frame each
 * side). The wall measures its own board for the + button, so a wider window
 * creates a wider shelf; this is the fallback for Settings, which has no case
 * to measure, and for a layout that has not run yet.
 *
 * The prototype's 640 was a scene-space number and never fit the drawn case.
 */
export const NEW_SHELF_WIDTH_PX = 352;

/** How wide the board is drawn, in css px, or the phone default. */
export function measuredBoardWidthPx(): number {
  if (typeof document === "undefined") return NEW_SHELF_WIDTH_PX;
  const strip = document.querySelector<HTMLElement>(".v4-cavity .spines");
  const width = strip?.clientWidth ?? 0;
  return width > 0 ? width : NEW_SHELF_WIDTH_PX;
}

/**
 * Bring the wall's last case into view after Add shelf appends it. The new
 * case mounts a beat later (and, past the eager limit, only once the scroll
 * window reaches it), so jump to the foot of the wall first and retry the
 * reveal until the last case is on screen.
 */
export function revealLastShelf(): void {
  if (typeof window === "undefined") return;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const reveal = (attempt: number) => {
    window.scrollTo({ top: document.documentElement.scrollHeight, behavior: "auto" });
    window.setTimeout(() => {
      const sections = document.querySelectorAll("section[data-shelf-id]");
      const last = sections[sections.length - 1];
      if (last) {
        last.scrollIntoView({ block: "center", behavior: reduced ? "auto" : "smooth" });
      } else if (attempt < 12) {
        reveal(attempt + 1);
      }
    }, 60);
  };
  reveal(0);
}

/**
 * One case of lead on each side, as the wall design asks for. The engine's
 * `content-visibility` handles the cases that are just outside the window.
 */
const OVERSCAN = 1;

/** Recyclable slots 0..8, plus slot 9 reserved for a pinned drag source. */
const POOL_SLOTS = 9;
const PINNED_SLOT = 9;

export interface ShelfRange {
  /** Inclusive. */
  start: number;
  /** Exclusive. */
  end: number;
}

export interface MountedShelf {
  index: number;
  slot: number;
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

export function computeShelfRange(
  total: number,
  scrollY: number,
  viewportHeight: number,
  windowTop: number,
  unit = SHELF_UNIT_PX,
): ShelfRange {
  if (total <= EAGER_SHELF_LIMIT) return { start: 0, end: total };
  const local = scrollY - windowTop;
  const first = Math.floor(Math.max(0, local) / unit);
  const visibleEnd = Math.ceil((Math.max(0, local) + viewportHeight) / unit);
  return {
    start: clamp(first - OVERSCAN, 0, Math.max(0, total - 1)),
    end: clamp(visibleEnd + OVERSCAN, 0, total),
  };
}

/**
 * Slots are stable across scroll steps: shelf `index` always lands in the same
 * slot, so a one-shelf move only mounts the entering shelf and unmounts the
 * leaving one. The window is smaller than the pool, so slots cannot collide.
 */
export function mountedShelves(
  total: number,
  range: ShelfRange,
  pinnedIndex: number | null,
): MountedShelf[] {
  if (total <= EAGER_SHELF_LIMIT) {
    return Array.from({ length: total }, (_, index) => ({
      index,
      slot: index,
    }));
  }
  const mounted: MountedShelf[] = [];
  for (let index = range.start; index < range.end; index += 1) {
    mounted.push({ index, slot: index % POOL_SLOTS });
  }
  if (
    pinnedIndex !== null &&
    pinnedIndex >= 0 &&
    pinnedIndex < total &&
    (pinnedIndex < range.start || pinnedIndex >= range.end)
  ) {
    mounted.push({ index: pinnedIndex, slot: PINNED_SLOT });
  }
  return mounted;
}

/**
 * Contiguous unmounted ranges, used for exact-height placeholders. A pinned
 * source shelf can sit above one of these; the placeholder keeps its full
 * height so a drag never changes the wall's layout shape.
 */
export function placeholderRanges(total: number, range: ShelfRange): ShelfRange[] {
  if (total <= EAGER_SHELF_LIMIT) return [];
  const gaps: ShelfRange[] = [];
  if (range.start > 0) gaps.push({ start: 0, end: range.start });
  if (range.end < total) gaps.push({ start: range.end, end: total });
  return gaps;
}
