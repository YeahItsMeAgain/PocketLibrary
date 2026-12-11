/**
 * Leaning from the shelf itself, at true phone size, with no hold and no
 * book-panel detour.
 *
 * A tap on the wall's global Edit pill enters the mode; the book itself is
 * then the control. A standing book is dragged left/right to lean; a lying band is
 * dragged left/right to turn (and up/down to slide along its pile). The row
 * clamps every value, the angle follows the finger, and the release stores
 * exactly the angle the shelf can paint. These specs use CDP touch, as the
 * reader's hand does.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { installLayoutHelpers } from "./layout-helpers";
import { shelf } from "./shelf-helpers";
import { measureShelf } from "./shelf-geometry";

function mockBook(
  id: number,
  contentHash: string,
  slotIndex: number,
  shelfId = 1,
  title = `Volume ${id}`,
): Book {
  return {
    id,
    contentHash,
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

/** Six hashes wide enough to vary every spine's width and height. */
const SIX = [
  "pose-seed-11",
  "pose-seed-23",
  "pose-seed-37",
  "pose-seed-41",
  "pose-seed-59",
  "pose-seed-67",
];

function row(hashes: string[] = SIX): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0)],
    books: hashes.map((hash, index) =>
      mockBook(index + 1, hash, index, 1, `Volume ${index + 1}`),
    ),
    spine: { queueStartPaused: true },
  };
}

