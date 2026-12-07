/**
 * Leaning from the shelf itself, at true phone size, without a hold.
 *
 * The case's board carries a Lean plate. One tap enters the case's lean mode,
 * one tap chooses a book, and ‹ Upright › set the angle. These specs assert
 * the path the reader takes: the plate is visible, a tap selects instead of
 * opening, an angle persists through a reload, and a full row refuses with its
 * numbers. They also keep the old guarantees in view: a spine still lifts and
 * drags while the mode is on, and the shelf strip uses the same clamp.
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

function row(
  hashes: string[] = SIX,
  leans: Record<number, number> = {},
): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0)],
    books: hashes.map((hash, index) =>
      mockBook(index + 1, hash, index, 1, `Volume ${index + 1}`),
    ),
    spine: { queueStartPaused: true, leans },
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
  await page.waitForTimeout(100);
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
  return page.locator(
    `[data-testid="spine"][data-book-id="${bookId}"]`,
  );
}

async function enterLean(page: Page, shelfId = 1) {
  await leanPlate(page, shelfId).tap();
  await expect(page.getByTestId("lean-shelf-strip")).toBeVisible();
}

async function storedLeans(page: Page): Promise<Record<string, number>> {
  return page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
}

test("the shelf's Lean plate is visible and enters lean mode with one tap", async ({
  page,
}) => {
  await seed(page, row());

  const plate = leanPlate(page);
  await expect(plate).toBeVisible();
  await expect(plate).toHaveAttribute("aria-pressed", "false");
  await expect(shelfSection(page)).not.toHaveAttribute("data-lean-mode", "true");

  await enterLean(page);
  await expect(page.getByTestId("lean-shelf-prompt")).toBeVisible();
  await expect(page.getByTestId("lean-shelf-prompt")).toContainText(
    "Tap a book",
  );
  await expect(plate).toHaveAttribute("aria-pressed", "true");
  await expect(shelfSection(page)).toHaveAttribute("data-lean-mode", "true");

  // The same plate leaves the mode, and the strip goes with it.
  await plate.tap();
  await expect(page.getByTestId("lean-shelf-strip")).toHaveCount(0);
  await expect(plate).toHaveAttribute("aria-pressed", "false");

  // Done also leaves, without reopening anything.
  await enterLean(page);
  await page.getByTestId("lean-shelf-done").tap();
  await expect(page.getByTestId("lean-shelf-strip")).toHaveCount(0);
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
});

test("one tap chooses a leaning book instead of opening it", async ({
  page,
}) => {
  await seed(page, row(SIX, { 1: 6 }));
  await enterLean(page);

  await spine(page, 1).tap();

  // A tap selects. The book stays on the shelf; nothing opens over it.
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  await expect(spine(page, 1)).toHaveAttribute("data-lean-selected", "true");
  await expect(page.getByTestId("lean-shelf-book")).toHaveText("Volume 1");
  // The strip shows the book's stored pose, not the previous book's answer.
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("+6°");
});

test("one tap sets the angle, and it survives a reload and a re-render", async ({
  page,
}) => {
  await seed(page, row());
  await enterLean(page);
  await spine(page, 1).tap();
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("Upright");
  // With no reader pose the row may still scatter a lean onto a book with a
  // taller neighbour; clearing a pose must return to that row default.
  const scatter =
    (await measureShelf(page)).spines.find((entry) => entry.id === 1)?.lean ??
    0;

  await page.getByTestId("lean-shelf-right").tap();
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("+1°");
  await page.getByTestId("lean-shelf-right").tap();
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("+2°");

  // The stored pose is the angle the row paints, not a requested one.
  expect((await storedLeans(page))["1"]).toBe(2);
  const posed = await measureShelf(page);
  expect(posed.spines.find((entry) => entry.id === 1)?.lean).toBeCloseTo(2, 1);

  // Leaving the mode and choosing the book again is a re-render of the strip:
  // it reads the pose back from the wall, not from its own old step.
  await page.getByTestId("lean-shelf-done").tap();
  await expect(page.getByTestId("lean-shelf-strip")).toHaveCount(0);
  await enterLean(page);
  await spine(page, 1).tap();
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("+2°");

  // A full reload re-reads the book_pose side table before the row is posed.
  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(120);
  expect(
    (await measureShelf(page)).spines.find((entry) => entry.id === 1)?.lean,
  ).toBeCloseTo(2, 1);
  await enterLean(page);
  await spine(page, 1).tap();
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("+2°");

  // Upright clears the pose and the row returns the book to its default pose.
  await page.getByTestId("lean-shelf-reset").tap();
  await expect(page.getByTestId("lean-shelf-value")).toHaveText("Upright");
  expect((await storedLeans(page))["1"]).toBeUndefined();
  await page.waitForTimeout(80);
  expect(
    (await measureShelf(page)).spines.find((entry) => entry.id === 1)?.lean,
  ).toBeCloseTo(scatter, 1);
});

test("a full row refuses from the shelf strip, with its numbers", async ({
  page,
}) => {
  const twelve = Array.from({ length: 12 }, (_, index) => `full-${index + 1}`);
  await seed(page, row(twelve));
  await enterLean(page);
  await spine(page, 1).tap();

  const note = page.getByTestId("lean-shelf-note");
  for (let tap = 0; tap < 12; tap += 1) {
    await page.getByTestId("lean-shelf-right").tap();
    await page.waitForTimeout(60);
    if ((await note.count()) > 0) break;
  }

  await expect(note).toBeVisible();
  await expect(note).toContainText("move a book or make room");
  await expect(note).toContainText("needs");
  await expect(note).toContainText("has");

  // What was stored is exactly what the row paints: never a bigger angle.
  const applied = (await storedLeans(page))["1"] ?? 0;
  expect(applied).toBeLessThan(5);
  await expect(page.getByTestId("lean-shelf-value")).toHaveText(
    applied === 0 ? "Upright" : `+${Math.abs(applied)}°`,
  );
  await page.waitForTimeout(80);
  const posed = await measureShelf(page);
  expect(posed.spines.find((entry) => entry.id === 1)?.lean).toBeCloseTo(
    applied,
    0,
  );
});

test("lean mode keeps the drag: a long press still lifts the book", async ({
  page,
}) => {
  await seed(page, row());
  await enterLean(page);

  const box = await page.evaluate(() => {
    const element = document.querySelector<HTMLElement>(
      '[data-testid="spine"][data-book-id="1"]',
    );
    if (!element) throw new Error("book 1 is missing");
    const rect = window.__pocketLibraryLayout!.untransformed(
      element,
      (candidate) => candidate,
    );
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  });
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  await page.waitForTimeout(460);
  await expect(page.getByTestId("spine-drag-ghost")).toBeVisible();
  // The shelf strip steps aside for the drag strip while a book is lifted.
  await expect(page.getByTestId("lean-shelf-strip")).toHaveCount(0);
  await expect(page.getByTestId("lean-strip")).toBeVisible();

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await page.waitForTimeout(220);
  // The release is a drag, not a selection: no book opened, mode still on.
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  await expect(page.getByTestId("lean-shelf-strip")).toBeVisible();
});
