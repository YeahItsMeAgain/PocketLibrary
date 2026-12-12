/**
 * Painted-cover geometry shared by the stack/decorate specs: the top
 * book's cover mid-depth line in page coordinates, and a shelf object's
 * painted bottom corners through its own transform. Lets a spec assert
 * "the base stands on the cover" against the painted polygon itself,
 * never against the seat scalar the code under test also uses.
 */
import type { Page } from "@playwright/test";

export interface PagePoint {
  x: number;
  y: number;
}

/**
 * The top book's cover mid-depth line in page coordinates: the line joining
 * the midpoints of the top face's two short edges, read from the painted
 * polygon itself (the face whose centroid sits highest on the top band).
 * An object standing mid-cover has its whole base on this line.
 */
export async function coverMidLine(page: Page): Promise<[PagePoint, PagePoint]> {
  return page.evaluate(() => {
    const band = document.querySelector<SVGGElement>(
      '[data-testid="stack-band"][data-position="2"]',
    );
    const svg = band?.closest("svg");
    if (!band || !svg) throw new Error("no top band svg");
    const group = band.closest("g");
    const translate = /translate\((-?[\d.]+)[ ,](-?[\d.]+)\)/.exec(
      group?.getAttribute("transform") ?? "",
    );
    const tx = Number(translate?.[1] ?? 0);
    const ty = Number(translate?.[2] ?? 0);
    const viewBox = (svg.getAttribute("viewBox") ?? "0 0 1 1").split(/\s+/).map(Number);
    const rect = svg.getBoundingClientRect();
    const toPage = (x: number, y: number): PagePoint => ({
      x: rect.x + ((x + tx - (viewBox[0] ?? 0)) / (viewBox[2] ?? 1)) * rect.width,
      y: rect.y + ((y + ty - (viewBox[1] ?? 0)) / (viewBox[3] ?? 1)) * rect.height,
    });
    let best: PagePoint[] | null = null;
    let bestY = Number.POSITIVE_INFINITY;
    for (const polygon of band.querySelectorAll("polygon")) {
      const points = (polygon.getAttribute("points") ?? "")
        .trim()
        .split(/\s+/)
        .map((pair) => {
          const [x, y] = pair.split(",").map(Number);
          return toPage(x ?? 0, y ?? 0);
        });
      if (points.length !== 4) continue;
      const centroidY = points.reduce((sum, point) => sum + point.y, 0) / 4;
      if (centroidY < bestY) {
        bestY = centroidY;
        best = points;
      }
    }
    if (!best) throw new Error("no quadrilateral face on the top band");
    const mid = (a: PagePoint, b: PagePoint): PagePoint => ({
      x: (a.x + b.x) / 2,
      y: (a.y + b.y) / 2,
    });
    // Top face winding is [3,7,6,2]: points 0-1 and 2-3 are the short edges.
    return [mid(best[0]!, best[1]!), mid(best[2]!, best[3]!)] as [PagePoint, PagePoint];
  });
}

/**
 * The painted bottom corners of the first shelf object, through its own
 * computed transform — the quad the reader actually sees, not the
 * untransformed layout box.
 */
export async function objectBottomCorners(
  page: Page,
  selector = '[data-testid="shelf-object"]',
): Promise<[PagePoint, PagePoint]> {
  return page.evaluate((sel) => {
    const el = document.querySelector<HTMLElement>(sel);
    if (!el) throw new Error("no shelf object");
    // The painted quad is a parallelogram with vertical sides: its bbox
    // gives the left/right x exactly, and the matrix's b/a is the bottom
    // edge's slope (dy per painted px across). Reconstruct the bottom
    // corners from those two facts — no offset integers involved.
    const rect = el.getBoundingClientRect();
    const transform = getComputedStyle(el).transform;
    const matrix = new DOMMatrix(transform === "none" ? undefined : transform);
    const slope = matrix.a === 0 ? 0 : matrix.b / matrix.a;
    const rise = slope * rect.width;
    const leftY = rect.bottom - Math.max(0, rise);
    return [
      { x: rect.x, y: leftY },
      { x: rect.x + rect.width, y: leftY + rise },
    ] as [PagePoint, PagePoint];
  }, selector);
}

export function distanceToLine(point: PagePoint, a: PagePoint, b: PagePoint): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  return Math.abs(dy * point.x - dx * point.y + b.x * a.y - b.y * a.x) / Math.hypot(dx, dy);
}