/** A three-band pile and one standing book: a pile the drawn case can hold. */
function pile(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    spine: { queueStartPaused: true },
    books: [
      mockBook(1, "pile-a", 0, 1, "Alpha"),
      mockBook(2, "pile-b", 1, 1, "Beta"),
      mockBook(3, "pile-c", 2, 1, "Gamma"),
      mockBook(4, "pile-d", 3, 1, "Delta"),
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
  await page
    .locator('[data-testid="spine"], [data-testid="stack"]')
    .first()
    .waitFor();
  await page.waitForTimeout(120);
}

/** The wall's one global Edit pill (there is no per-case plate any more). */
function editPlate(page: Page, _shelfId?: number) {
  void _shelfId;
  return page.getByTestId("shelf-edit");
}

function shelfSection(page: Page, shelfId = 1) {
  return page.locator(`section[data-shelf-id="${shelfId}"]`);
}

function spine(page: Page, bookId: number) {
  return page.locator(`[data-testid="spine"][data-book-id="${bookId}"]`);
}

async function enterEdit(page: Page, shelfId = 1) {
  await editPlate(page, shelfId).tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(shelfSection(page)).toHaveAttribute("data-edit-mode", "true");
}

async function storedLeans(page: Page): Promise<Record<string, number>> {
  return page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
}

/** Touch input through CDP, so pointer events carry pointerType touch. */
async function touchInput(page: Page) {
  const client = await page.context().newCDPSession(page);
  return (
    type: "touchStart" | "touchMove" | "touchEnd" | "touchCancel",
    point?: { x: number; y: number },
  ) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
}

test("the global Edit pill enters the mode and Done leaves it", async ({
  page,
}) => {
  await seed(page, row());
  const plate = editPlate(page);
  await expect(plate).toHaveCount(1);
  await expect(plate).toBeVisible();
  await expect(plate).toHaveAttribute("aria-pressed", "false");
  await expect(shelfSection(page)).not.toHaveAttribute("data-edit-mode", "true");

  await enterEdit(page);
  // No first-run help line and no section labels: the dock is one slim row
  // of actions (Decorate | Done), 60px tall — shelf structure lives on the
  // cases themselves now (empty-shelf trash, "+ Add shelf" below the last).
  await expect(page.getByTestId("edit-shelf-prompt")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).not.toContainText(
    "EDITING THE WALL",
  );
  await expect(page.getByTestId("edit-shelf-strip")).not.toContainText(
    "SHELVES",
  );
  await expect(page.getByTestId("edit-shelf-strip")).not.toContainText(
    "Shelf I",
  );
  const dockBox = await page.getByTestId("edit-shelf-strip").boundingBox();
  expect(dockBox).not.toBeNull();
  if (!dockBox) return;
  expect(dockBox.height).toBeLessThanOrEqual(60);
  // Every case wears the brass top-edge glow while the wall is being edited.
  const glow = await shelfSection(page)
    .locator(".v4-case")
    .evaluate((element) => getComputedStyle(element).boxShadow);
  expect(glow).toContain("236, 214, 166");
  // Pill and bar are two states of one dock: never both visible.
  await expect(plate).toHaveCount(0);

  await page.getByTestId("edit-shelf-done").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toHaveCount(0);
  await expect(plate).toBeVisible();
  await expect(plate).toHaveAttribute("aria-pressed", "false");

  // Re-entry is equally quiet: no help line on any entry. Done is the way
  // out (the pill is hidden while the bar is open).
  await enterEdit(page);
  await expect(page.getByTestId("edit-shelf-prompt")).toHaveCount(0);
  await page.getByTestId("edit-shelf-done").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toHaveCount(0);

  // And after a reload.
  await page.reload();
  await page.getByTestId("spine").first().waitFor();
  await enterEdit(page);
  await expect(page.getByTestId("edit-shelf-prompt")).toHaveCount(0);
});

test("a horizontal drag leans a book live, and the angle survives a reload", async ({
  page,
}) => {
  await seed(page, row());
  await enterEdit(page);
  const target = spine(page, 2);
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height * 0.4 };
  const rowLayout = () =>
    page.evaluate(() =>
      Array.from(
        document.querySelectorAll<HTMLElement>(
          'section[data-shelf-id="1"] .spines > .spine',
        ),
      ).map((element) => ({
        id: element.dataset.bookId,
        left: element.offsetLeft,
        width: element.offsetWidth,
        marginLeft: getComputedStyle(element).marginLeft,
        marginRight: getComputedStyle(element).marginRight,
      })),
    );
  const before = await rowLayout();
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 36, y: start.y });
  await page.waitForTimeout(80);

  // Live: the angle follows the finger, and nothing opened.
  await expect(page.getByTestId("edit-hud")).toBeVisible();
  await expect(page.getByTestId("edit-hud")).toContainText("°");
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  // The drag invariant: neighbours (and the source's own layout box and
  // margins) are exactly as committed — only the source's rotation paint
  // moves, about its own foot. Margins settle at the release commit.
  expect(await rowLayout()).toEqual(before);
  const liveLean = await target.evaluate((element) =>
    parseFloat(
      (element as HTMLElement).style.getPropertyValue("--lean") || "0",
    ),
  );
  expect(Math.abs(liveLean)).toBeGreaterThan(2);

  await touch("touchEnd");
  await page.waitForTimeout(200);
  const stored = (await storedLeans(page))["2"] ?? 0;
  expect(Math.abs(stored)).toBeGreaterThan(2);
  expect(Math.abs(stored)).toBeLessThanOrEqual(10);

  // The stored angle is the painted angle, and it survives a reload.
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await page.reload();
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(200);
  const painted = await page.evaluate(() =>
    parseFloat(
      (
        document.querySelector<HTMLElement>(
          '[data-testid="spine"][data-book-id="2"]',
        )?.style.getPropertyValue("--lean") ?? "0"
      ).replace("deg", ""),
    ),
  );
  expect(painted).toBeCloseTo(stored, 0);
});

test("a still hold in Edit lifts the book visually and writes no lean", async ({
  page,
}) => {
  await seed(page, row());
  await enterEdit(page);
  const target = spine(page, 2);
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height * 0.4 };
  await touch("touchStart", start);
  await page.waitForTimeout(280);
  // Smaller Edit lift paint, present before any travel.
  await expect(target).toHaveClass(/is-pressing/);
  await touch("touchEnd");
  await page.waitForTimeout(150);
  await expect(target).not.toHaveClass(/is-pressing/);
  // Release without travel stores nothing.
  expect(await storedLeans(page)).toEqual({});
});

test("a tap in Edit mode opens nothing and writes nothing", async ({ page }) => {
  await seed(page, row());
  await enterEdit(page);
  await spine(page, 1).tap();
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  await page.waitForTimeout(120);
  expect(await storedLeans(page)).toEqual({});
  await expect(shelfSection(page)).toHaveAttribute("data-edit-mode", "true");
});

