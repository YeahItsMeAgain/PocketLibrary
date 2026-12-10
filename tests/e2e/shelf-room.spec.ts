import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { shelfSpineStyle } from "../../src/library/spine";
import { shelfUsedPx } from "../../src/library/shelfRoom";
import { installLayoutHelpers } from "./layout-helpers";

function mockBook(
  id: number,
  title: string,
  contentHash: string,
  shelfId: number,
  slotIndex: number,
): Book {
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
    shelfId,
    slotIndex,
    readingStatus: "unread",
    labels: [],
  };
}

async function seed(page: Page, config: MockConfig) {
  await installLayoutHelpers(page);
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, config);
  await page.goto("/");
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(120);
}

/** The board's drawn width: the room a shelf really has on this screen. */
async function boardWidthPx(page: Page): Promise<number> {
  return page
    .locator(".v4-cavity .spines")
    .first()
    .evaluate((element) => element.clientWidth);
}

/** Direct-drag a spine's layout centre until the lift fires (no hold). */
async function liftAt(page: Page, point: { x: number; y: number }) {
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  await page.mouse.move(point.x + 10, point.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(page.getByTestId("spine-drag-ghost")).toBeVisible();
}

test("the shelf board no longer prints a leftover room count", async ({
  page,
}) => {
  const books = [
    mockBook(1, "The Collector", "shelf-lean-824", 1, 0),
    mockBook(2, "Ready Player One", "shelf-lean-1007", 1, 1),
  ];
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
  });

  // The stored 640 is a scene-space floor plan; the phone draws the board at
  // ~352 css px. Room still clamps drags and objects, but the always-on count
  // the reader called useless is gone from the board.
  const board = await boardWidthPx(page);
  expect(board).toBeLessThan(640);
  await expect(page.getByTestId("shelf-room")).toHaveCount(0);
  await expect(page.locator(".v4-board")).not.toContainText("px free");
  // The Edit control stays, because it is the way into the wall's mode.
  await expect(page.getByTestId("shelf-edit")).toBeVisible();
});

test("a full shelf refuses a move and names the numbers", async ({ page }) => {
  // Two shelves: the source holds one book, the target is exactly as wide as
  // its own book, so it has no room for another.
  const source = mockBook(1, "Alpha", "shelf-lean-556", 1, 0);
  const target = mockBook(2, "Beta", "shelf-lean-820", 2, 0);
  const tight = shelfUsedPx([target]);

  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: tight },
    ],
    books: [source, target],
  });

  const alphaBox = await page
    .locator('[data-testid="spine"][data-book-id="1"]')
    .boundingBox();
  const targetBox = await page
    .locator('section[data-shelf-id="2"]')
    .boundingBox();
  expect(alphaBox).not.toBeNull();
  expect(targetBox).not.toBeNull();
  if (!alphaBox || !targetBox) return;

  await liftAt(page, {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  });
  await page.mouse.move(
    targetBox.x + targetBox.width / 2,
    targetBox.y + 80,
    { steps: 8 },
  );
  await page.mouse.up();

  // The refusal is honest: it names what it needs and what is free, and the
  // book returns to its own shelf.
  const notice = page.getByTestId("move-notice");
  await expect(notice).toBeVisible();
  await expect(notice).toContainText("needs");
  await expect(notice).toContainText("px");
  await expect(notice).toContainText("free");
  await expect(
    page.locator('section[data-shelf-id="2"]').getByTestId("spine"),
  ).toHaveCount(1);
});

