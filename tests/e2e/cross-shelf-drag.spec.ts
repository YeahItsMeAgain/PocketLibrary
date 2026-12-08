import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { shelf as mockShelf } from "./shelf-helpers";

function mockBook(
  id: number,
  title: string,
  shelfId: number,
  slotIndex: number,
): Book {
  return {
    id,
    contentHash: `hash-${id}`,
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
    shelfId,
    slotIndex,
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

function spine(page: Page, title: string) {
  return page.locator(`[data-testid="spine"]`, { hasText: title }).first();
}

async function shelfSpines(page: Page, shelfId: number) {
  return page
    .locator(`section[data-shelf-id="${shelfId}"]`)
    .getByTestId("spine")
    .allTextContents();
}

/** Touch input through CDP, so pointer events carry pointerType "touch". */
async function touchInput(page: Page) {
  const client = await page.context().newCDPSession(page);
  return (type: "touchStart" | "touchMove" | "touchEnd", point?: {
    x: number;
    y: number;
  }) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
}

const twoShelves: MockConfig = {
  state: "ready",
  folderName: "PocketLibrary",
  shelves: [mockShelf(1, 0), mockShelf(2, 1)],
  books: [
    mockBook(1, "Alpha", 1, 0),
    mockBook(2, "Beta", 1, 1),
    mockBook(3, "Gamma", 2, 0),
    mockBook(4, "Delta", 2, 1),
  ],
};

test("a direct touch drag onto the next shelf lands the book", async ({
  page,
}) => {
  await seed(page, twoShelves);
  await expect(page.getByTestId("spine")).toHaveCount(4);

  const alphaBox = await spine(page, "Alpha").boundingBox();
  const secondShelf = page.locator('section[data-shelf-id="2"]');
  const secondBox = await secondShelf.boundingBox();
  expect(alphaBox).not.toBeNull();
  expect(secondBox).not.toBeNull();
  if (!alphaBox || !secondBox) return;

  const start = {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  };
  // Stay above the bottom edge zone so this is a plain drop, not auto-scroll.
  const target = { x: secondBox.x + secondBox.width / 2, y: secondBox.y + 80 };
  const touch = await touchInput(page);

  await touch("touchStart", start);
  // A direct sideways nudge lifts the book; there is no hold gesture now.
  await touch("touchMove", { x: start.x + 10, y: start.y });
  await page.waitForTimeout(20);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);

  // Straight down onto the shelf below. No circling over the destination.
  const midpoint = { x: start.x, y: (start.y + target.y) / 2 };
  await touch("touchMove", midpoint);
  await page.waitForTimeout(20);
  await touch("touchMove", target);
  await page.waitForTimeout(20);
  await touch("touchEnd");

  await expect(secondShelf.getByTestId("spine")).toHaveCount(3);
  expect(await shelfSpines(page, 2)).toContain("Alpha");
  expect(await shelfSpines(page, 1)).toEqual(["Beta"]);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("a touch swipe that starts on a spine still scrolls the wall", async ({
  page,
}) => {
  await seed(page, twoShelves);
  await expect(page.getByTestId("spine")).toHaveCount(4);

  const alphaBox = await spine(page, "Alpha").boundingBox();
  expect(alphaBox).not.toBeNull();
  if (!alphaBox) return;
  const touch = await touchInput(page);
  const start = {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  };

  await touch("touchStart", start);
  // Move before the long-press timer, as a scroll gesture would.
  for (let step = 1; step <= 6; step += 1) {
    await page.waitForTimeout(20);
    await touch("touchMove", { x: start.x, y: start.y - step * 40 });
  }
  await touch("touchEnd");

  await expect
    .poll(() => page.evaluate(() => window.scrollY), {
      message: "swiping from a spine scrolls the wall, it does not lift a book",
      timeout: 2000,
    })
    .toBeGreaterThan(0);
  expect(await shelfSpines(page, 1)).toEqual(["Alpha", "Beta"]);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(0);
});
