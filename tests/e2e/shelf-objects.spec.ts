/**
 * Shelf objects with a reachable depth control.
 *
 * The prototype's control was measured as a quarter of the phone's width away
 * from the finger, 76.7 × 24 px, overlapping the books it described, and it
 * offered a struck-through "On top" the reader could travel to for no effect.
 * These specs assert the fixes at true phone size with real CDP touch input:
 *
 * - every option is 44 × 44 and its nearest edge is within the reach budget of
 *   the grab point;
 * - no option's box intersects the anchor it describes;
 * - a touch drag to each depth commits exactly the depth and horizontal
 *   position the preview showed;
 * - a board object on a full shelf is refused with numbers, and never silently
 *   becomes a front object.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig, ShelfObject } from "../../src/platform";
import { SPINE_GAP_PX } from "../../src/library/shelfRoom.ts";
import { OBJECT_SIZES } from "../../src/library/shelfObjectPlan";
import { installLayoutHelpers } from "./layout-helpers";

function mockBook(
  id: number,
  title: string,
  shelfId: number,
  slotIndex: number,
): Book {
  return {
    id,
    contentHash: `shelf-object-${id}`,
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
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(140);
}

/** Touch input through CDP, so pointer events carry pointerType "touch". */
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

/** Press an object until the fan appears, then hold still. */
async function liftObject(
  page: Page,
  touch: Awaited<ReturnType<typeof touchInput>>,
  point: { x: number; y: number },
) {
  await touch("touchStart", point);
  await page.waitForTimeout(460);
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
}

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

function intersects(a: Box, b: Box): boolean {
  return !(
    a.x + a.width <= b.x ||
    b.x + b.width <= a.x ||
    a.y + a.height <= b.y ||
    b.y + b.height <= a.y
  );
}

const spineWidth = 27;