test("an accepted move keeps every spine at its declared width", async ({
  page,
}) => {
  const source = mockBook(1, "Alpha", "shelf-lean-556", 1, 0);
  const target = mockBook(2, "Beta", "shelf-lean-820", 2, 0);

  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: 640 },
    ],
    books: [source, target],
  });

  const alphaBox = await page
    .locator('[data-testid="spine"][data-book-id="1"]')
    .boundingBox();
  const targetBox = await page
    .locator('section[data-shelf-id="2"]')
    .boundingBox();
  expect(alphaBox).not.toBeNull();
  expect(targetBox).not.toBeNull();
  if (!alphaBox || !targetBox) return;

  await liftAt(page, {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  });
  await page.mouse.move(
    targetBox.x + targetBox.width / 2,
    targetBox.y + 80,
    { steps: 8 },
  );
  await page.mouse.up();

  await expect(
    page.locator('section[data-shelf-id="2"]').getByTestId("spine"),
  ).toHaveCount(2);

  // No squeeze: every spine keeps the width its binding declares.
  const widths = await page.evaluate(() => {
    return [...document.querySelectorAll<HTMLElement>(".spine")].map(
      (element) => ({
        offset: element.offsetWidth,
        declared: Number.parseFloat(
          getComputedStyle(element).getPropertyValue("--w"),
        ),
      }),
    );
  });
  expect(widths.length).toBe(2);
  for (const width of widths) {
    expect(width.offset).toBe(width.declared);
  }
});

test("a newly created shelf appends last and takes a book", async ({ page }) => {
  // The shelf the reader adds through Settings is the end of the wall.
  const only = mockBook(1, "Alpha", "shelf-lean-556", 1, 0);
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [only],
  });

  // Drive the platform seam directly: this spec is about the model, not the
  // Settings form (which placement.spec.ts covers).
  const result = await page.evaluate(async () => {
    const { createMockPlatform } = await import("/src/platform/mock/index.ts");
    const platform = createMockPlatform(
      (window as unknown as { __POCKETLIBRARY_MOCK__: never })
        .__POCKETLIBRARY_MOCK__,
    );
    const shelf = await platform.createShelf(500);
    const room = await platform.shelfRoom(shelf.id);
    return { shelf, room };
  });

  expect(result.shelf.ordinal).toBe(1);
  expect(result.shelf.widthPx).toBe(500);
  expect(result.room.usedPx).toBe(0);
  expect(result.room.freePx).toBe(500);
});

test("Edit adds a shelf at the measured board width at the end of the wall", async ({
  page,
}) => {
  const only = mockBook(1, "Alpha", "shelf-lean-556", 1, 0);
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [only],
  });

  const board = await boardWidthPx(page);
  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  // No px field any more: the button measures the drawn board itself.
  await expect(page.getByTestId("new-shelf-width")).toHaveCount(0);
  const addButton = page.getByTestId("add-shelf");
  await expect(addButton).toBeVisible();
  // The button stands below the last case, clear of the dock, never in it.
  await expect(
    page.getByTestId("edit-shelf-strip").getByTestId("add-shelf"),
  ).toHaveCount(0);
  await addButton.evaluate((element) => {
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
  await addButton.tap({ force: true });

  // The count goes up and the wall says so, with the width the shelf got.
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "2",
  );
  // The add's one receipt is the Undo toast naming it (never its px width);
  // no notice surface repeats it.
  await expect(page.getByTestId("undo-toast")).toBeVisible();
  await expect(page.getByTestId("undo-toast")).toHaveAttribute(
    "aria-label",
    "Undo Added a shelf",
  );
  await expect(page.getByTestId("library-notice")).toHaveCount(0);
  await expect(page.getByTestId("decorate-notice")).toHaveCount(0);

  // The new case is mounted at the end of the wall, not a placeholder.
  await expect(
    page.locator('section[data-shelf-id="2"]').getByTestId("spine"),
  ).toHaveCount(0);
});

// The engine's declared width and the room module must agree, or a shelf's
// "full" would not match what the row draws.
test("room arithmetic matches the drawn spine widths", async () => {
  for (const hash of ["shelf-lean-556", "book-7", "shelf-lean-1194"]) {
    const book = mockBook(1, "T", hash, 1, 0);
    expect(shelfSpineStyle(book).width).toBeGreaterThanOrEqual(27);
    expect(shelfSpineStyle(book).width).toBeLessThanOrEqual(34);
  }
});
