/**
 * Decorate inside Edit mode, at true phone size.
 *
 * The reader-approved flow: the shelf's Edit plate enters Edit; the Edit bar's
 * Decorate action opens the twelve-piece catalogue; a card tap closes the sheet
 * and puts the piece in hand; a tap on the shelf names the book; a depth lane
 * commits through `placeShelfObject`. Nothing is written by the card itself.
 *
 * These specs use CDP touch where a finger would tap the shelf, and the real
 * mock platform for persistence.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { OBJECT_SIZES } from "../../src/library/shelfObjectPlan";
import { SPINE_GAP_PX } from "../../src/library/shelfRoom.ts";
import { installLayoutHelpers } from "./layout-helpers";
import {
  coverMidLine,
  distanceToLine,
  objectBottomCorners,
} from "./cover-helpers";

function mockBook(
  id: number,
  title: string,
  shelfId: number,
  slotIndex: number,
): Book {
  return {
    id,
    contentHash: `decorate-${id}`,
    format: "epub",
    title,
    authors: ["An Author"],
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

function fourBooks(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 4 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    spine: { queueStartPaused: true },
  };
}

async function seed(page: Page, config: MockConfig = fourBooks()) {
  await installLayoutHelpers(page);
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, config);
  await page.goto("/");
  await page.getByTestId("library-wall").waitFor();
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(140);
}

async function enterEdit(page: Page) {
  await page.getByTestId("shelf-edit").first().tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
}

async function openDecorate(page: Page) {
  await enterEdit(page);
  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-sheet")).toBeVisible();
}

/** Tap the middle of a book through the placement layer. */
async function tapBook(page: Page, bookId: number) {
  const box = await page.locator(`.spine[data-book-id="${bookId}"]`).boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
}

/** Tap a shelf's cavity, for a case with no book to aim at. */
async function tapShelf(page: Page, shelfId: number) {
  const box = await page
    .locator(`section[data-shelf-id="${shelfId}"] .v4-cavity`)
    .boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
}

function twoShelves(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: 640 },
    ],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 1, 1),
      mockBook(3, "Volume 3", 2, 0),
      mockBook(4, "Volume 4", 2, 1),
    ],
    spine: { queueStartPaused: true },
  };
}

/** Add one piece in front of Volume 3, the shortest path through the flow. */
async function addPlantFront(page: Page) {
  await openDecorate(page);
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  await tapBook(page, 3);
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
}