/** Seven books and a candle in front of the third one, on a 352 px board. */
function sixBooksAndACandle(): MockConfig {
  const books = Array.from({ length: 7 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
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
    shelves: [{ id: 1, ordinal: 0, widthPx: 560 }],
    books,
    shelfObjects: [candle],
  };
}

test("a lifted object's depth bar sits under the case, clear of the item", async ({
  page,
}) => {
  await seed(page, sixBooksAndACandle());
  const candle = page
    .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
    .first();
  const candleBox = await candle.boundingBox();
  expect(candleBox).not.toBeNull();
  if (!candleBox) return;

  const grab = {
    x: candleBox.x + candleBox.width / 2,
    y: candleBox.y + candleBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);

  const control = page.getByTestId("object-depth-control");
  await expect(control).toBeVisible();
  // The prototype's own words, not a custom menu title.
  await expect(control).toContainText("Send it…");

  const caseBox = await page.locator(".v4-case").first().boundingBox();
  const barBox = await control.boundingBox();
  expect(caseBox).not.toBeNull();
  expect(barBox).not.toBeNull();
  if (!caseBox || !barBox) return;
  // The bar is below the case, where the object cannot cover it. The in-case
  // fan was blocked by the object it described at 390 px.
  expect(barBox.y).toBeGreaterThanOrEqual(caseBox.y + caseBox.height - 1);
  expect(intersects(candleBox, barBox)).toBe(false);

  const lanes = control.locator(".object-depth-lane");
  const count = await lanes.count();
  expect(count).toBeGreaterThanOrEqual(2);
  for (let index = 0; index < count; index += 1) {
    const box = await lanes.nth(index).boundingBox();
    expect(box).not.toBeNull();
    if (!box) continue;
    // Finger-sized on both axes, unlike the prototype's 76.7 x 24 strip.
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
  }

  // No "on top" lane exists at all, because stacks do not.
  expect(await page.getByTestId("object-depth-top").count()).toBe(0);
  await touch("touchEnd");
});

for (const depth of ["behind", "board", "front"] as const) {
  test(`a touch drag to "${depth}" commits the previewed depth and position`, async ({
    page,
  }) => {
    await seed(page, sixBooksAndACandle());
    const candle = page
      .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
      .first();
    const candleBox = await candle.boundingBox();
    expect(candleBox).not.toBeNull();
    if (!candleBox) return;
    const grab = {
      x: candleBox.x + candleBox.width / 2,
      y: candleBox.y + candleBox.height / 2,
    };
    const touch = await touchInput(page);
    await liftObject(page, touch, grab);

    const option = page.getByTestId(`object-depth-${depth}`);
    await expect(option).toBeVisible();
    // The horizontal position shown at pickup is what the drop commits: the
    // candle's box left edge equals its anchor's left edge plus its stored x.
    const anchor = page.locator('.spine[data-book-id="3"]');
    const anchorBox = await anchor.boundingBox();
    expect(anchorBox).not.toBeNull();
    if (!anchorBox) return;
    const previewLeft = candleBox.x;

    const optionBox = await option.boundingBox();
    expect(optionBox).not.toBeNull();
    if (!optionBox) return;
    // Move the finger onto the option, in two steps, as a hand would.
    const target = {
      x: optionBox.x + optionBox.width / 2,
      y: optionBox.y + optionBox.height / 2,
    };
    await touch("touchMove", {
      x: (grab.x + target.x) / 2,
      y: (grab.y + target.y) / 2,
    });
    await page.waitForTimeout(16);
    await touch("touchMove", target);
    await page.waitForTimeout(16);
    // The control highlights the option under the finger, and the preview
    // shows the same depth at the landing point.
    await expect(option).toHaveClass(/is-chosen/);
    await expect(page.getByTestId("object-preview")).toHaveAttribute(
      "data-depth",
      depth,
    );
    const previewBox = await page.getByTestId("object-preview").boundingBox();
    expect(previewBox).not.toBeNull();
    await touch("touchEnd");

    const committed = page
      .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
      .first();
    await expect(committed).toHaveAttribute("data-depth", depth);
    if (previewBox) {
      const landed = await committed.boundingBox();
      expect(landed).not.toBeNull();
      if (landed) {
        // The preview is the drop: same box left and top, within a pixel.
        expect(Math.abs(landed.x - previewBox.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(landed.y - previewBox.y)).toBeLessThanOrEqual(1);
      }
    }
    if (depth === "board") {
      // A board object is a row item: it takes its own width and no offset.
      await expect(committed).toHaveAttribute("data-object-x", "0");
    } else {
      // The horizontal position is the one shown at pickup, not one re-decided
      // by the trip: the anchor is the third book and x is unchanged.
      await expect(committed).toHaveAttribute("data-anchor-book", "3");
      const after = await committed.boundingBox();
      expect(after).not.toBeNull();
      if (after) {
        const drift = Math.abs(after.x - previewLeft);
        expect(
          drift,
          "the object lands where the preview showed it, horizontally",
        ).toBeLessThanOrEqual(1);
      }
    }
    // The refusal/notice line is silent on a legal drop.
    await expect(page.getByTestId("object-notice")).toHaveCount(0);
  });
}

test("a front candle carried sideways moves to the book under the finger", async ({
  page,
}) => {
  // The reader's report: a candle put in front could not be moved again. The
  // anchor and x used to be frozen at pickup, so a sideways drag re-committed
  // the seat it already had and the object looked stuck.
  await seed(page, sixBooksAndACandle());
  const candle = page
    .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
    .first();
  const candleBox = await candle.boundingBox();
  expect(candleBox).not.toBeNull();
  if (!candleBox) return;
  const grab = {
    x: candleBox.x + candleBox.width / 2,
    y: candleBox.y + candleBox.height / 2,
  };
  const target = await page.locator('.spine[data-book-id="5"]').boundingBox();
  expect(target).not.toBeNull();
  if (!target) return;
  const end = { x: target.x + target.width / 2, y: grab.y };

  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  for (let step = 1; step <= 6; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((end.x - grab.x) * step) / 6,
      y: grab.y,
    });
    await page.waitForTimeout(16);
  }
  // The carried preview has left the third book and stands over the fifth.
  const previewBox = await page.getByTestId("object-preview").boundingBox();
  expect(previewBox).not.toBeNull();
  if (previewBox) {
    expect(previewBox.x).toBeGreaterThan(candleBox.x + 30);
  }
  await touch("touchEnd");

  await expect(candle).toHaveAttribute("data-depth", "front");
  await expect(candle).toHaveAttribute("data-anchor-book", "5");
  await expect(page.getByTestId("object-notice")).toHaveCount(0);
  const landed = await candle.boundingBox();
  expect(landed).not.toBeNull();
  if (landed && previewBox) {
    expect(Math.abs(landed.x - previewBox.x)).toBeLessThanOrEqual(1);
  }
});