test("a lying band turns with a horizontal drag and holds its slide", async ({
  page,
}) => {
  await seed(page, pile());
  await enterEdit(page);
  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const box = await band.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const widthBefore = Number(
    await page.getByTestId("stack").getAttribute("data-stack-width"),
  );

  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 40, y: start.y + 20 });
  await page.waitForTimeout(100);
  const hud = page.getByTestId("edit-hud");
  await expect(hud).toBeVisible();
  await expect(hud).toContainText("°");
  // The live turn paints inside the committed footprint: the pile's box
  // does not resize mid-drag, so no neighbour shifts before the commit.
  const widthLive = Number(
    await page.getByTestId("stack").getAttribute("data-stack-width"),
  );
  expect(widthLive).toBe(widthBefore);
  // Mid-turn there is no ghost in Edit: the band poses in its pile and its
  // lettering rides the posed band, exactly once.
  const live = await page.evaluate(() => ({
    ghosts: document.querySelectorAll(
      '[data-testid="stack-band-drag-ghost"]',
    ).length,
    beta: Array.from(document.querySelectorAll("text")).filter(
      (node) => node.textContent === "BETA",
    ).length,
    bandTexts: Array.from(
      document.querySelector(
        '[data-testid="stack-band"][data-book-id="2"]',
      )?.querySelectorAll("text") ?? [],
    ).map((node) => node.textContent),
  }));
  expect(live.ghosts).toBe(0);
  expect(live.beta).toBe(1);
  expect(live.bandTexts).toContain("BETA");

  await touch("touchEnd");
  await page.waitForTimeout(250);
  const stacks = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  expect(stacks).toHaveLength(1);
  const bands = stacks[0].bands;
  // Order unchanged: leaning never reorders a pile.
  expect(bands.map((band: { bookId: number }) => band.bookId)).toEqual([
    1, 2, 3,
  ]);
  const moved = bands.find((band: { bookId: number }) => band.bookId === 2);
  expect(moved.yawDeg).not.toBe(-9);
  // A diagonal finger path locks to the turn: the vertical arc of the drag
  // must not be written into the slide, or the band walks out of alignment
  // while it turns (the on-device DUNE report).
  expect(moved.dxPx).toBe(0);
  expect(moved.dzPx).toBe(0);
});

/** Two bands and one standing book; the bottom band holds the layout anchor. */
function twoBandPile(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    spine: { queueStartPaused: true },
    books: [
      mockBook(1, "pile-a", 0, 1, "Alpha"),
      mockBook(2, "pile-b", 1, 1, "Beta"),
      mockBook(3, "pile-c", 2, 1, "Gamma"),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -40, dzPx: -6 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  };
}

/**
 * A band's painted centre x, from its face polygons only: the label's clip
 * polygon lives in defs and reads as a 0,0 rect, so it must not pollute the
 * union.
 */
async function bandCentreX(page: Page, bookId: number): Promise<number> {
  return page.evaluate((id) => {
    const group = document.querySelector(
      `[data-testid="stack-band"][data-book-id="${id}"]`,
    );
    if (!group) throw new Error(`no band ${id}`);
    let left = Number.POSITIVE_INFINITY;
    let right = Number.NEGATIVE_INFINITY;
    group.querySelectorAll(":scope > polygon").forEach((polygon) => {
      const rect = polygon.getBoundingClientRect();
      left = Math.min(left, rect.left);
      right = Math.max(right, rect.right);
    });
    return (left + right) / 2;
  }, bookId);
}

async function storedBands(page: Page) {
  const stacks = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  return stacks[0].bands;
}

/** Press a band and step a touch drag to (dx, dy); the caller measures mid-drag, then ends the touch. */
async function bandDrag(
  page: Page,
  bookId: number,
  dx: number,
  dy: number,
) {
  const band = page.locator(
    `[data-testid="stack-band"][data-book-id="${bookId}"]`,
  );
  const box = await band.boundingBox();
  if (!box) throw new Error(`no band box for ${bookId}`);
  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await touch("touchStart", start);
  for (let step = 1; step <= 6; step += 1) {
    await touch("touchMove", {
      x: start.x + (dx * step) / 6,
      y: start.y + (dy * step) / 6,
    });
    await page.waitForTimeout(25);
  }
  await page.waitForTimeout(100);
  return touch;
}

function expectCentreHeld(before: number, moved: number, label: string) {
  expect(Math.abs(moved - before), label).toBeLessThanOrEqual(2);
}