test("Edit's Decorate action opens the twelve-piece sheet with a pinned Close", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  // No marketplace packs section: pieces are placed one card at a time.
  await expect(page.getByTestId("decorate-packs")).toHaveCount(0);
  await expect(page.getByTestId("decorate-done")).toContainText("Close");

  await expect(
    page.getByTestId("decorate-sheet").getByRole("heading", { name: "Decorate" }),
  ).toBeVisible();
  await expect(page.getByTestId("decorate-sheet")).not.toContainText("Shelf I");
  // The whole catalogue is exactly the twelve real kinds. The photo card's
  // art is a framed div, not an svg; every other card carries one svg.
  const cards = page.locator('[data-testid^="decorate-card-"]');
  await expect(cards).toHaveCount(12);
  for (const kind of [
    "plant",
    "candle",
    "lantern",
    "frame",
    "photo",
    "skull",
    "dragon",
    "hourglass",
    "alarmclock",
    "globe",
    "owl",
    "car",
  ]) {
    const card = page.getByTestId(`decorate-card-${kind}`);
    await card.scrollIntoViewIfNeeded();
    await expect(card).toBeVisible();
    await expect(card.locator("svg")).toHaveCount(kind === "photo" ? 0 : 1);
  }
  await expect(page.getByTestId("decorate-end")).toContainText(
    "whole catalogue",
  );

  // Full-width at 390. Cards and Done are finger-sized on both axes.
  const sheet = await page.getByTestId("decorate-sheet").boundingBox();
  expect(sheet).not.toBeNull();
  if (!sheet) return;
  expect(Math.round(sheet.width)).toBe(390);
  for (const kind of ["plant", "candle", "frame", "skull", "car"]) {
    const box = await page.getByTestId(`decorate-card-${kind}`).boundingBox();
    expect(box).not.toBeNull();
    if (!box) continue;
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
  }
  const doneBefore = await page.getByTestId("decorate-done").boundingBox();
  expect(doneBefore).not.toBeNull();
  if (!doneBefore) return;
  expect(doneBefore.width).toBeGreaterThanOrEqual(44);
  expect(doneBefore.height).toBeGreaterThanOrEqual(44);

  // The body scrolls under a pinned header: Done keeps its screen position.
  await page.getByTestId("decorate-scroll").evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  const doneAfter = await page.getByTestId("decorate-done").boundingBox();
  expect(doneAfter).not.toBeNull();
  if (!doneAfter) return;
  expect(Math.abs(doneAfter.y - doneBefore.y)).toBeLessThanOrEqual(1);
  expect(doneAfter.y).toBeGreaterThanOrEqual(0);
  expect(doneAfter.y + doneAfter.height).toBeLessThanOrEqual(844);

  // The pinned Done still closes back to Edit after the body has scrolled.
  await page.getByTestId("decorate-done").tap();
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("a card tap closes the sheet, and a tap plus a depth lane persists the piece", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  await page.getByTestId("decorate-card-plant").tap();

  // Add is not a write: the sheet closes and the piece is in hand, still in
  // Edit mode underneath.
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  await expect(page.locator('section[data-shelf-id="1"]')).toHaveAttribute(
    "data-edit-mode",
    "true",
  );
  await expect(page.getByTestId("shelf-object")).toHaveCount(0);

  await tapBook(page, 3);
  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  await page.getByTestId("decorate-depth-front").tap();

  const planted = page.getByTestId("shelf-object");
  await expect(planted).toHaveCount(1);
  await expect(planted).toHaveAttribute("data-object-kind", "plant");
  await expect(planted).toHaveAttribute("data-depth", "front");
  await expect(planted).toHaveAttribute("data-anchor-book", "3");
  await expect(page.getByTestId("decorate-placement")).toHaveCount(0);
  // The Edit bar stays; its catalogue slot now says Add another.
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(page.getByTestId("edit-decorate")).toContainText("Add another");

  // The mock's own list is the persisted proof, not just the painted node.
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0]).toMatchObject({
    shelfId: 1,
    kind: "plant",
    depth: "front",
    bookId: 3,
  });
});

test("Add another reopens the sheet with no badges on the cards", async ({
  page,
}) => {
  await seed(page);
  await addPlantFront(page);

  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-sheet")).toBeVisible();
  // No "New" or "On the wall" tags on any card; the header still counts the
  // kinds standing somewhere on the wall.
  await expect(page.getByTestId("decorate-card-plant")).not.toContainText(
    "On the wall",
  );
  await expect(page.getByTestId("decorate-card-plant")).not.toContainText(
    "New",
  );
  await expect(page.getByTestId("decorate-sheet")).toContainText(
    "1 of 12 on the wall",
  );
  // The card stays tappable for another piece.
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  // Cancel in the placement layer discards the draft: nothing was written.
  await page.getByTestId("decorate-place-cancel").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
});

test("Done leaves Edit and the wall-foot Add object tray is gone", async ({
  page,
}) => {
  await seed(page);
  await addPlantFront(page);

  await page.getByTestId("edit-shelf-done").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toHaveCount(0);
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("add-object-button")).toHaveCount(0);
  await expect(page.locator(".object-tray")).toHaveCount(0);
  // The piece is still on the wall after leaving the mode.
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
});

