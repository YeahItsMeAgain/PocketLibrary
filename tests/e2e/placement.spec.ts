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

test("Add shelf lives in Edit mode, entered from the global pill", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    books: [mockBook(1, "A Volume", 1, 0)],
  });

  // Outside Edit the wall is just a shelf: no add control rides on the wall.
  await expect(page.getByTestId("add-shelf")).toHaveCount(0);
  await expect(page.getByTestId("new-shelf-width")).toHaveCount(0);

  // One global pill at the bottom of the wall: a pencil glyph and the word
  // Edit, with the mode's name for assistive tech. There is no per-case
  // plate on any board.
  const plate = page.getByTestId("shelf-edit");
  await expect(plate).toHaveCount(1);
  await expect(plate).toHaveAttribute("aria-label", "Edit shelves");
  await expect(plate).toHaveAttribute("aria-pressed", "false");
  await expect(plate.locator("svg")).toHaveCount(1);
  await expect(plate).toContainText("Edit");

  await plate.tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  // The pill is the dock's idle state: the bar replaces it, never both.
  await expect(page.getByTestId("shelf-edit")).toHaveCount(0);
  // The add control is the in-flow button below the last case, never a
  // dock button: the strip holds only Decorate and Done.
  await expect(page.getByTestId("add-shelf")).toBeVisible();
  await expect(page.getByTestId("new-shelf-width")).toHaveCount(0);
  await expect(
    page.getByTestId("edit-shelf-strip").getByTestId("add-shelf"),
  ).toHaveCount(0);

  await page.getByTestId("edit-shelf-done").tap();
  await expect(page.getByTestId("shelf-edit")).toBeVisible();
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Settings" })
    .click();
  await expect(page.getByTestId("settings-view")).toBeVisible();

  // Settings no longer owns shelf structure: no width form, no shelf list.
  await expect(page.getByTestId("add-shelf")).toHaveCount(0);
  await expect(page.getByTestId("new-shelf-width")).toHaveCount(0);
  await expect(page.getByTestId("shelf-room-list")).toHaveCount(0);
});

test("Edit appends a shelf at the measured board width", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    books: [mockBook(1, "A Volume", 1, 0)],
  });

  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();

  // No px field: the plain button adds at the width the board is drawn at
  // right now, measured at tap time.
  await expect(page.getByTestId("new-shelf-width")).toHaveCount(0);
  await expect(page.getByTestId("add-shelf")).toBeEnabled();
  const plus = page.getByTestId("add-shelf");
  await plus.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    const strip = document.querySelector('[data-testid="edit-shelf-strip"]');
    const stripBottom = strip?.getBoundingClientRect().bottom ?? 0;
    const target = Math.min(window.innerHeight - 30, stripBottom + 30);
    window.scrollTo({
      top: window.scrollY + rect.top + rect.height / 2 - target,
      behavior: "instant",
    });
  });
  await page.waitForTimeout(150);
  await plus.tap({ force: true });

  // The wall reloads under the open bar: the new case is appended, empty, and
  // the button stays available for another add.
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "2",
  );
  // One receipt for the add: the Undo toast, never a repeating notice.
  await expect(page.getByTestId("undo-toast")).toBeVisible();
  await expect(page.getByTestId("undo-toast")).toHaveAttribute(
    "aria-label",
    "Undo Added a shelf",
  );
  await expect(page.getByTestId("library-notice")).toHaveCount(0);
  await expect(page.getByTestId("decorate-notice")).toHaveCount(0);
  await expect(
    page.locator('section[data-shelf-id="2"]').getByTestId("spine"),
  ).toHaveCount(0);
  await expect(page.getByTestId("add-shelf")).toBeVisible();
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