test("turning the top band right to the extreme holds every centre and the stored slide", async ({
  page,
}) => {
  await seed(page, twoBandPile());
  await enterEdit(page);
  const beforeTop = await bandCentreX(page, 2);
  const beforeBottom = await bandCentreX(page, 1);

  // Right, to the +45° clamp — with a downward arc, as a real turning hand
  // travels: the arc must not become a slide.
  const touch = await bandDrag(page, 2, 200, 60);
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre mid-turn right");
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre mid-turn right");
  await touch("touchEnd");
  await page.waitForTimeout(300);

  let bands = await storedBands(page);
  const turned = bands.find((band: { bookId: number }) => band.bookId === 2);
  expect(turned.yawDeg).toBe(45);
  expect(turned.dxPx).toBe(1);
  expect(turned.dzPx).toBe(4);
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre after turn right");
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre after turn right");

  // Undo restores angle and position exactly.
  const toast = page.getByTestId("undo-toast");
  await expect(toast).toBeVisible();
  await expect(toast).toHaveAttribute("aria-label", "Undo Turned a band");
  await toast.tap();
  await page.waitForTimeout(300);
  bands = await storedBands(page);
  expect(bands.find((band: { bookId: number }) => band.bookId === 2)).toMatchObject({
    yawDeg: -9,
    dxPx: 1,
    dzPx: 4,
  });
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre after undo");
});

test("turning the top band left to the extreme holds every centre and the stored slide", async ({
  page,
}) => {
  await seed(page, twoBandPile());
  await enterEdit(page);
  const beforeTop = await bandCentreX(page, 2);
  const beforeBottom = await bandCentreX(page, 1);
  const touch = await bandDrag(page, 2, -200, 40);
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre mid-turn left");
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre mid-turn left");
  await touch("touchEnd");
  await page.waitForTimeout(300);
  const bands = await storedBands(page);
  expect(bands.find((band: { bookId: number }) => band.bookId === 2)).toMatchObject({
    yawDeg: -45,
    dxPx: 1,
    dzPx: 4,
  });
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre after turn left");
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre after turn left");
});

test("turning the bottom band does not walk the pile", async ({ page }) => {
  await seed(page, twoBandPile());
  await enterEdit(page);
  const beforeBottom = await bandCentreX(page, 1);
  const beforeTop = await bandCentreX(page, 2);
  const touch = await bandDrag(page, 1, 200, 30);
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre mid-turn");
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre mid-turn");
  await touch("touchEnd");
  await page.waitForTimeout(300);
  const bands = await storedBands(page);
  expect(bands.find((band: { bookId: number }) => band.bookId === 1)).toMatchObject({
    yawDeg: 45,
    dxPx: -40,
    dzPx: -6,
  });
  expect(bands.find((band: { bookId: number }) => band.bookId === 2)).toMatchObject({
    yawDeg: -9,
    dxPx: 1,
    dzPx: 4,
  });
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre after turn");
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre after turn");
});

test("a vertical drag slides the band by the dragged amount and keeps its turn", async ({
  page,
}) => {
  await seed(page, twoBandPile());
  await enterEdit(page);
  const beforeTop = await bandCentreX(page, 2);
  const beforeBottom = await bandCentreX(page, 1);
  const touch = await bandDrag(page, 2, 10, 40);
  // Mid-drag the slide is exact and the neighbour has not moved.
  expect(Math.abs((await bandCentreX(page, 2)) - (beforeTop + 40))).toBeLessThanOrEqual(2);
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre mid-slide");
  await touch("touchEnd");
  await page.waitForTimeout(300);
  const bands = await storedBands(page);
  expect(bands.find((band: { bookId: number }) => band.bookId === 2)).toMatchObject({
    yawDeg: -9,
    dxPx: 41,
    dzPx: 4,
  });
  expect(Math.abs((await bandCentreX(page, 2)) - (beforeTop + 40))).toBeLessThanOrEqual(2);
  expectCentreHeld(beforeBottom, await bandCentreX(page, 1), "bottom centre after slide");
});

