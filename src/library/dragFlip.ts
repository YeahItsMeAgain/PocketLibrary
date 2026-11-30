/**
 * The drag's FLIP: capture where every spine is painted before a preview
 * reorders the row, then animate each one from that position and lean to the
 * new one. A CSS transition re-triggers on every preview and reads as a shake,
 * while replacing the transform would straighten a leaning book mid-slide.
 */

/** One spine's painted layout position and lean before a row changes. */
export interface SpineSnapshot {
  left: number;
  top: number;
  lean: string;
}

/** The lean the shelf planner wrote, or upright before the first plan. */
export function spineLean(element: HTMLElement): string {
  return (
    getComputedStyle(element).getPropertyValue("--lean").trim() || "0deg"
  );
}

/** Are two lean strings the same angle? */
function sameLean(left: string, right: string): boolean {
  return Math.abs(parseFloat(left) - parseFloat(right)) < 0.01;
}

/** Where a spine's untransformed layout box sits in the viewport. */
export function layoutPosition(
  element: HTMLElement,
): { left: number; top: number } | null {
  // offsetLeft/offsetTop are layout values, so a lean or a running slide never
  // skews them the way the rotated (or animated) bounding rect would.
  const parent = element.offsetParent as HTMLElement | null;
  if (!parent) return null;
  const box = parent.getBoundingClientRect();
  return {
    left: box.left + element.offsetLeft,
    top: box.top + element.offsetTop,
  };
}

/**
 * The position a spine is actually painted at. A running FLIP owns the
 * transform, so its translation and rotation are the reader's current view;
 * the layout offset alone would be the slide's destination.
 */
function paintedPosition(
  element: HTMLElement,
  layout: { left: number; top: number },
): { left: number; top: number; lean: string } {
  const raw = getComputedStyle(element).transform;
  if (raw === "none") {
    return { ...layout, lean: spineLean(element) };
  }
  const matrix = new DOMMatrixReadOnly(raw);
  const degrees = (Math.atan2(matrix.b, matrix.a) * 180) / Math.PI;
  return {
    left: layout.left + matrix.e,
    top: layout.top + matrix.f,
    lean: `${degrees}deg`,
  };
}

/**
 * Snapshot every spine in the given shelves. When a FLIP is still running, the
 * snapshot starts from the painted position, not the slide's destination: a
 * second preview can land inside the 200ms slide, and starting from the
 * destination would make the row jump.
 */
export function captureSpineState(
  wall: HTMLElement | null,
  shelfIds: Set<number>,
  animations: WeakMap<HTMLElement, Animation>,
): Map<number, SpineSnapshot> {
  const snapshots = new Map<number, SpineSnapshot>();
  wall
    ?.querySelectorAll<HTMLElement>("section[data-shelf-id]")
    .forEach((section) => {
      if (!shelfIds.has(Number(section.dataset.shelfId))) return;
      section
        .querySelectorAll<HTMLElement>(".spines > .spine")
        .forEach((element) => {
          const position = layoutPosition(element);
          if (!position) return;
          const animation = animations.get(element);
          const painting =
            animation &&
            animation.playState !== "finished" &&
            animation.playState !== "idle";
          const painted = painting
            ? paintedPosition(element, position)
            : { ...position, lean: spineLean(element) };
          snapshots.set(Number(element.dataset.bookId), painted);
        });
    });
  return snapshots;
}

interface FlipMove {
  element: HTMLElement;
  dx: number;
  dy: number;
  fromLean: string;
  toLean: string;
}

/**
 * Apply one FLIP from the captured snapshots to the row as it now renders.
 * Reduced motion still gets the new plan (the shelf writes it directly); only
 * the slide is skipped.
 */
export function playFlip(
  before: Map<number, SpineSnapshot> | null,
  wall: HTMLElement | null,
  animations: WeakMap<HTMLElement, Animation>,
  reducedMotion: boolean,
): void {
  if (!before) return;
  const moves: FlipMove[] = [];
  before.forEach((start, bookId) => {
    const element = wall?.querySelector<HTMLElement>(
      `.spines > .spine[data-book-id="${bookId}"]`,
    );
    if (!element || element.classList.contains("is-dragging-source")) return;
    const end = layoutPosition(element);
    if (!end) return;
    const dx = start.left - end.left;
    const dy = start.top - end.top;
    const toLean = spineLean(element);
    if (
      Math.abs(dx) < 0.5 &&
      Math.abs(dy) < 0.5 &&
      sameLean(start.lean, toLean)
    ) {
      return;
    }
    moves.push({ element, dx, dy, fromLean: start.lean, toLean });
  });
  if (moves.length === 0) return;

  if (reducedMotion) {
    for (const move of moves) {
      animations.get(move.element)?.cancel();
      animations.delete(move.element);
    }
    return;
  }

  for (const move of moves) {
    // A preview can land while the previous slide is still running. Drop it
    // rather than compounding transforms; the new animation starts from the
    // row's freshly captured painted position.
    animations.get(move.element)?.cancel();
    const animation = move.element.animate(
      [
        {
          transform: `translate(${move.dx}px, ${move.dy}px) rotate(${move.fromLean})`,
        },
        { transform: `translate(0px, 0px) rotate(${move.toLean})` },
      ],
      { duration: 200, easing: "cubic-bezier(.16, 1, .3, 1)" },
    );
    animations.set(move.element, animation);
    animation.onfinish = () => {
      if (animations.get(move.element) === animation) {
        animations.delete(move.element);
      }
    };
  }
}
