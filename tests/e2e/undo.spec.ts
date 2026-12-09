/**
 * Undo for shelf edits, at true phone size.
 *
 * The reader can reverse a lean, a plain-wall move/reorder/stack, an object move
 * or removal, a Decorate placement, an added shelf and a deleted shelf. Every
 * action — plain-wall or Edit — is reversed from the transient Undo toast
 * (docked above the Edit bar while Edit is open; the bar has no Undo).
 * History is wall-wide and survives entering Edit. These specs use real CDP
 * touch for the shelf gestures and the app's own mock platform for persistence.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig, ShelfObject } from "../../src/platform";
import { installLayoutHelpers } from "./layout-helpers";
import { shelf } from "./shelf-helpers";

function mockBook(
  id: number,
  title: string,
  shelfId: number,
  slotIndex: number,
): Book {
  return {
    id,
    contentHash: `undo-${id}`,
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
  await page.getByTestId("library-wall").waitFor();
  await page.getByTestId("shelf-window").waitFor();
  await page
    .locator('[data-testid="shelf"], [data-testid="empty-shelf"]')
    .first()
    .waitFor();
  await page.waitForTimeout(140);
}

function oneShelf(count: number, widthPx = 640): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0, widthPx)],
    books: Array.from({ length: count }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    spine: { queueStartPaused: true },
  };
}

function spine(page: Page, id: number) {
  return page.locator(`[data-testid="spine"][data-book-id="${id}"]`).first();
}

function editPlate(page: Page, _shelfId = 1) {
  void _shelfId;
  return page.getByTestId("shelf-edit");
}

async function enterEdit(page: Page, shelfId = 1) {
  await editPlate(page, shelfId).tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
}

/** Touch input through CDP, so pointer events carry pointerType touch. */
async function touchInput(page: Page) {
  const client = await page.context().newCDPSession(page);
  return (
    type: "touchStart" | "touchMove" | "touchEnd",
    point?: { x: number; y: number },
  ) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
}

async function storedLeans(page: Page): Promise<Record<string, number>> {
  return page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
}

async function platformBooks(page: Page) {
  return page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listBooks();
  });
}

async function platformShelves(page: Page) {
  return page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelves();
  });
}

async function platformStacks(page: Page) {
  return page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
}

async function platformObjects(page: Page) {
  return page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
}

async function shelfTotal(page: Page) {
  return Number(
    await page.getByTestId("shelf-window").getAttribute("data-shelf-total"),
  );
}

/** Lift a standing spine with a sideways touch drag and drop it low. */
async function reorderSpine(page: Page, bookId: number, toX: number) {
  const box = await spine(page, bookId).boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const start = { x: box.x + box.width / 2, y: box.y + box.height * 0.55 };
  const touch = await touchInput(page);
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 20, y: start.y });
  await page.waitForTimeout(20);
  await touch("touchMove", { x: toX, y: start.y });
  await page.waitForTimeout(20);
  await touch("touchEnd");
}

/**
 * A real tap on a board's removal plate, with the case lifted clear of the
 * fixed Edit dock and the viewport's edge zone at the bottom.
 */
async function tapPlate(page: Page, shelfId: number) {
  const plate = page.locator(
    `[data-testid="shelf-remove-plate"][data-shelf-id="${shelfId}"]`,
  );
  // Scroll the plate into the clear gap below the fixed Edit dock (the
  // last case's plate sits under the dock at full scroll).
  await plate.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    const strip = document.querySelector(
      '[data-testid="edit-shelf-strip"]',
    );
    const stripBottom = strip?.getBoundingClientRect().bottom ?? 0;
    const target = Math.min(window.innerHeight - 30, stripBottom + 30);
    const delta = rect.top + rect.height / 2 - target;
    window.scrollTo({
      top: window.scrollY + delta,
      behavior: "instant",
    });
  });
  await page.waitForTimeout(150);
  // Muted plates carry aria-disabled yet stay tappable; a plain tap would
  // wait forever for "enabled", so force the real tap at the point.
  await plate.locator(".v4-remove-plate-pill").tap({ force: true });
}

/** Arm Remove shelf from the dock: the boards wear their plates. */
async function armRemoval(page: Page) {
  await page.getByTestId("remove-shelf").tap();
  await expect(page.getByTestId("remove-shelf-prompt")).toBeVisible();
}

