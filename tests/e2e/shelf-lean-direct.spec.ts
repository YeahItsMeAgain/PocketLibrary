/**
 * Leaning from the shelf itself, at true phone size, with no hold and no
 * book-panel detour.
 *
 * A tap on the case's Lean plate enters the mode; the book itself is then the
 * control. A standing book is dragged left/right to lean; a lying band is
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

/** The Lean plate on one case's board. */
function leanPlate(page: Page, shelfId = 1) {
  return page.locator(
    `[data-testid="shelf-lean"][data-shelf-id="${shelfId}"]`,
  );
}

function shelfSection(page: Page, shelfId = 1) {
  return page.locator(`section[data-shelf-id="${shelfId}"]`);
}

function spine(page: Page, bookId: number) {
  return page.locator(`[data-testid="spine"][data-book-id="${bookId}"]`);
}

async function enterLean(page: Page, shelfId = 1) {
  await leanPlate(page, shelfId).tap();
  await expect(page.getByTestId("lean-shelf-strip")).toBeVisible();
  await expect(shelfSection(page)).toHaveAttribute("data-lean-mode", "true");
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
    type: "touchStart" | "touchMove" | "touchEnd",
    point?: { x: number; y: number },
  ) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
}

test("the shelf's Lean plate enters the mode and Done leaves it", async ({
  page,
}) => {
  await seed(page, row());
  const plate = leanPlate(page);
  await expect(plate).toBeVisible();
  await expect(plate).toHaveAttribute("aria-pressed", "false");
  await expect(shelfSection(page)).not.toHaveAttribute("data-lean-mode", "true");

  await enterLean(page);
  await expect(page.getByTestId("lean-shelf-prompt")).toContainText(
    "Drag a book",
  );
  await expect(plate).toHaveAttribute("aria-pressed", "true");

  await page.getByTestId("lean-shelf-done").tap();
  await expect(page.getByTestId("lean-shelf-strip")).toHaveCount(0);
  await expect(plate).toHaveAttribute("aria-pressed", "false");

  // The plate itself leaves the mode too. The prompt was a first-run lesson:
  // the second entry shows the mode name and Done, not the instructions.
  await enterLean(page);
  await expect(page.getByTestId("lean-shelf-prompt")).toHaveCount(0);
  await plate.tap();
  await expect(page.getByTestId("lean-shelf-strip")).toHaveCount(0);

  // The lesson stays learned after a reload.
  await page.reload();
  await page.getByTestId("spine").first().waitFor();
  await enterLean(page);
  await expect(page.getByTestId("lean-shelf-prompt")).toHaveCount(0);
});

test("a horizontal drag leans a book live, and the angle survives a reload", async ({
  page,
}) => {
  await seed(page, row());
  await enterLean(page);
  const target = spine(page, 2);
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  const touch = await touchInput(page);
  const start = { x: box.x + box.width / 2, y: box.y + box.height * 0.4 };
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 36, y: start.y });
  await page.waitForTimeout(80);

  // Live: the angle follows the finger, and nothing opened.
  await expect(page.getByTestId("lean-hud")).toBeVisible();
  await expect(page.getByTestId("lean-hud")).toContainText("°");
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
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
  await expect(page.getByTestId("lean-shelf-strip")).toBeVisible();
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

test("a tap in lean mode opens nothing and writes nothing", async ({ page }) => {
  await seed(page, row());
  await enterLean(page);
  await spine(page, 1).tap();
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  await page.waitForTimeout(120);
  expect(await storedLeans(page)).toEqual({});
  await expect(shelfSection(page)).toHaveAttribute("data-lean-mode", "true");
});

test("a lying band turns with a horizontal drag and slides with a vertical one", async ({
  page,
}) => {
  await seed(page, pile());
  await enterLean(page);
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
  const hud = page.getByTestId("lean-hud");
  await expect(hud).toBeVisible();
  await expect(hud).toContainText("°");
  // The live turn changes the pile's footprint, so the preview is real.
  const widthLive = Number(
    await page.getByTestId("stack").getAttribute("data-stack-width"),
  );
  expect(widthLive).not.toBe(widthBefore);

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
  expect(moved.dxPx).toBeGreaterThan(0);
});

test("a full row clamps the drag and names the numbers", async ({ page }) => {
  const twelve = Array.from({ length: 12 }, (_, index) => `full-${index + 1}`);
  await seed(page, row(twelve));
  await enterLean(page);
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
  const hudText = await page.getByTestId("lean-hud").textContent();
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