test("Escape and the scrim close the sheet back to Edit", async ({ page }) => {
  await seed(page);
  await openDecorate(page);

  await page.keyboard.press("Escape");
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(page.getByTestId("decorate-placement")).toHaveCount(0);

  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-sheet")).toBeVisible();
  // The scrim is the strip above the sheet; a tap there closes it.
  await page.touchscreen.tap(20, 24);
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("a Board piece placed over Volume 2 lands after it and shifts the row", async ({
  page,
}) => {
  await seed(page);
  await enterEdit(page);
  const threeBefore = await page.locator('.spine[data-book-id="3"]').boundingBox();
  const twoBefore = await page.locator('.spine[data-book-id="2"]').boundingBox();
  expect(threeBefore && twoBefore).not.toBeNull();
  if (!threeBefore || !twoBefore) return;

  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-skull").tap();
  await tapBook(page, 2);
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  const previewBox = await page
    .getByTestId("decorate-preview")
    .boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  await page.getByTestId("decorate-depth-board").tap();

  const slot = page.locator(
    '[data-testid="shelf-object-slot"][data-after-book="2"]',
  );
  await expect(slot).toBeVisible();
  await expect(slot.locator('[data-testid="shelf-object"]')).toHaveAttribute(
    "data-depth",
    "board",
  );

  // The row order is the seam, not the end: Volume 2, the piece, Volume 3.
  const order = await page.evaluate(() =>
    Array.from(document.querySelectorAll<HTMLElement>(".v4-books > *")).map(
      (item) =>
        item.dataset.bookId
          ? `book-${item.dataset.bookId}`
          : item.dataset.testid ?? item.className,
    ),
  );
  expect(order).toEqual([
    "book-1",
    "book-2",
    "shelf-object-slot",
    "book-3",
    "book-4",
  ]);

  const skull = await slot
    .locator('[data-testid="shelf-object"]')
    .boundingBox();
  const threeAfter = await page.locator('.spine[data-book-id="3"]').boundingBox();
  expect(skull && threeAfter && threeBefore).not.toBeNull();
  if (!skull || !threeAfter || !threeBefore) return;
  // The preview shown for the tap was the front lane's (centred on
  // Volume 2); the Board lane cannot settle over the book, so the
  // piece lands at the board pin beside it — immediately right of
  // Volume 2, disjoint from both neighbours — not on the seam seat
  // a gap further right, and not over the book.
  void previewBox;
  await expect
    .poll(
      async () => {
        const box = await slot
          .locator('[data-testid="shelf-object"]')
          .boundingBox();
        return box ? Math.abs(box.x - (twoBefore.x + twoBefore.width)) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(2.5);
  // The following books make room by the piece's width plus its seam.
  expect(threeAfter.x).toBeGreaterThan(
    threeBefore.x + OBJECT_SIZES.skull.width + SPINE_GAP_PX - 1,
  );
  // Settled disjoint from Volume 3 as well (touching at most).
  expect(skull.x + skull.width).toBeLessThanOrEqual(threeAfter.x + 2.5);
});

test("placing in front of an occupied book bumps the occupant onto the board", async ({
  page,
}) => {
  // One front object per anchor: the second one is the honest bump, and the
  // wall must show the bumped depth the platform stored, not its stale row.
  const config: MockConfig = {
    ...fourBooks(),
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
  };
  await seed(page, config);
  await openDecorate(page);
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  await tapBook(page, 3);
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(2);

  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(2);
  const candle = objects.find((object) => object.kind === "candle");
  const plant = objects.find((object) => object.kind === "plant");
  expect(candle).toMatchObject({ depth: "board", bookId: null });
  expect(plant).toMatchObject({ depth: "front", bookId: 3 });

  // The painted candle is on the board too, so a reload would not surprise.
  const paintedCandle = page.locator(
    '[data-testid="shelf-object"][data-object-kind="candle"]',
  );
  await expect(paintedCandle).toHaveAttribute("data-depth", "board");
  const paintedPlant = page.locator(
    '[data-testid="shelf-object"][data-object-kind="plant"]',
  );
  await expect(paintedPlant).toHaveAttribute("data-depth", "front");
  await expect(paintedPlant).toHaveAttribute("data-anchor-book", "3");
});

test("Edit entered from an empty shelf decorates the wall, and the board takes the first piece", async ({
  page,
}) => {
  await seed(page, {
    ...twoShelves(),
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: 640 },
    ],
    books: [mockBook(1, "Volume 1", 1, 0)],
  });

  // The wall's one global pill enters Edit (there is no per-case plate).
  await expect(page.getByTestId("shelf-edit")).toHaveCount(1);
  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(page.locator('section[data-shelf-id="1"]')).toHaveAttribute(
    "data-edit-mode",
    "true",
  );
  await expect(page.locator('section[data-shelf-id="2"]')).toHaveAttribute(
    "data-edit-mode",
    "true",
  );

  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-plant").tap();
  await tapShelf(page, 2);
  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("data-shelf-id", "2");
  await expect(bar).not.toHaveAttribute("data-anchor-book");
  // With no book to stand against, the board is the one honest lane.
  await expect(page.getByTestId("decorate-depth-front")).toHaveCount(0);
  await page.getByTestId("decorate-depth-board").tap();

  const planted = page.getByTestId("shelf-object");
  await expect(planted).toHaveCount(1);
  await expect(planted).toHaveAttribute("data-object-kind", "plant");
  await expect(planted).toHaveAttribute("data-depth", "board");
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0]).toMatchObject({
    shelfId: 2,
    kind: "plant",
    depth: "board",
    bookId: null,
    afterBookId: null,
  });
});