/** Confirm the removal on the tapped plate itself: its Remove action. */
async function confirmRemoval(page: Page) {
  await expect(page.getByTestId("shelf-remove-plate-confirm")).toBeVisible();
  await page.getByTestId("shelf-remove-plate-confirm").tap();
}

/** Poll the painted lean of one spine, so Undo's re-pose is not a race. */
async function paintedLean(page: Page, bookId: number) {
  return page.evaluate((id) => {
    const spine = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${id}"]`,
    );
    return Math.abs(
      Number.parseFloat(spine?.style.getPropertyValue("--lean") ?? "0"),
    );
  }, bookId);
}

test("the toast's Undo puts a leaned book's previous lean back", async ({
  page,
}) => {
  await seed(page, oneShelf(6));
  await enterEdit(page);
  const naturalLean = await paintedLean(page, 2);

  const target = spine(page, 2);
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height * 0.4 };
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 36, y: start.y });
  await page.waitForTimeout(80);
  await touch("touchEnd");
  await page.waitForTimeout(220);

  const stored = await storedLeans(page);
  expect(Math.abs(stored["2"] ?? 0)).toBeGreaterThan(2);

  // No Undo in the Edit bar: the toast, docked above it, reverses the lean.
  await expect(page.getByTestId("edit-undo")).toHaveCount(0);
  const undo = page.getByTestId("undo-toast");
  await expect(undo).toBeVisible();
  await expect(undo).toHaveAttribute("aria-label", "Undo Leaned a book");
  await undo.tap();
  await page.waitForTimeout(220);

  expect((await storedLeans(page))["2"] ?? 0).toBe(0);
  await expect
    .poll(() => paintedLean(page, 2), { timeout: 3000 })
    .toBeCloseTo(naturalLean, 1);
  await expect(undo).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("a plain-wall reorder's undo survives entering Edit", async ({ page }) => {
  await seed(page, oneShelf(3));
  const last = await spine(page, 3).boundingBox();
  expect(last).not.toBeNull();
  if (!last) return;
  await reorderSpine(page, 1, last.x + last.width + 36);

  await expect(page.getByTestId("spine").nth(0)).toHaveText("Volume 2");
  await expect(page.getByTestId("spine").nth(2)).toHaveText("Volume 1");
  const toast = page.getByTestId("undo-toast");
  await expect(toast).toBeVisible();
  await expect(toast).toContainText("Moved a book");

  // The chip stays docked above the Edit bar (history is wall-wide), and
  // reverses the plain-wall reorder from inside Edit too.
  await enterEdit(page);
  await expect(toast).toBeVisible();
  await expect(page.getByTestId("edit-undo")).toHaveCount(0);
  await toast.tap();
  await page.waitForTimeout(220);
  await expect(page.getByTestId("spine").nth(0)).toHaveText("Volume 1");
  await expect(page.getByTestId("spine").nth(2)).toHaveText("Volume 3");
});

test("a plain-wall stack's undo restores both upright books", async ({
  page,
}) => {
  await seed(page, oneShelf(4));
  const source = await spine(page, 1).boundingBox();
  const target = await spine(page, 2).boundingBox();
  expect(source).not.toBeNull();
  expect(target).not.toBeNull();
  if (!source || !target) return;

  const touch = await touchInput(page);
  await touch("touchStart", {
    x: source.x + source.width / 2,
    y: source.y + source.height * 0.5,
  });
  await touch("touchMove", {
    x: source.x + source.width / 2 + 20,
    y: source.y + source.height * 0.5,
  });
  await page.waitForTimeout(20);
  // Released over Beta's head: the upper half means "lay it down".
  await touch("touchMove", {
    x: target.x + target.width / 2,
    y: target.y + target.height * 0.25,
  });
  await page.waitForTimeout(20);
  await touch("touchEnd");

  await expect(page.getByTestId("stack")).toHaveCount(1);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveCount(0);
  const toast = page.getByTestId("undo-toast");
  await expect(toast).toContainText("Stacked a book");
  await toast.tap();
  await page.waitForTimeout(260);

  await expect(page.getByTestId("stack")).toHaveCount(0);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveCount(1);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="2"]'),
  ).toHaveCount(1);
  expect(await platformStacks(page)).toEqual([]);
  const books = await platformBooks(page);
  expect(
    books
      .filter((book) => book.id === 1 || book.id === 2)
      .map((book) => [book.id, book.shelfId, book.slotIndex]),
  ).toEqual([
    [1, 1, 0],
    [2, 1, 1],
  ]);
});