test("a taken-away band turn lands nothing", async ({ page }) => {
  await seed(page, twoBandPile());
  await enterEdit(page);
  const beforeTop = await bandCentreX(page, 2);
  const touch = await bandDrag(page, 2, 160, 0);
  // Same CDP session as the drag (touchCancel carries no touch points).
  await touch("touchCancel");
  await page.waitForTimeout(300);
  const bands = await storedBands(page);
  expect(bands.find((band: { bookId: number }) => band.bookId === 2)).toMatchObject({
    yawDeg: -9,
    dxPx: 1,
    dzPx: 4,
  });
  expectCentreHeld(beforeTop, await bandCentreX(page, 2), "top centre after cancel");
  await expect(page.getByTestId("undo-toast")).toHaveCount(0);
});

test("a full row clamps the drag and names the numbers", async ({ page }) => {
  const twelve = Array.from({ length: 12 }, (_, index) => `full-${index + 1}`);
  await seed(page, row(twelve));
  await enterEdit(page);
  const target = spine(page, 1);
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height * 0.4 };
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 90, y: start.y });
  await page.waitForTimeout(80);
  // The live HUD never promises more than the row can afford.
  const hudText = await page.getByTestId("edit-hud").textContent();
  const live = Math.abs(parseFloat(hudText ?? "0"));
  expect(live).toBeLessThanOrEqual(10);
  await touch("touchEnd");
  await page.waitForTimeout(250);

  const notice = page.getByTestId("move-notice");
  await expect(notice).toBeVisible();
  await expect(notice).toContainText("afford");
  await expect(notice).toContainText("Move a book or make room");

  const stored = (await storedLeans(page))["1"] ?? 0;
  expect(stored).toBeLessThan(5);
  await page.waitForTimeout(120);
  const posed = await measureShelf(page);
  expect(posed.spines.find((entry) => entry.id === 1)?.lean).toBeCloseTo(
    stored,
    0,
  );
});

/** Six books with a skull behind the second one: the books hide its pixels. */
function hiddenSkull(books = 6): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    spine: { queueStartPaused: true },
    books: Array.from({ length: books }, (_, index) =>
      mockBook(index + 1, `hidden-${index + 1}`, index, 1, `Volume ${index + 1}`),
    ),
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "skull",
        depth: "behind",
        bookId: 2,
        x: 0,
      },
    ],
  };
}

test("Edit mode selects a behind object above the books and takes it off", async ({
  page,
}) => {
  await seed(page, hiddenSkull());
  await enterEdit(page);

  // The hit box is drawn over the books at the object's own painted box, so a
  // behind object has a target even when the row hides it.
  const hit = page.getByTestId("object-hit-1");
  await expect(hit).toBeVisible();
  const above = await hit.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    const found = document.elementFromPoint(
      rect.left + rect.width / 2,
      rect.top + rect.height / 2,
    );
    return found === element || element.contains(found);
  });
  expect(above, "the hit box is the topmost element at its centre").toBe(true);

  // A tap selects it and leaves the bar open (no drag needed).
  await hit.tap();
  const bar = page.getByTestId("object-depth-control");
  await expect(bar).toBeVisible();
  await expect(bar).toContainText("skull");
  await expect(bar).toContainText("behind");
  await expect(page.getByTestId("object-depth-remove")).toBeVisible();

  await page.getByTestId("object-depth-remove").tap();
  await expect(page.getByTestId("shelf-object")).toHaveCount(0);
  await expect(bar).toHaveCount(0);
});

test("a tapped object can be moved to the board by tapping its lane", async ({
  page,
}) => {
  // Four books leave the drawn board room for the skull's own width; the
  // behind object spends none of it until the reader sends it to the board.
  await seed(page, hiddenSkull(4));
  await enterEdit(page);
  await page.getByTestId("object-hit-1").tap();
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
  await page.getByTestId("object-depth-board").tap();
  await expect(page.getByTestId("object-depth-control")).toHaveCount(0);
  await expect(page.getByTestId("shelf-object")).toHaveAttribute(
    "data-depth",
    "board",
  );
});

function twoShelves(emptySecond = false): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: 640 },
    ],
    spine: { queueStartPaused: true },
    books: [
      mockBook(1, "one-a", 0, 1, "Alpha"),
      mockBook(2, "one-b", 1, 1, "Beta"),
      ...(emptySecond
        ? []
        : [
            mockBook(3, "two-a", 0, 2, "Gamma"),
            mockBook(4, "two-b", 1, 2, "Delta"),
          ]),
    ],
  };
}