test("a piece in hand can be placed on a different shelf than the one that entered Edit", async ({
  page,
}) => {
  await seed(page, twoShelves());
  await enterEdit(page);
  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-candle").tap();

  // The tap, not the entry case, names the shelf.
  await tapBook(page, 3);
  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("data-shelf-id", "2");
  await expect(bar).toHaveAttribute("data-anchor-book", "3");
  await page.getByTestId("decorate-depth-front").tap();

  const candle = page.getByTestId("shelf-object");
  await expect(candle).toHaveCount(1);
  await expect(candle).toHaveAttribute("data-anchor-book", "3");
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0]).toMatchObject({
    shelfId: 2,
    kind: "candle",
    depth: "front",
    bookId: 3,
  });
});

test("the Prints filter holds the cat frame and the photo, by variant", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  await page.getByTestId("decorate-chip-prints").tap();
  await expect(page.getByTestId("decorate-card-frame")).toBeVisible();
  await expect(page.getByTestId("decorate-card-photo")).toBeVisible();
  await expect(page.getByTestId("decorate-card-lantern")).toHaveCount(0);
  // The cat prints are letters only: no descriptive names anywhere on the
  // sheet.
  await expect(page.getByTestId("decorate-print-current")).toHaveText("A");
  await expect(page.getByTestId("decorate-print-profile")).toHaveText("B");
  await expect(page.getByTestId("decorate-print-sleep")).toHaveText("D");
  await expect(page.getByTestId("decorate-sheet")).not.toContainText("Current");
  await expect(page.getByTestId("decorate-sheet")).not.toContainText(
    "Sitting profile",
  );
  await expect(page.getByTestId("decorate-sheet")).not.toContainText("Asleep");

  // The B print travels with the piece in hand, through placement.
  await page.getByTestId("decorate-print-profile").tap();
  await page.getByTestId("decorate-card-frame").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  await tapBook(page, 2);
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveAttribute(
    "data-object-kind",
    "frame",
  );
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects[0]).toMatchObject({ kind: "frame", printVariant: "profile" });
});

test("Make it yours opens the Edit picture page, and the framing persists", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  await page.getByTestId("decorate-make-yours").tap();
  await expect(page.getByTestId("edit-picture-page")).toBeVisible();
  await page.getByTestId("edit-picture-preset-portrait").tap();
  await page.getByTestId("edit-picture-finish-gilt").tap();
  await page.getByTestId("edit-picture-done").tap();

  // Done from a draft puts the framed photo in hand for normal placement.
  await expect(page.getByTestId("edit-picture-page")).toHaveCount(0);
  await expect(page.getByTestId("decorate-placement")).toHaveAttribute(
    "data-kind",
    "photo",
  );
  await tapBook(page, 2);
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveAttribute(
    "data-object-kind",
    "photo",
  );
  let objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].kind).toBe("photo");
  expect(objects[0].finish).toBe("gilt");
  expect(objects[0].imageDataUrl).toMatch(/^data:image\//);

  // Tapping the standing photo (its Edit-mode hit box) pins its bar; Edit
  // picture reopens the page, and Done there re-dresses the same object.
  await page.locator('[data-testid="object-hit-1"]').tap();
  await expect(page.getByTestId("object-edit-picture")).toBeVisible();
  await page.getByTestId("object-edit-picture").tap();
  await expect(page.getByTestId("edit-picture-page")).toBeVisible();
  await page.getByTestId("edit-picture-finish-walnut").tap();
  await page.getByTestId("edit-picture-done").tap();
  await expect(page.getByTestId("edit-picture-page")).toHaveCount(0);
  objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].finish).toBe("walnut");
});

