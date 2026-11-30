import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig, Shelf } from "../../src/platform";

function mockShelf(id: number, ordinal: number, capacity: number): Shelf {
  return { id, ordinal, capacity };
}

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

/** The binding values the shelf actually paints from. */
async function binding(page: Page, title: string) {
  return spine(page, title).evaluate((element) => {
    const style = getComputedStyle(element as HTMLElement);
    return {
      slot: (element as HTMLElement).dataset.slot ?? null,
      width: style.getPropertyValue("--w").trim(),
      height: style.getPropertyValue("--h").trim(),
      lean: style.getPropertyValue("--lean").trim(),
      wear: style.getPropertyValue("--wear").trim(),
      fade: style.getPropertyValue("--fade").trim(),
      font: style.getPropertyValue("--fs").trim(),
      board: style.getPropertyValue("--c1").trim(),
      boardTail: style.getPropertyValue("--c2").trim(),
    };
  });
}

async function longPress(page: Page, target: ReturnType<typeof spine>) {
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) throw new Error("spine has no box");
  const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  await page.waitForTimeout(460);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);
  return start;
}

test("moving a book changes its slot but not its binding", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 6)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
    ],
  });

  const before = await binding(page, "Alpha");
  expect(before.slot).toBe("0");

  const start = await longPress(page, spine(page, "Alpha"));
  const gammaBox = await spine(page, "Gamma").boundingBox();
  expect(gammaBox).not.toBeNull();
  if (!gammaBox) return;
  await page.mouse.move(start.x, gammaBox.y + gammaBox.height / 2, {
    steps: 6,
  });
  await page.mouse.move(
    gammaBox.x + gammaBox.width + 4,
    gammaBox.y + gammaBox.height / 2,
    { steps: 4 },
  );
  await page.mouse.up();

  await expect(page.getByTestId("spine").nth(2)).toHaveText("Alpha");
  const after = await binding(page, "Alpha");
  expect(after.slot).toBe("2");
  // The book moved, but it is still the same physical volume. The lean is a
  // property of the row it now sits in, so it is allowed to change.
  expect(after.lean).toMatch(/^-?\d+(\.\d+)?deg$/);
  expect({ ...after, slot: "0", lean: before.lean }).toEqual(before);
});