function candleBooks(): MockConfig {
  const candle: ShelfObject = {
    id: 1,
    shelfId: 1,
    kind: "candle",
    depth: "front",
    bookId: 3,
    x: 12,
  };
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0, 560)],
    books: Array.from({ length: 7 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    shelfObjects: [candle],
    spine: { queueStartPaused: true },
  };
}

test("an object move and removal both undo", async ({ page }) => {
  await seed(page, candleBooks());
  // Objects move only in Edit mode now.
  await enterEdit(page);
  const candle = page
    .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
    .first();
  await expect(candle).toHaveAttribute("data-anchor-book", "3");

  const candleBox = await candle.boundingBox();
  const target = await spine(page, 5).boundingBox();
  expect(candleBox).not.toBeNull();
  expect(target).not.toBeNull();
  if (!candleBox || !target) return;

  const grab = {
    x: candleBox.x + candleBox.width / 2,
    y: candleBox.y + candleBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await page.waitForTimeout(460);
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
  const endX = target.x + target.width / 2;
  for (let step = 1; step <= 6; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((endX - grab.x) * step) / 6,
      y: grab.y,
    });
    await page.waitForTimeout(16);
  }
  await touch("touchEnd");
  // The carry is free: the anchor stays the pickup book and only x moved
  // (from 12 toward the fifth book), exactly as the preview showed.
  await expect(candle).toHaveAttribute("data-anchor-book", "3");
  expect(Number(await candle.getAttribute("data-object-x"))).toBeGreaterThan(12);
  const moveToast = page.getByTestId("undo-toast");
  await expect(moveToast).toContainText("Moved a decoration");
  await moveToast.tap();
  await page.waitForTimeout(220);
  await expect(candle).toHaveAttribute("data-anchor-book", "3");
  await expect(candle).toHaveAttribute("data-object-x", "12");

  // Take it off, then bring it back through the same chip.
  const restored = await candle.boundingBox();
  expect(restored).not.toBeNull();
  if (!restored) return;
  await touch("touchStart", {
    x: restored.x + restored.width / 2,
    y: restored.y + restored.height / 2,
  });
  await page.waitForTimeout(460);
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
  await page.getByTestId("object-depth-remove").click();
  await touch("touchEnd");
  await expect(page.getByTestId("shelf-object")).toHaveCount(0);
  const removeToast = page.getByTestId("undo-toast");
  await expect(removeToast).toContainText("Took off a decoration");
  await removeToast.tap();
  await page.waitForTimeout(260);

  const objects = await platformObjects(page);
  expect(objects).toHaveLength(1);
  expect(objects[0]).toMatchObject({
    shelfId: 1,
    kind: "candle",
    depth: "front",
    bookId: 3,
    x: 12,
  });
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
});

function occupiedFront(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0, 640)],
    books: Array.from({ length: 4 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "candle",
        depth: "front",
        bookId: 3,
        x: 8,
      },
    ],
    spine: { queueStartPaused: true },
  };
}

test("a Decorate placement's Undo removes the piece", async ({ page }) => {
  await seed(page, oneShelf(4));
  await enterEdit(page);
  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-sheet")).toBeVisible();
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  const book = await spine(page, 2).boundingBox();
  expect(book).not.toBeNull();
  if (!book) return;
  await page.touchscreen.tap(
    book.x + book.width / 2,
    book.y + book.height / 2,
  );
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
  // An Edit action is reversed from the toast docked above the Edit bar —
  // the bar itself carries no Undo any more.
  await expect(page.getByTestId("edit-undo")).toHaveCount(0);
  const undo = page.getByTestId("undo-toast");
  await expect(undo).toBeVisible();
  await undo.tap();
  await page.waitForTimeout(220);
  await expect(page.getByTestId("shelf-object")).toHaveCount(0);
  expect(await platformObjects(page)).toEqual([]);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  // One placement is one step: there is nothing left to reverse.
  await expect(undo).toHaveCount(0);
});