test("a chosen photo file is read into the frame preview", async ({ page }) => {
  await seed(page);
  await openDecorate(page);
  await page.getByTestId("decorate-make-yours").tap();
  await expect(page.getByTestId("edit-picture-page")).toBeVisible();

  // A 1x1 PNG, as the file picker would hand back a chosen photo.
  const png = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8Xw8AAwMCAO+ip1sAAAAASUVORK5CYII=",
    "base64",
  );
  await page.locator('input[aria-label="Choose your own photo"]').setInputFiles({
    name: "holiday.png",
    mimeType: "image/png",
    buffer: png,
  });

  // The preview paints the reader's photo (downscaled to a JPEG data URL),
  // and no refusal is showing.
  await expect(page.getByTestId("edit-picture-page")).not.toContainText(
    "could not be read",
  );
  const background = await page
    .locator(".edit-picture-preview .object-photo-image")
    .evaluate((element) => element.style.backgroundImage);
  expect(background).toContain("data:image/jpeg");

  // Bytes no decoder can read refuse honestly, and choosing a preset after
  // that clears the refusal rather than leaving it over the new picture.
  await page.locator('input[aria-label="Choose your own photo"]').setInputFiles({
    name: "photo.heic",
    mimeType: "image/heic",
    buffer: Buffer.from("not a picture"),
  });
  await expect(page.getByTestId("edit-picture-page")).toContainText(
    "could not be read",
  );
  await page.getByTestId("edit-picture-preset-portrait").tap();
  await expect(page.getByTestId("edit-picture-page")).not.toContainText(
    "could not be read",
  );
});

test("the lantern placed from its card has a flickering flame", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  // Marketplace packs are gone: the lantern is placed by its own card tap.
  await page.getByTestId("decorate-card-lantern").tap();
  await expect(page.getByTestId("decorate-placement")).toHaveAttribute(
    "data-kind",
    "lantern",
  );
  await tapBook(page, 3);
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("decorate-placement")).toHaveCount(0);
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);

  // The lantern's flame runs the candle's flicker animation.
  const animation = await page.evaluate(() => {
    const flame = document.querySelector(
      '[data-object-kind="lantern"] .lantern-flame',
    );
    return flame ? getComputedStyle(flame).animationName : null;
  });
  expect(animation).toBe("shelf-object-flicker");

  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects.map((object: { kind: string }) => object.kind)).toEqual([
    "lantern",
  ]);
});

test("cancelling a draft picture page reopens the Decorate sheet", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  await page.getByTestId("decorate-make-yours").tap();
  await expect(page.getByTestId("edit-picture-page")).toBeVisible();
  // The page is a full takeover, above the Edit strip's dock slot.
  const pageZ = await page.getByTestId("edit-picture-page").evaluate(
    (element) => Number(getComputedStyle(element).zIndex),
  );
  expect(pageZ).toBeGreaterThanOrEqual(770);
  await page.getByTestId("edit-picture-cancel").tap();
  await expect(page.getByTestId("edit-picture-page")).toHaveCount(0);
  await expect(page.getByTestId("decorate-sheet")).toBeVisible();
  // Nothing was framed or placed.
  await expect(page.getByTestId("decorate-placement")).toHaveCount(0);
});

test("cancelling an existing object's picture page returns to the wall", async ({
  page,
}) => {
  await seed(page);
  await openDecorate(page);
  await page.getByTestId("decorate-make-yours").tap();
  await page.getByTestId("edit-picture-done").tap();
  await tapBook(page, 2);
  await page.getByTestId("decorate-depth-front").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);

  await page.locator('[data-testid="object-hit-1"]').tap();
  await expect(page.getByTestId("object-edit-picture")).toBeVisible();
  await page.getByTestId("object-edit-picture").tap();
  await expect(page.getByTestId("edit-picture-page")).toBeVisible();
  await page.getByTestId("edit-picture-cancel").tap();

  // Back to the wall in Edit — not to the catalogue, and nothing changed.
  await expect(page.getByTestId("edit-picture-page")).toHaveCount(0);
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
});

