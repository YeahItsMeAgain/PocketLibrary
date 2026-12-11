import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { installLayoutHelpers } from "./layout-helpers";

/**
 * A foot offset is a pose the reader set, so it must outlive the page.
 *
 * The drag commits once, on release, in the same gesture that writes the
 * book's state: the mock store takes that single write, and a reload paints
 * the same offset again from the stored pose. Nothing about the slot, the
 * order or the row's widths may change across the reload.
 */

function mockBook(id: number, title: string): Book {
  return {
    id,
    contentHash: "one-binding",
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

/**
 * Four identical bindings on one wide shelf: the last book has clear board to
 * its right, so a foot drag genuinely has seam to spend.
 */
const ROW: Array<[number, string]> = [
  [1, "The Collector"],
  [2, "Ready Player One"],
  [3, "Rock Paper Scissors"],
  [4, "Killing Kate"],
];

const CONFIG: MockConfig = {
  state: "ready",
  folderName: "PocketLibrary",
  shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
  books: ROW.map(([id, title]) => mockBook(id, title)),
};

async function seed(page: Page) {
  await installLayoutHelpers(page);
  await page.addInitScript((config) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = config;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, CONFIG);
  await page.goto("/");
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(150);
}

interface RowReading {
  stripBottom: number;
  books: Array<{
    id: number;
    slot: string | null;
    foot: number;
    width: number;
    declaredWidth: number;
    bottom: number;
  }>;
}

async function readRow(page: Page): Promise<RowReading> {
  return page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .spines',
    );
    if (!strip) throw new Error("shelf strip is missing");
    return {
      stripBottom: strip.getBoundingClientRect().bottom,
      books: [...strip.querySelectorAll<HTMLElement>(":scope > .spine")].map(
        (element) => ({
          id: Number(element.dataset.bookId),
          slot: element.dataset.slot ?? null,
          foot:
            Number.parseFloat(
              element.style.getPropertyValue("--foot").trim() || "0",
            ) || 0,
          width: element.offsetWidth,
          declaredWidth: Number.parseFloat(
            getComputedStyle(element).getPropertyValue("--w").trim(),
          ),
          bottom: element.getBoundingClientRect().bottom,
        }),
      ),
    };
  });
}

async function footPoint(page: Page, id: number) {
  return page.evaluate((bookId) => {
    const element = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${bookId}"]`,
    );
    if (!element) throw new Error(`book ${bookId} is missing`);
    const rect = window.__pocketLibraryLayout!.untransformed(
      element,
      (box) => box,
    );
    return { x: rect.left + rect.width / 2, y: rect.bottom - rect.height * 0.1 };
  }, id);
}

async function touchDrag(
  page: Page,
  from: { x: number; y: number },
  to: { x: number; y: number },
  steps = 8,
) {
  const client = await page.context().newCDPSession(page);
  const send = (
    type: "touchStart" | "touchMove" | "touchEnd",
    point?: { x: number; y: number },
  ) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
  await send("touchStart", from);
  await page.waitForTimeout(30);
  for (let step = 1; step <= steps; step += 1) {
    await send("touchMove", {
      x: from.x + ((to.x - from.x) * step) / steps,
      y: from.y + ((to.y - from.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  await send("touchEnd");
}

test("a placed foot survives a page reload", async ({ page }) => {
  await seed(page);
  const point = await footPoint(page, 4);
  await touchDrag(page, point, { x: point.x + 60, y: point.y });
  await page.waitForTimeout(150);

  const placed = await readRow(page);
  const offset = placed.books.find((entry) => entry.id === 4)?.foot ?? 0;
  expect(offset, "the drag placed a foot").toBeGreaterThan(0);

  await page.reload();
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(200);

  const reloaded = await readRow(page);
  const book = reloaded.books.find((entry) => entry.id === 4);
  expect(book, "book 4 is on the shelf after reload").toBeTruthy();
  expect(book?.foot, "the stored offset is painted again").toBe(offset);
  // The pose is not placement: the slot, widths and foot line are unchanged.
  expect(book?.slot).toBe("3");
  for (const entry of reloaded.books) {
    expect(entry.width, `book ${entry.id} keeps its width`).toBe(
      entry.declaredWidth,
    );
    expect(
      Math.abs(entry.bottom - reloaded.stripBottom),
      `book ${entry.id} keeps its foot on the board`,
    ).toBeLessThanOrEqual(1.5);
  }
});

test("the stored pose is the same offset, not a rounded copy", async ({
  page,
}) => {
  await seed(page);
  const point = await footPoint(page, 4);
  await touchDrag(page, point, { x: point.x + 60, y: point.y });
  await page.waitForTimeout(150);

  const painted = (await readRow(page)).books.find((entry) => entry.id === 4)
    ?.foot;
  expect(painted).toBeGreaterThan(0);

  // The mock publishes its stored poses for exactly this kind of check, the
  // same way it publishes stored leans. What the store holds must be what the
  // shelf painted — one write per gesture, no per-frame traffic.
  const stored = await page.evaluate(
    () =>
      (
        window as unknown as {
          __POCKETLIBRARY_FOOT_OFFSETS__?: Record<number, number>;
        }
      ).__POCKETLIBRARY_FOOT_OFFSETS__?.[4],
  );
  expect(stored).toBe(painted);
});
