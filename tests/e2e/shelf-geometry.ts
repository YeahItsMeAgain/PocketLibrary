import type { Page } from "@playwright/test";

/** One spine as the shelf paints it, measured through its layout box. */
export interface SpineMeasure {
  id: number;
  width: number;
  height: number;
  declaredWidth: number;
  offsetWidth: number;
  lean: number;
  marginLeft: number;
  marginRight: number;
  originX: number;
  /** The four painted corners, in viewport px. */
  quad: Array<{ x: number; y: number }>;
}

export interface RowMeasure {
  stripWidth: number;
  stripBottom: number;
  spines: SpineMeasure[];
}

/** The horizontal span of a convex polygon at one height, or null. */
export function spanAt(
  polygon: Array<{ x: number; y: number }>,
  y: number,
): [number, number] | null {
  const xs: number[] = [];
  for (let index = 0; index < polygon.length; index += 1) {
    const a = polygon[index];
    const b = polygon[(index + 1) % polygon.length];
    if (a.y === b.y) continue;
    if ((a.y <= y && b.y >= y) || (b.y <= y && a.y >= y)) {
      xs.push(a.x + ((y - a.y) / (b.y - a.y)) * (b.x - a.x));
    }
  }
  return xs.length < 2 ? null : [Math.min(...xs), Math.max(...xs)];
}

/** Smallest horizontal gap between two quads where they share vertical space. */
export function minGap(
  left: Array<{ x: number; y: number }>,
  right: Array<{ x: number; y: number }>,
): number {
  const top = Math.max(
    Math.min(...left.map((point) => point.y)),
    Math.min(...right.map((point) => point.y)),
  );
  const bottom = Math.min(
    Math.max(...left.map((point) => point.y)),
    Math.max(...right.map((point) => point.y)),
  );
  let gap = Number.POSITIVE_INFINITY;
  for (let y = top + 0.25; y < bottom; y += 0.25) {
    const a = spanAt(left, y);
    const b = spanAt(right, y);
    if (!a || !b) continue;
    gap = Math.min(gap, b[0] - a[1]);
  }
  return gap;
}

/** Read a shelf's layout boxes, leans and rotated quads in one page pass. */
export async function measureShelf(
  page: Page,
  shelfId = 1,
): Promise<RowMeasure> {
  return page.evaluate((id) => {
    const strip = document.querySelector<HTMLElement>(
      `section[data-shelf-id="${id}"] .spines`,
    );
    if (!strip) throw new Error(`shelf ${id} strip is missing`);
    const stripBox = strip.getBoundingClientRect();
    const spines = [
      ...strip.querySelectorAll<HTMLElement>(":scope > .spine"),
    ].map((element) => {
      const style = getComputedStyle(element);
      const raw = style.transform.trim();
      const [ox, oy] = style.transformOrigin.split(/\s+/).map(parseFloat);
      const box = window.__pocketLibraryLayout!.untransformed(
        element,
        (rect) => rect,
      );
      const nums =
        raw === "none" || !raw.includes("(")
          ? [1, 0, 0, 1, 0, 0]
          : raw
              .slice(raw.indexOf("(") + 1, -1)
              .split(",")
              .map(Number);
      const [a, b, c, d] = nums;
      const quad = [
        [0, 0],
        [box.width, 0],
        [box.width, box.height],
        [0, box.height],
      ].map(([x, y]) => ({
        x: box.left + ox + a * (x - ox) + c * (y - oy),
        y: box.top + oy + b * (x - ox) + d * (y - oy),
      }));
      return {
        id: Number(element.dataset.bookId),
        width: box.width,
        height: box.height,
        declaredWidth: Number.parseFloat(
          style.getPropertyValue("--w").trim(),
        ),
        offsetWidth: element.offsetWidth,
        lean:
          raw === "none" || !raw.includes("(")
            ? 0
            : (Math.atan2(b, a) * 180) / Math.PI,
        marginLeft: Number.parseFloat(style.marginLeft) || 0,
        marginRight: Number.parseFloat(style.marginRight) || 0,
        originX: ox,
        quad,
      };
    });
    return {
      stripWidth: strip.clientWidth,
      stripBottom: stripBox.bottom,
      spines,
    };
  }, shelfId);
}

/** Every spine transforms currently animating on a shelf. */
export async function spineTransitions(page: Page, shelfId = 1) {
  return page.evaluate((id) => {
    return document
      .getAnimations()
      .map((animation) => {
        const effect = animation.effect as KeyframeEffect | null;
        const target = effect?.target;
        if (!(target instanceof HTMLElement)) return null;
        if (!target.classList.contains("spine")) return null;
        if (target.classList.contains("drag-ghost")) return null;
        if (!target.closest(`section[data-shelf-id="${id}"]`)) return null;
        return {
          kind: animation.constructor.name,
          transitionProperty:
            (animation as Animation & { transitionProperty?: string })
              .transitionProperty ?? null,
        };
      })
      .filter((entry) => entry !== null);
  }, shelfId);
}

/** Assert the invariants every posed row must hold, at any angle. */
export function assertPosedRowGeometry(row: RowMeasure) {
  for (const spine of row.spines) {
    if (spine.offsetWidth > 0) {
      // The layout box starts at the declared width; shrink mode (a row wider
      // than the shelf) is the only exception and is checked by the caller.
      if (spine.width >= spine.declaredWidth - 0.5) {
        if (spine.offsetWidth !== spine.declaredWidth) {
          throw new Error(
            `book ${spine.id}: offsetWidth ${spine.offsetWidth} != declared ${spine.declaredWidth}`,
          );
        }
      }
    }
    const lowest = Math.max(...spine.quad.map((point) => point.y));
    if (Math.abs(lowest - row.stripBottom) > 1.5) {
      throw new Error(
        `book ${spine.id}: foot at ${lowest}, board at ${row.stripBottom}`,
      );
    }
    if (lowest > row.stripBottom + 0.5) {
      throw new Error(`book ${spine.id}: a corner dips below the board`);
    }
  }
  for (let index = 1; index < row.spines.length; index += 1) {
    const gap = minGap(row.spines[index - 1].quad, row.spines[index].quad);
    if (gap < 0.9) {
      throw new Error(
        `books ${row.spines[index - 1].id} and ${row.spines[index].id} paint ${gap.toFixed(2)}px apart`,
      );
    }
  }
}