/** Eleven books: the row fills the whole strip, ends at both frame edges. */
function fullRow(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 11 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    spine: { queueStartPaused: true },
  };
}

for (const edge of [
  { kind: "owl" as const, bookId: 11, side: "right" as const },
  { kind: "alarmclock" as const, bookId: 1, side: "left" as const },
]) {
  test(`placing a ${edge.kind} at the ${edge.side} edge keeps its whole box inside the case`, async ({
    page,
  }) => {
    await seed(page, fullRow());
    await openDecorate(page);
    await page.getByTestId(`decorate-card-${edge.kind}`).tap();
    await expect(page.getByTestId("decorate-placement")).toBeVisible();

    // The drawn interior the clamp targets: the pilasters' inner edges
    // (`.v4-pil-l` right / `.v4-pil-r` left), measured live — the frame
    // a reader judges "inside the shelf" by, 13 px outside the faint
    // `.v4-back` gold border on each side.
    const interior = await page.evaluate(() => {
      const cavity = document.querySelector<HTMLElement>(".v4-cavity");
      const pilL = cavity?.querySelector<HTMLElement>(".v4-pil-l");
      const pilR = cavity?.querySelector<HTMLElement>(".v4-pil-r");
      if (!pilL || !pilR) throw new Error("no pilasters");
      return {
        left: pilL.getBoundingClientRect().right,
        right: pilR.getBoundingClientRect().left,
      };
    });
    // Tap just inside the end book's own layout edge (a leaned spine's
    // painted box can overhang the cavity and miss the tap entirely).
    const tap = await page.evaluate((bookId) => {
      const strip = document.querySelector<HTMLElement>(
        'section[data-shelf-id="1"] .v4-books',
      );
      const spine = strip?.querySelector<HTMLElement>(
        `.spine[data-book-id="${bookId}"]`,
      );
      if (!strip || !spine) return null;
      const stripRect = strip.getBoundingClientRect();
      const left = stripRect.left + spine.offsetLeft;
      return {
        x: left,
        right: left + spine.offsetWidth,
        y: stripRect.top + stripRect.height / 2,
        stripLeft: stripRect.left,
        stripRight: stripRect.right,
      };
    }, edge.bookId);
    expect(tap).not.toBeNull();
    if (!tap) return;
    const tapX =
      edge.side === "right"
        ? Math.min(tap.right - 2, tap.stripRight - 4)
        : Math.max(tap.x + 2, tap.stripLeft + 4);
    await page.touchscreen.tap(tapX, tap.y);

    // The in-hand preview never paints outside the drawn interior.
    const preview = await page.getByTestId("decorate-preview").boundingBox();
    expect(preview).not.toBeNull();
    if (!preview) return;
    expect(preview.x).toBeGreaterThanOrEqual(interior.left - 1.5);
    expect(preview.x + preview.width).toBeLessThanOrEqual(interior.right + 1.5);

    await page.getByTestId("decorate-depth-front").tap();
    const placed = page.locator('[data-testid="shelf-object"]');
    await expect(placed).toBeVisible();
    const landed = await placed.boundingBox();
    expect(landed).not.toBeNull();
    if (!landed) return;
    expect(landed.x).toBeGreaterThanOrEqual(interior.left - 1.5);
    expect(landed.x + landed.width).toBeLessThanOrEqual(interior.right + 1.5);
  });
}

/**
 * The owner's 0.4.2 shelf pair: shelf A with five uprights and room to
 * their right; shelf B with one upright, a three-book pile and a board
 * plant, its board nearly full. A framed photo in front or behind spends
 * no board width, so it stands on either shelf in those depths even
 * though the board lane itself is short of room on B.
 */