test("Edit is one wall-wide state, entered from any case and left once", async ({
  page,
}) => {
  await seed(page, twoShelves());

  // The one global pill poses every case at once.
  await editPlate(page, 2).tap();
  await expect(page.getByTestId("edit-shelf-strip")).toHaveCount(1);
  await expect(shelfSection(page, 1)).toHaveAttribute("data-edit-mode", "true");
  await expect(shelfSection(page, 2)).toHaveAttribute("data-edit-mode", "true");
  await expect(page.getByTestId("shelf-edit")).toHaveCount(0);

  // A tap on a book on either case opens nothing while the wall is posing.
  await spine(page, 1).tap();
  await spine(page, 3).tap();
  await expect(page.getByTestId("book-detail")).toHaveCount(0);

  await page.getByTestId("edit-shelf-done").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toHaveCount(0);
  await expect(shelfSection(page, 1)).not.toHaveAttribute(
    "data-edit-mode",
    "true",
  );
  await expect(shelfSection(page, 2)).not.toHaveAttribute(
    "data-edit-mode",
    "true",
  );
});

/** A spine's layout centre at 35% of its height, without its lean. */
async function layoutPoint(page: Page, id: number) {
  return page.evaluate((bookId) => {
    const element = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${bookId}"]`,
    );
    if (!element) return null;
    return window.__pocketLibraryLayout!.untransformed(element, (rect) => ({
      x: rect.left + rect.width / 2,
      y: rect.top + rect.height * 0.35,
      top: rect.top,
      height: rect.height,
    }));
  }, id);
}

test("in Edit mode a lift onto a neighbour never stacks — it leans or settles back", async ({
  page,
}) => {
  // Stacking is plain-wall only. In Edit a rising drag is a lean by its
  // sideways travel: no stack intent, no outline, no pile on release.
  await seed(page, row(SIX.slice(0, 4)));
  await enterEdit(page);
  const source = await layoutPoint(page, 1);
  const target = await layoutPoint(page, 2);
  expect(source && target).not.toBeNull();
  if (!source || !target) return;

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  // Up first, as a hand picking a book up does.
  await touch("touchMove", { x: source.x, y: source.y - 120 });
  await page.waitForTimeout(20);
  await touch("touchMove", {
    x: target.x,
    y: target.top + target.height * 0.25,
  });
  await page.waitForTimeout(20);
  // No stack promise of any kind: no pill text, no target outline.
  await expect(page.getByTestId("edit-hud")).not.toContainText("stack");
  await expect(spine(page, 2)).not.toHaveClass(/is-stack-target/);
  await touch("touchEnd");
  await page.waitForTimeout(250);

  // Both books still stand as spines; no pile was formed.
  await expect(page.getByTestId("stack")).toHaveCount(0);
  await expect(spine(page, 1)).toBeVisible();
  await expect(spine(page, 2)).toBeVisible();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("an empty case is a way into Edit and can be decorated", async ({
  page,
}) => {
  await seed(page, twoShelves(true));
  const emptyShelf = page.locator('section[data-shelf-id="2"]');
  await expect(emptyShelf).toHaveAttribute("data-testid", "empty-shelf");
  await expect(editPlate(page, 2)).toBeEnabled();

  await editPlate(page, 2).tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  await expect(emptyShelf).toHaveAttribute("data-edit-mode", "true");
  await expect(
    page.locator('[data-testid="shelf-room"]'),
  ).toHaveCount(0);
});

function removalTrash(page: Page, shelfId: number) {
  return page.locator(
    `[data-testid="shelf-remove-trash"][data-shelf-id="${shelfId}"]`,
  );
}

/** A real tap on a shelf's trash, lifted clear of the fixed Edit dock. */
async function tapTrash(page: Page, shelfId: number) {
  const trash = removalTrash(page, shelfId);
  // Scroll the trash into the clear gap below the fixed Edit dock (the
  // last case's trash sits under the dock at full scroll).
  await trash.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    const strip = document.querySelector(
      '[data-testid="edit-shelf-strip"]',
    );
    const stripBottom = strip?.getBoundingClientRect().bottom ?? 0;
    const target = Math.min(window.innerHeight - 40, stripBottom + 14);
    const delta = rect.top + rect.height / 2 - target;
    window.scrollTo({
      top: window.scrollY + delta,
      behavior: "instant",
    });
  });
  await page.waitForTimeout(150);
  // Click the exact point (no re-scroll): a locator tap would scroll the
  // trash to the viewport's foot, under the drawer's bottom edge zone.
  const box = await trash.boundingBox();
  if (!box) throw new Error("no trash box");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/** A real tap on the in-flow "+ Add shelf" button, lifted clear of the dock. */
async function tapPlus(page: Page) {
  const plus = page.getByTestId("add-shelf");
  await plus.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    const strip = document.querySelector('[data-testid="edit-shelf-strip"]');
    const stripBottom = strip?.getBoundingClientRect().bottom ?? 0;
    const target = Math.min(window.innerHeight - 40, stripBottom + 14);
    const delta = rect.top + rect.height / 2 - target;
    window.scrollTo({ top: window.scrollY + delta, behavior: "instant" });
  });
  await page.waitForTimeout(150);
  const box = await plus.boundingBox();
  if (!box) throw new Error("no add-shelf box");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/** Books and a plant, a pile, then an empty case: every held state at once. */
