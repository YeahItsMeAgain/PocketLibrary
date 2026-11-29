import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";

function mockBook(id: number, title: string, contentHash: string): Book {
  return {
    id,
    contentHash,
    format: "epub",
    title,
    authors: [],
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: null,
    identifier: null,
    pageCount: null,
    addedAt: 1_700_000_000,
    shelfId: 1,
    slotIndex: id - 1,
    readingStatus: "unread",
    labels: [],
  };
}

async function seed(page: Page, config: MockConfig) {
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, config);
  await page.goto("/");
}

type Point = { x: number; y: number };

/** The horizontal span of a convex polygon at one height, or null. */
function spanAt(polygon: Point[], y: number): [number, number] | null {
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
function minGap(left: Point[], right: Point[]): number {
  const top = Math.max(
    Math.min(...left.map((p) => p.y)),
    Math.min(...right.map((p) => p.y)),
  );
  const bottom = Math.min(
    Math.max(...left.map((p) => p.y)),
    Math.max(...right.map((p) => p.y)),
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

async function quads(page: Page): Promise<Point[][]> {
  return page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("[data-testid='spine']")].map(
      (element) => {
        const style = getComputedStyle(element);
        const savedTransform = element.style.transform;
        const savedTransition = element.style.transition;
        // A cleared transform would animate; suspend the transition so the
        // measured box is the untransformed layout box.
        element.style.transition = "none";
        element.style.transform = "none";
        const box = element.getBoundingClientRect();
        element.style.transform = savedTransform;
        element.style.transition = savedTransition;

        const raw = style.transform.trim();
        const nums =
          raw === "none" || !raw.includes("(")
            ? [1, 0, 0, 1, 0, 0]
            : raw.slice(raw.indexOf("(") + 1, -1).split(",").map(Number);
        const [a, b, c, d] = nums;
        const [ox, oy] = style.transformOrigin.split(/\s+/).map(parseFloat);
        return [
          [0, 0],
          [box.width, 0],
          [box.width, box.height],
          [0, box.height],
        ].map(([x, y]) => ({
          x: box.left + ox + a * (x - ox) + c * (y - oy),
          y: box.top + oy + b * (x - ox) + d * (y - oy),
        }));
      },
    ),
  );
}

test("spines stay upright and flush: no crossing and no wedge gaps", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, capacity: 12 }],
    books: [
      // Hashes that used to receive a −2.2° and a +1.3° lean. They must pack
      // exactly like every other spine now.
      mockBook(1, "Rock Paper Scissors", "lean-8"),
      mockBook(2, "Ready Player One", "lean-15"),
      mockBook(3, "The Collector", "lean-17"),
      mockBook(4, "Killing Kate", "lean-18"),
      mockBook(5, "The Lamplighter's Test", "lean-19"),
    ],
  });
  await page.getByTestId("spine").first().waitFor();

  const corners = await quads(page);
  expect(corners.length).toBe(5);
  for (let index = 0; index < corners.length - 1; index += 1) {
    const gap = minGap(corners[index], corners[index + 1]);
    // No spine paints over its neighbour...
    expect(gap).toBeGreaterThanOrEqual(0.9);
    // ...and no spine opens a wedge under its foot: the layout keeps the
    // board's 1px spine gap, never more.
    expect(gap).toBeLessThanOrEqual(1.6);
  }
});

test("every spine sits upright on the board with no reserved lean room", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, capacity: 12 }],
    books: [
      mockBook(1, "Rock Paper Scissors", "lean-8"),
      mockBook(2, "Ready Player One", "lean-15"),
    ],
  });
  await page.getByTestId("spine").first().waitFor();

  const measured = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("[data-testid='spine']")].map(
      (element) => {
        const style = getComputedStyle(element);
        const rect = element.getBoundingClientRect();
        const board = element
          .closest(".v4-books")
          ?.getBoundingClientRect();
        return {
          lean: style.getPropertyValue("--lean").trim(),
          marginLeft: style.marginLeft,
          marginRight: style.marginRight,
          // The foot rests on the shelf floor (the bottom of the book list).
          footOnBoard:
            board === null ||
            board === undefined ||
            Math.abs(rect.bottom - board.bottom) < 1.5,
        };
      },
    ),
  );

  expect(measured.length).toBe(2);
  for (const spine of measured) {
    expect(spine.lean).toBe("0deg");
    expect(parseFloat(spine.marginLeft)).toBe(0);
    expect(parseFloat(spine.marginRight)).toBe(0);
    expect(spine.footOnBoard).toBe(true);
  }
});