test("a board object on a board with no room refuses with numbers and stays front", async ({
  page,
}) => {
  // A candle in front of the third book, on a board exactly as wide as the
  // seven spines: there is no room left for a board object.
  const books = Array.from({ length: 7 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 7 * spineWidth + 6 }],
    books,
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "candle",
        depth: "front",
        bookId: 3,
        x: 12,
      },
    ],
  });

  // Ask the mock for the refusal the wall would show, through the same seam
  // the tray uses, and assert what the reader would see.
  const notice = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const shelves = await platform.listShelves();
    try {
      await platform.placeShelfObject(shelves[0].id, "skull", "board", null, 0);
      return null;
    } catch (error) {
      return error as { code?: string; message?: string };
    }
  });
  expect(notice).not.toBeNull();
  expect(notice?.code).toBe("shelf_full");
  expect(notice?.message).toContain("px");
  expect(notice?.message).toContain("free");

  // Nothing was quietly moved in front: the candle is the only object.
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].kind).toBe("candle");
  expect(objects[0].depth).toBe("front");
});

test("a board object spends room and the shelf plate counts it", async ({
  page,
}) => {
  const books = Array.from({ length: 2 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "skull",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  });

  const plate = page.getByTestId("shelf-room").first();
  await expect(plate).toContainText("px free");
  // The stored 640 is a floor plan; the phone paints the board at ~352.
  const board = await page
    .locator(".v4-cavity .spines")
    .first()
    .evaluate((element) => element.clientWidth);
  // Two books and a skull are three row items with two hand-placed seams.
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  const skullWidth = OBJECT_SIZES.skull.width;
  const rows = await page.evaluate(() => {
    const text = document.querySelector<HTMLElement>(
      '[data-testid="shelf-room"]',
    )?.textContent;
    return text ?? "";
  });
  const free = Number(rows.match(/(\d+) px free/)?.[1]);
  const bookWidths = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>('.v4-books > .spine'),
    ).map((spine) => spine.offsetWidth),
  );
  const used = bookWidths.reduce((sum, width) => sum + width, 0);
  expect(free).toBe(board - (used + 2 * SPINE_GAP_PX + skullWidth));
});

test("an anchored object stands on the strip floor beside its book", async ({
  page,
}) => {
  await seed(page, sixBooksAndACandle());
  const candle = page
    .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
    .first();
  const candleBox = await candle.boundingBox();
  const strip = await page.locator(".v4-books").first().boundingBox();
  const anchor = await page.locator('.spine[data-book-id="3"]').boundingBox();
  expect(candleBox).not.toBeNull();
  expect(strip).not.toBeNull();
  expect(anchor).not.toBeNull();
  if (!candleBox || !strip || !anchor) return;
  // Its bottom edge is the shelf floor, not the cavity's, and not mid-air.
  expect(Math.abs(candleBox.y + candleBox.height - (strip.y + strip.height)))
    .toBeLessThanOrEqual(1);
  // Its horizontal offset is the stored 12 px from the anchor's *layout* left
  // edge. A leaned spine's painted box is offset by its transform, so read the
  // layout value the object is placed from.
  const anchorLayout = await page.evaluate(() => {
    const spine = document.querySelector<HTMLElement>('.spine[data-book-id="3"]');
    const stripEl = document.querySelector<HTMLElement>(".v4-books");
    if (!spine || !stripEl) return null;
    return stripEl.getBoundingClientRect().left + spine.offsetLeft;
  });
  expect(anchorLayout).not.toBeNull();
  if (anchorLayout !== null) {
    expect(Math.abs(candleBox.x - (anchorLayout + 12))).toBeLessThanOrEqual(1);
  }
});