function removalWall(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: 640 },
      { id: 3, ordinal: 2, widthPx: 640 },
    ],
    spine: { queueStartPaused: true },
    books: [
      mockBook(1, "hold-a", 0, 1, "Alpha"),
      mockBook(2, "hold-b", 1, 1, "Beta"),
      mockBook(3, "hold-c", 2, 1, "Gamma"),
      mockBook(4, "hold-d", 3, 1, "Delta"),
      mockBook(5, "hold-e", 0, 2, "Epsilon"),
      mockBook(6, "hold-f", 1, 2, "Zeta"),
      mockBook(7, "hold-g", 2, 2, "Eta"),
    ],
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "plant",
        depth: "board",
        bookId: null,
        x: 24,
      },
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 2,
        bands: [
          { bookId: 5, position: 0, yawDeg: 12, dxPx: 0, dzPx: 0 },
          { bookId: 6, position: 1, yawDeg: -8, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
  };
}

test("Edit wears a trash only on empty shelves; one tap removes it", async ({
  page,
}) => {
  await seed(page, removalWall());
  // No trash on the plain wall.
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(0);
  await enterEdit(page);

  // The dock carries no shelf structure any more: no add/remove controls,
  // only Decorate (with its framed-picture icon) and Done.
  const strip = page.getByTestId("edit-shelf-strip");
  await expect(strip.getByTestId("add-shelf")).toHaveCount(0);
  await expect(strip.getByTestId("remove-shelf")).toHaveCount(0);
  await expect(page.getByTestId("remove-shelf")).toHaveCount(0);
  const decorate = page.getByTestId("edit-decorate");
  await expect(decorate.locator("svg")).toHaveCount(1);
  await expect(decorate).not.toContainText("\u2726");
  await expect(decorate).not.toContainText("\u25c6");
  await expect(decorate).toContainText("Decorate");

  // Shelf 1 holds books and a plant, shelf 2 a pile: neither wears a trash.
  // Shelf 3 is empty \u2014 no books, no objects, no stacks \u2014 and wears the only one.
  await expect(removalTrash(page, 1)).toHaveCount(0);
  await expect(removalTrash(page, 2)).toHaveCount(0);
  const trash = removalTrash(page, 3);
  await expect(trash).toBeVisible();
  await expect(trash.locator("svg")).toHaveCount(1);
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(1);

  // One tap deletes at once \u2014 no arming, no confirmation \u2014 and stays in Edit.
  await tapTrash(page, 3);
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "2",
  );
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(0);
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();

  // The Undo toast is the removal's only receipt \u2014 no second notice repeats
  // it \u2014 and it docks clear above the dock, never under it.
  const toast = page.getByTestId("undo-toast");
  await expect(toast).toBeVisible();
  await expect(toast).toHaveAttribute("aria-label", "Undo Removed a shelf");
  await expect(page.getByTestId("decorate-notice")).toHaveCount(0);
  const dockBox = await strip.boundingBox();
  const toastBox = await toast.boundingBox();
  expect(dockBox).not.toBeNull();
  expect(toastBox).not.toBeNull();
  if (!dockBox || !toastBox) return;
  expect(toastBox.y + toastBox.height).toBeLessThanOrEqual(dockBox.y - 8);

  // Undo brings the empty shelf (and its trash) back, still in Edit.
  await toast.tap();
  await page.waitForTimeout(220);
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "3",
  );
  // The restored case is a fresh row (new id) standing at the old place:
  // it wears the trash again.
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(1);
  await expect(page.getByTestId("shelf-remove-trash")).toBeVisible();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
});