function ownerShelves(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 352 },
      { id: 2, ordinal: 1, widthPx: 352 },
    ],
    books: [
      ...Array.from({ length: 5 }, (_, index) =>
        mockBook(index + 1, `Alpha Volume ${index + 1}`, 1, index),
      ),
      mockBook(6, "Bravo Upright", 2, 0),
      mockBook(7, "Bravo Pile Bottom", 2, 1),
      mockBook(8, "Bravo Pile Middle", 2, 2),
      mockBook(9, "Bravo Pile Top", 2, 3),
    ],
    stacks: [
      {
        stackId: 7,
        shelfId: 2,
        bands: [
          { bookId: 7, position: 0, yawDeg: 0, dxPx: 0, dzPx: 0 },
          { bookId: 8, position: 1, yawDeg: 4, dxPx: 2, dzPx: 2 },
          { bookId: 9, position: 2, yawDeg: -3, dxPx: -2, dzPx: 4 },
        ],
      },
    ],
    shelfObjects: [
      {
        id: 101,
        shelfId: 2,
        kind: "plant",
        depth: "board",
        bookId: null,
        afterBookId: null,
        x: 0,
      },
    ],
  };
}

async function tapStack(page: Page) {
  const pile = page.getByTestId("stack").first();
  await pile.scrollIntoViewIfNeeded();
  const box = await pile.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
}

test("a photo stands in front of the pile on a nearly full board, in whole px", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 851 });
  await seed(page, ownerShelves());
  await openDecorate(page);
  await page.getByTestId("decorate-card-photo").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  await tapStack(page);
  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("data-shelf-id", "2");

  // The board lane is honestly withheld — with whole pixels, never the
  // raw measured fraction — while front (which spends no board width and
  // bumps nobody) is simply offered.
  await expect(page.getByTestId("decorate-depth-board")).toHaveCount(0);
  await expect(page.getByTestId("decorate-depth-front")).toBeVisible();
  const note = await bar.locator(".object-depth-note").innerText();
  expect(note).toMatch(/^The board needs 81 px and has \d+ px free\.$/);
  expect(note).not.toMatch(/\d+\.\d+/);

  const preview = await page.getByTestId("decorate-preview").boundingBox();
  expect(preview).not.toBeNull();

  await page.getByTestId("decorate-depth-front").tap();
  const photo = page
    .locator('section[data-shelf-id="2"] [data-object-kind="photo"]')
    .first();
  await expect(photo).toBeVisible();
  await expect(photo).toHaveAttribute("data-depth", "front");
  await expect(page.getByTestId("decorate-placement")).toHaveCount(0);

  // It settled where the preview stood.
  const landed = await photo.boundingBox();
  expect(landed).not.toBeNull();
  if (preview && landed) {
    expect(Math.abs(landed.x - preview.x)).toBeLessThanOrEqual(4);
  }

  // Leave Edit so the settled wall — photo in front of the pile, plant on
  // the board — is what the screenshot shows, dock gone.
  await page.getByTestId("edit-shelf-done").tap();
  await photo.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await page.screenshot({
    path: ".scratch/shelf-scenes/stack-compare/photo-front.png",
  });

  // And it is still there, in front, after a reload.
  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  const reloaded = page
    .locator('section[data-shelf-id="2"] [data-object-kind="photo"]')
    .first();
  await expect(reloaded).toBeVisible();
  await expect(reloaded).toHaveAttribute("data-depth", "front");
});

test("a photo stands behind the last book on the roomy shelf, and on top needs a pile", async ({
  page,
}) => {
  await seed(page, ownerShelves());
  await openDecorate(page);
  await page.getByTestId("decorate-card-photo").tap();
  await tapBook(page, 5);

  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("data-shelf-id", "1");
  await expect(page.getByTestId("decorate-depth-top")).toHaveCount(0);
  await expect(bar.locator(".object-depth-note")).toContainText(
    "On top needs a stack",
  );

  await page.getByTestId("decorate-depth-behind").tap();
  const photo = page
    .locator('section[data-shelf-id="1"] [data-object-kind="photo"]')
    .first();
  await expect(photo).toBeVisible();
  await expect(photo).toHaveAttribute("data-depth", "behind");
});