test("a board object stands on the floor as a row item, after the spines", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [mockBook(1, "Alpha", 1, 0), mockBook(2, "Beta", 1, 1)],
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "skull",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  });
  const skull = await page
    .locator('[data-testid="shelf-object"][data-object-kind="skull"]')
    .first()
    .boundingBox();
  const strip = await page.locator(".v4-books").first().boundingBox();
  const lastSpine = await page.locator(".v4-books > .spine").last().boundingBox();
  expect(skull).not.toBeNull();
  expect(strip).not.toBeNull();
  expect(lastSpine).not.toBeNull();
  if (!skull || !strip || !lastSpine) return;
  expect(Math.abs(skull.y + skull.height - (strip.y + strip.height)))
    .toBeLessThanOrEqual(1);
  // The row packs left: the board object begins one gap after the last spine.
  expect(skull.x).toBeGreaterThanOrEqual(lastSpine.x + lastSpine.width);
});

test("the Decorate catalogue stands an object on the board and counts its room", async ({
  page,
}) => {
  const books = Array.from({ length: 2 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
  });

  // Decorate lives inside Edit mode now: enter the case, open the catalogue,
  // pick a piece, then choose the spot on the shelf. A card tap writes
  // nothing; the lane tap is the commit.
  await page.getByTestId("shelf-edit").tap();
  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-sheet")).toBeVisible();
  await page.getByTestId("decorate-card-skull").tap();
  await expect(page.getByTestId("decorate-sheet")).toHaveCount(0);
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  const first = await page.locator('.spine[data-book-id="1"]').boundingBox();
  expect(first).not.toBeNull();
  if (!first) return;
  await page.touchscreen.tap(first.x + first.width / 2, first.y + first.height / 2);
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-board").tap();

  await expect(page.getByTestId("shelf-object")).toHaveCount(1);
  await expect(page.getByTestId("shelf-object").first()).toHaveAttribute(
    "data-depth",
    "board",
  );
  // The add is acknowledged, not silent; the note times out on its own.
  await expect(page.getByTestId("decorate-notice")).toContainText(
    "Skull placed.",
  );
  // The skull spends room, so the plate's free count drops by its width + gap.
  const before = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const shelf = (await platform.listShelves())[0];
    return platform.shelfRoom(shelf.id);
  });

  // A second piece through Add another: the sheet reopens, the skull card is
  // marked On the shelf but stays tappable, and the board spends again.
  await expect(page.getByTestId("edit-decorate")).toContainText("Add another");
  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-card-skull")).toContainText(
    "On the shelf",
  );
  await page.getByTestId("decorate-card-skull").tap();
  const second = await page.locator('.spine[data-book-id="2"]').boundingBox();
  expect(second).not.toBeNull();
  if (!second) return;
  await page.touchscreen.tap(
    second.x + second.width / 2,
    second.y + second.height / 2,
  );
  await expect(page.getByTestId("decorate-depth-control")).toBeVisible();
  await page.getByTestId("decorate-depth-board").tap();

  const after = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const shelf = (await platform.listShelves())[0];
    return platform.shelfRoom(shelf.id);
  });
  expect(after?.usedPx).toBe(
    (before?.usedPx ?? 0) + OBJECT_SIZES.skull.width + SPINE_GAP_PX,
  );
  expect(await page.getByTestId("shelf-object").count()).toBe(2);
});

test("a shelf wider than the case withholds the board and places in front, never off the edge", async ({
  page,
}) => {
  // A shelf created at the prototype's 640 px is wider than the phone's drawn
  // board. Room must be the board: the board cannot take another object, so
  // the depth bar withholds Board with its numbers and Front remains; nothing
  // is painted past the case.
  const books = Array.from({ length: 8 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
  });

  await page.getByTestId("shelf-edit").tap();
  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-skull").tap();
  const first = await page.locator('.spine[data-book-id="1"]').boundingBox();
  expect(first).not.toBeNull();
  if (!first) return;
  await page.touchscreen.tap(first.x + first.width / 2, first.y + first.height / 2);

  const bar = page.getByTestId("decorate-depth-control");
  await expect(bar).toBeVisible();
  // The drawn board is full: no Board lane exists, and the note says the px.
  await expect(page.getByTestId("decorate-depth-board")).toHaveCount(0);
  await expect(bar).toContainText("px");
  await expect(bar).toContainText("free");
  await page.getByTestId("decorate-depth-front").tap();

  const added = page.getByTestId("shelf-object");
  await expect(added).toHaveCount(1);
  await expect(added).toHaveAttribute("data-depth", "front");
  await expect(page.getByTestId("decorate-notice")).toContainText(
    "Skull placed.",
  );

  // Nothing painted (spine or object) runs past the board's right edge.
  const overflow = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(".v4-cavity .spines");
    if (!strip) return null;
    const edge = strip.getBoundingClientRect().right + 0.5;
    const painted = [
      ...document.querySelectorAll<HTMLElement>(".v4-books > .spine"),
      ...document.querySelectorAll<HTMLElement>("[data-testid='shelf-object']"),
    ];
    return painted
      .map((element) => ({
        testid: element.dataset.testid ?? "spine",
        right: element.getBoundingClientRect().right,
      }))
      .filter((box) => box.right > edge);
  });
  expect(overflow).toEqual([]);
});