test("the trash follows Edit mode: Done hides it, re-entering brings it back", async ({
  page,
}) => {
  await seed(page, twoShelves(true));
  await enterEdit(page);
  // Shelf 2 is empty, shelf 1 holds books: exactly one trash.
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(1);
  await expect(removalTrash(page, 2)).toBeVisible();

  await page.getByTestId("edit-shelf-done").tap();
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(0);

  await enterEdit(page);
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(1);
});

test("the only shelf wears no trash even when empty", async ({ page }) => {
  await installLayoutHelpers(page);
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0)],
    books: [],
    spine: { queueStartPaused: true },
  } satisfies MockConfig);
  await page.goto("/");
  await page.getByTestId("library-wall").waitFor();
  await page.getByTestId("empty-shelf").first().waitFor();

  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  // The backend refuses the last shelf, so the wall never offers a dead
  // trash for it \u2014 however empty it stands.
  await expect(page.getByTestId("shelf-remove-trash")).toHaveCount(0);
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "1",
  );
  await expect(page.getByTestId("undo-toast")).toHaveCount(0);
});

test("'+ Add shelf' stands below the last case in Edit only and appends there", async ({
  page,
}) => {
  await seed(page, row(SIX.slice(0, 1)));
  // Absent outside Edit: the plain wall is just shelves.
  await expect(page.getByTestId("add-shelf")).toHaveCount(0);
  await enterEdit(page);
  const plus = page.getByTestId("add-shelf");
  await expect(plus).toHaveCount(1);
  await expect(plus).toContainText("+ Add shelf");
  // It lives in the wall scroll below the cases, not in the dock.
  await expect(
    page.getByTestId("edit-shelf-strip").getByTestId("add-shelf"),
  ).toHaveCount(0);
  await plus.scrollIntoViewIfNeeded();
  const lastBox = await page
    .locator("section[data-shelf-id]")
    .last()
    .boundingBox();
  const plusBox = await plus.boundingBox();
  expect(lastBox).not.toBeNull();
  expect(plusBox).not.toBeNull();
  if (!lastBox || !plusBox) return;
  expect(plusBox.y).toBeGreaterThanOrEqual(lastBox.y + lastBox.height - 1);

  await tapPlus(page);
  await expect(page.getByTestId("shelf-window")).toHaveAttribute(
    "data-shelf-total",
    "2",
  );
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  // The Undo toast is the add's only receipt: neither the decorate notice
  // nor the App library notice repeats it.
  const toast = page.getByTestId("undo-toast");
  await expect(toast).toBeVisible();
  await expect(toast).toHaveAttribute("aria-label", "Undo Added a shelf");
  await expect(page.getByTestId("decorate-notice")).toHaveCount(0);
  await expect(page.getByTestId("library-notice")).toHaveCount(0);

  // The new case was appended after the previous last, and the one button
  // now stands below it \u2014 never one per shelf.
  await expect(page.getByTestId("add-shelf")).toHaveCount(1);
  await plus.scrollIntoViewIfNeeded();
  const newLastBox = await page
    .locator("section[data-shelf-id]")
    .last()
    .boundingBox();
  const plusAfter = await plus.boundingBox();
  expect(newLastBox).not.toBeNull();
  expect(plusAfter).not.toBeNull();
  if (!newLastBox || !plusAfter) return;
  expect(plusAfter.y).toBeGreaterThanOrEqual(
    newLastBox.y + newLastBox.height - 1,
  );

  const newCase = page.locator("section[data-shelf-id]").last();
  await expect.poll(
    async () => {
      const box = await newCase.boundingBox();
      const viewport = page.viewportSize();
      return (
        box !== null &&
        viewport !== null &&
        box.y >= 0 &&
        box.y < viewport.height
      );
    },
    { timeout: 5000 },
  ).toBe(true);
});
