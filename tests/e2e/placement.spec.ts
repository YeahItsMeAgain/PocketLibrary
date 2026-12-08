import { expect, test } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";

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

async function seed(page: Parameters<typeof test>[0]["page"], config: MockConfig) {
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
  }, config);
  await page.goto("/");
}

test("the wall has no shelf controls, and Settings can add a shelf", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    books: [mockBook(1, "A Volume", 1, 0)],
  });

  // The wall itself stays a shelf: adding one is a Settings action, never a
  // button riding on the furniture.
  const forbidden = /rename|reorder|delete shelf|remove shelf|manage shelf/i;
  await expect(
    page.getByTestId("library-wall").getByRole("button", { name: forbidden }),
  ).toHaveCount(0);

  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Settings" })
    .click();

  await expect(page.getByTestId("settings-view")).toBeVisible();
  // The reader sees each shelf's room and can append one at the end.
  await expect(page.getByTestId("shelf-room-list")).toBeVisible();
  await expect(page.getByTestId("shelf-room-0")).toContainText("px free");
  await expect(page.getByTestId("add-shelf")).toBeVisible();
  await expect(
    page.getByTestId("settings-view").getByRole("button", { name: forbidden }),
  ).toHaveCount(0);
});

test("Settings appends a shelf at the end of the wall", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    books: [mockBook(1, "A Volume", 1, 0)],
  });

  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Settings" })
    .click();
  await expect(page.getByTestId("shelf-room-0")).toBeVisible();

  await page.getByTestId("new-shelf-width").fill("500");
  await page.getByTestId("add-shelf").click();

  // The new shelf appears in the list, empty and with all its room free.
  await expect(page.getByTestId("shelf-room-1")).toContainText("500 px free");
  await expect(page.getByTestId("shelf-room-0")).toBeVisible();
});

test("returning from the detail restores the same shelf and scroll position", async ({
  page,
}) => {
  const books = Array.from({ length: 60 }, (_, index) =>
    mockBook(
      index + 1,
      `Volume ${String(index + 1).padStart(2, "0")}`,
      Math.floor(index / 12) + 1,
      index % 12,
    ),
  );

  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    books,
  });

  const lastSpine = page.getByTestId("spine").last();
  await lastSpine.scrollIntoViewIfNeeded();
  const shelf = lastSpine.locator("xpath=ancestor::section[1]");
  // Shelf ids stay internal and stable; the visible label no longer prints an
  // ordinal, so two cases can share the same accessible name.
  const shelfId = await shelf.getAttribute("data-shelf-id");
  expect(shelfId).not.toBeNull();
  const scrollBefore = await page.evaluate(() => window.scrollY);
  expect(scrollBefore).toBeGreaterThan(0);

  await lastSpine.click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await page.getByTestId("detail-back").click();

  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  expect(await page.evaluate(() => window.scrollY)).toBe(scrollBefore);
  const restoredShelf = page.locator(`section[data-shelf-id="${shelfId}"]`);
  await expect(restoredShelf).toBeVisible();
  await expect(restoredShelf.getByTestId("spine")).toHaveCount(12);
});