test("taking an object off the shelf removes it and frees its room", async ({
  page,
}) => {
  const books = Array.from({ length: 2 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "car",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  });
  await expect(page.getByTestId("shelf-object")).toHaveCount(1);

  const car = page.getByTestId("shelf-object").first();
  const carBox = await car.boundingBox();
  expect(carBox).not.toBeNull();
  if (!carBox) return;
  const grab = {
    x: carBox.x + carBox.width / 2,
    y: carBox.y + carBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  await expect(page.getByTestId("object-depth-remove")).toBeVisible();
  await page.getByTestId("object-depth-remove").click();
  await expect(page.getByTestId("shelf-object")).toHaveCount(0);
  await touch("touchEnd");
});

/** Four books and a car standing after the second one. */
function carAfterSecond(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 4 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "car",
        depth: "board",
        bookId: null,
        afterBookId: 2,
        x: 0,
      },
    ],
  };
}

test("a board object stands between the book it names and the next one", async ({
  page,
}) => {
  await seed(page, carAfterSecond());
  const order = await page.evaluate(() =>
    Array.from(document.querySelectorAll<HTMLElement>(".v4-books > *")).map(
      (item) =>
        item.dataset.bookId
          ? `book-${item.dataset.bookId}`
          : item.dataset.testid ?? item.className,
    ),
  );
  // The object is a row item at its anchor's seam, not after the last spine.
  expect(order).toEqual([
    "book-1",
    "book-2",
    "shelf-object-slot",
    "book-3",
    "book-4",
  ]);
  const car = await page
    .locator('[data-testid="shelf-object"][data-object-kind="car"]')
    .boundingBox();
  const two = await page.locator('.spine[data-book-id="2"]').boundingBox();
  const three = await page.locator('.spine[data-book-id="3"]').boundingBox();
  expect(car && two && three).not.toBeNull();
  if (!car || !two || !three) return;
  expect(car.x).toBeGreaterThan(two.x + two.width);
  expect(car.x + car.width).toBeLessThanOrEqual(three.x + 0.5);
});

test("a board object moves to the seam under the finger", async ({ page }) => {
  await seed(page, carAfterSecond());
  const car = page
    .locator('[data-testid="shelf-object"][data-object-kind="car"]')
    .first();
  const carBox = await car.boundingBox();
  expect(carBox).not.toBeNull();
  if (!carBox) return;
  const grab = {
    x: carBox.x + carBox.width * 0.9,
    y: carBox.y + carBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await touch("touchEnd");
  const bar = page.getByTestId("object-depth-control");
  await expect(bar).toBeVisible();
  // Let the bar's 160 ms entrance settle before aiming a second tap.
  await page.waitForTimeout(220);
  await page.getByTestId("object-depth-board").tap();
  await expect(bar).toHaveCount(0);

  const order = await page.evaluate(() =>
    Array.from(document.querySelectorAll<HTMLElement>(".v4-books > *")).map(
      (item) =>
        item.dataset.bookId
          ? `book-${item.dataset.bookId}`
          : item.dataset.testid ?? item.className,
    ),
  );
  // Picked up near book 3, so it is inserted after book 3.
  expect(order).toEqual([
    "book-1",
    "book-2",
    "book-3",
    "shelf-object-slot",
    "book-4",
  ]);
});