test("a frame decorated onto a pile stands on the cover after reload", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
      mockBook(4, "Delta", 1, 3),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
          { bookId: 3, position: 2, yawDeg: 18, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
    spine: { queueStartPaused: true },
  });
  await openDecorate(page);
  await page.getByTestId("decorate-card-frame").tap();
  const pileBox = await page.getByTestId("stack").first().boundingBox();
  expect(pileBox).not.toBeNull();
  if (!pileBox) return;
  await page.touchscreen.tap(
    pileBox.x + pileBox.width / 2,
    pileBox.y + pileBox.height / 2,
  );
  await expect(page.getByTestId("decorate-depth-top")).toBeVisible();
  await page.getByTestId("decorate-depth-top").tap();

  const selector = 'section[data-shelf-id="1"] [data-object-kind="frame"]';
  const frame = page.locator(selector).first();
  await expect(frame).toBeVisible();
  await expect(frame).toHaveAttribute("data-depth", "top");
  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  const reloaded = page.locator(selector).first();
  await expect(reloaded).toBeVisible();
  await expect(reloaded).toHaveAttribute("data-depth", "top");

  // The decorate commit's stored offset lands the base on the cover's
  // mid-depth line, before and after the reload paint.
  const [lineA, lineB] = await coverMidLine(page);
  const [left, right] = await objectBottomCorners(page, selector);
  expect(distanceToLine(left, lineA, lineB)).toBeLessThanOrEqual(1.5);
  expect(distanceToLine(right, lineA, lineB)).toBeLessThanOrEqual(1.5);
});

test("a second piece decorated onto the same pile top rests beside the first", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
      mockBook(4, "Delta", 1, 3),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
          { bookId: 3, position: 2, yawDeg: 18, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "frame", depth: "top", bookId: 1, x: 8 },
    ],
    spine: { queueStartPaused: true },
  });
  await openDecorate(page);
  await page.getByTestId("decorate-card-candle").tap();
  const pileBox = await page.getByTestId("stack").first().boundingBox();
  expect(pileBox).not.toBeNull();
  if (!pileBox) return;
  // Tap the right-hand end of the pile, clear of the frame's stored seat.
  await page.touchscreen.tap(
    pileBox.x + pileBox.width * 0.7,
    pileBox.y + pileBox.height / 2,
  );
  await expect(page.getByTestId("decorate-depth-top")).toBeVisible();
  await page.getByTestId("decorate-depth-top").tap();

  const candle = page
    .locator('section[data-shelf-id="1"] [data-object-kind="candle"]')
    .first();
  await expect(candle).toBeVisible();
  await expect(candle).toHaveAttribute("data-depth", "top");
  const frame = page
    .locator('section[data-shelf-id="1"] [data-object-kind="frame"]')
    .first();
  await expect(frame).toHaveAttribute("data-depth", "top");
  const candleBox = await candle.boundingBox();
  const frameBox = await frame.boundingBox();
  expect(candleBox).not.toBeNull();
  expect(frameBox).not.toBeNull();
  if (!candleBox || !frameBox) return;
  const overlap =
    Math.min(candleBox.x + candleBox.width, frameBox.x + frameBox.width) -
    Math.max(candleBox.x, frameBox.x);
  expect(overlap).toBeLessThanOrEqual(2);
});

test("carrying a photo in hand across a shelf boundary places it on the target shelf", async ({
  page,
}) => {
  await seed(page, ownerShelves());
  await openDecorate(page);
  await page.getByTestId("decorate-card-photo").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  const from = await page.locator('.spine[data-book-id="1"]').boundingBox();
  const to = await page.locator('.spine[data-book-id="6"]').boundingBox();
  expect(from).not.toBeNull();
  expect(to).not.toBeNull();
  if (!from || !to) return;
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, {
    steps: 12,
  });
  await page.mouse.up();
  await page.waitForTimeout(200);

  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("data-shelf-id", "2");

  await page.getByTestId("decorate-depth-front").tap();
  const photo = page
    .locator('section[data-shelf-id="2"] [data-object-kind="photo"]')
    .first();
  await expect(photo).toBeVisible();
  await expect(photo).toHaveAttribute("data-depth", "front");
  await expect(
    page.locator('section[data-shelf-id="1"] [data-object-kind="photo"]'),
  ).toHaveCount(0);
});