test("Undo of a Decorate placement puts back the object it bumped", async ({
  page,
}) => {
  await seed(page, occupiedFront());
  await enterEdit(page);
  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  const book = await spine(page, 3).boundingBox();
  expect(book).not.toBeNull();
  if (!book) return;
  await page.touchscreen.tap(
    book.x + book.width / 2,
    book.y + book.height / 2,
  );
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(2);

  const candle = page.locator(
    '[data-testid="shelf-object"][data-object-kind="candle"]',
  );
  const plant = page.locator(
    '[data-testid="shelf-object"][data-object-kind="plant"]',
  );
  await expect(candle).toHaveAttribute("data-depth", "board");
  await expect(plant).toHaveAttribute("data-depth", "front");
  await expect(plant).toHaveAttribute("data-anchor-book", "3");
  const bumped = await platformObjects(page);
  expect(bumped.find((object) => object.kind === "candle")).toMatchObject({
    depth: "board",
    bookId: null,
  });

  const undo = page.getByTestId("undo-toast");
  await expect(undo).toBeVisible();
  await undo.tap();
  await expect
    .poll(async () => (await platformObjects(page)).length)
    .toBe(1);
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
  await expect(candle).toHaveAttribute("data-depth", "front");
  await expect(candle).toHaveAttribute("data-anchor-book", "3");

  const restored = await platformObjects(page);
  expect(restored).toHaveLength(1);
  expect(restored[0]).toMatchObject({
    id: 1,
    shelfId: 1,
    kind: "candle",
    depth: "front",
    bookId: 3,
    x: 8,
  });
  await expect(page.getByTestId("undo-toast")).toHaveCount(0);
});

test("an Added shelf's Undo removes it and leaves Edit open", async ({
  page,
}) => {
  await seed(page, oneShelf(1));
  await enterEdit(page);
  await expect(page.getByTestId("new-shelf-width")).toHaveCount(0);
  await page.getByTestId("add-shelf").tap();
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "2",
  );
  await expect(page.getByTestId("decorate-notice")).toContainText(
    "New shelf added at the end of the wall.",
  );
  const undo = page.getByTestId("undo-toast");
  await expect(undo).toBeVisible();
  await expect(undo).toHaveAttribute("aria-label", "Undo Added a shelf");
  await undo.tap();
  await page.waitForTimeout(220);

  expect(await shelfTotal(page)).toBe(1);
  expect((await platformShelves(page)).map((entry) => entry.id)).toEqual([1]);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(undo).toHaveCount(0);
});

test("the toast undoes the newest of several wall actions once", async ({
  page,
}) => {
  await seed(page, oneShelf(1));
  await enterEdit(page);
  await page.getByTestId("add-shelf").tap();
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "2",
  );
  await page.getByTestId("add-shelf").tap();
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "3",
  );

  // The toast names only the newest action and clears itself on use; the
  // older entry stays in the ledger but has no second toast to ride.
  const undo = page.getByTestId("undo-toast");
  await expect(undo).toBeVisible();
  await undo.tap();
  await expect.poll(() => shelfTotal(page)).toBe(2);
  await expect(undo).toHaveCount(0);
  await expect(page.getByTestId("edit-undo")).toHaveCount(0);
  expect(await shelfTotal(page)).toBe(2);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("Removal is armed from the dock; Undo restores the shelf at its old place and width", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0, 640), shelf(2, 1, 500), shelf(3, 2, 600)],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 3, 0),
    ],
    spine: { queueStartPaused: true },
  });
  // No plate on the plain wall, and none in Edit until the dock arms it.
  await expect(page.getByTestId("shelf-remove-plate")).toHaveCount(0);
  await enterEdit(page, 1);
  await expect(page.getByTestId("shelf-remove-plate")).toHaveCount(0);
  await armRemoval(page);
  await expect(page.getByTestId("shelf-remove-plate")).toHaveCount(3);
  const plate = page.locator(
    '[data-testid="shelf-remove-plate"][data-shelf-id="2"]',
  );
  await expect(plate).toBeVisible();
  await expect(plate).toContainText("Remove");
  await expect(plate).toHaveAttribute("data-removable", "true");
  await plate.scrollIntoViewIfNeeded();
  const buttonBox = await plate.boundingBox();
  expect(buttonBox).not.toBeNull();
  if (buttonBox) {
    expect(buttonBox.width).toBeGreaterThanOrEqual(44);
    expect(buttonBox.height).toBeGreaterThanOrEqual(40);
  }

  await tapPlate(page, 2);
  await page.waitForTimeout(150);
  // The confirmation lives on the plate; nothing is gone yet.
  await expect(page.getByTestId("remove-shelf-prompt")).toContainText(
    "Remove this shelf?",
  );
  await expect(page.getByTestId("shelf-remove-plate-confirm")).toBeVisible();
  expect(await shelfTotal(page)).toBe(3);
  await confirmRemoval(page);
  await page.waitForTimeout(200);
  // Removing is not a mode tap and opens nothing.
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  expect(await shelfTotal(page)).toBe(2);
  await expect(page.getByTestId("decorate-notice")).toContainText(
    "Shelf removed.",
  );
  // The dock stays armed: the remaining boards keep their plates.
  await expect(page.getByTestId("shelf-remove-plate")).toHaveCount(2);
  const undo = page.getByTestId("undo-toast");
  await expect(undo).toBeVisible();
  await expect(undo).toHaveAttribute("aria-label", "Undo Removed a shelf");
  await undo.tap();
  await page.waitForTimeout(220);

  expect(await shelfTotal(page)).toBe(3);
  const shelves = await platformShelves(page);
  expect(shelves.map((entry) => entry.ordinal)).toEqual([0, 1, 2]);
  expect(shelves.map((entry) => entry.widthPx)).toEqual([640, 500, 600]);
  // The restored case is a fresh row, but it stands between its old neighbours.
  expect(shelves[0].id).toBe(1);
  expect(shelves[2].id).toBe(3);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("a non-empty shelf's plate speaks its counts and removes nothing", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      shelf(1, 0, 640),
      shelf(2, 1, 640),
      shelf(3, 2, 640),
    ],
    books: [mockBook(1, "Volume 1", 2, 0)],
    spine: { queueStartPaused: true },
  });
  await enterEdit(page, 1);
  await armRemoval(page);
  const plate = page.locator(
    '[data-testid="shelf-remove-plate"][data-shelf-id="2"]',
  );
  await expect(plate).toContainText("Not empty");
  await expect(plate).toHaveAttribute("aria-disabled", "true");
  await tapPlate(page, 2);
  await page.waitForTimeout(160);

  // The refusal is spoken in the dock prompt with the real count.
  await expect(page.getByTestId("remove-shelf-prompt")).toContainText(
    "This shelf still holds 1 book. Move it off first, then remove it.",
  );
  await expect(page.getByTestId("remove-shelf-confirm-prompt")).toHaveCount(0);
  expect(await shelfTotal(page)).toBe(3);
  expect((await platformBooks(page)).map((book) => book.id)).toEqual([1]);
  // A refusal is not a history entry.
  await expect(page.getByTestId("edit-undo")).toHaveCount(0);
  await expect(page.getByTestId("undo-toast")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("the last shelf's plate names it and removes nothing", async ({ page }) => {
  await seed(page, oneShelf(0));
  await enterEdit(page);
  await armRemoval(page);
  const plate = page.locator(
    '[data-testid="shelf-remove-plate"][data-shelf-id="1"]',
  );
  await expect(plate).toContainText("Last shelf");
  await expect(plate).toHaveAttribute("aria-disabled", "true");
  await tapPlate(page, 1);
  await page.waitForTimeout(160);

  await expect(page.getByTestId("remove-shelf-prompt")).toContainText(
    "Every library needs at least one shelf.",
  );
  await expect(page.getByTestId("remove-shelf-confirm-prompt")).toHaveCount(0);
  expect(await shelfTotal(page)).toBe(1);
  // A refusal is not a history entry: no bar Undo, and no toast either.
  await expect(page.getByTestId("edit-undo")).toHaveCount(0);
  await expect(page.getByTestId("undo-toast")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("a stale Undo says the book is gone instead of guessing", async ({
  page,
}) => {
  await seed(page, oneShelf(3));
  const last = await spine(page, 3).boundingBox();
  expect(last).not.toBeNull();
  if (!last) return;
  await reorderSpine(page, 1, last.x + last.width + 36);

  const toast = page.getByTestId("undo-toast");
  await expect(toast).toBeVisible();
  // The book leaves the library after the move was recorded.
  await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    await platform.deleteBook(1);
  });
  await toast.tap();
  await expect(page.getByTestId("decorate-notice")).toContainText(
    "no longer on the wall",
  );
  await expect(page.getByTestId("undo-toast")).toHaveCount(0);
});

test("the plain-wall undo chip clears itself", async ({ page }) => {
  await seed(page, oneShelf(3));
  const last = await spine(page, 3).boundingBox();
  expect(last).not.toBeNull();
  if (!last) return;
  await reorderSpine(page, 1, last.x + last.width + 36);
  await expect(page.getByTestId("undo-toast")).toBeVisible();
  await expect(page.getByTestId("undo-toast")).toHaveCount(0, {
    timeout: 6000,
  });
});
