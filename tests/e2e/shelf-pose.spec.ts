/**
 * A reader-set per-book lean, at true phone size.
 *
 * The reader owns the angle; the row only clamps. These specs assert what the
 * reader can see: the layout box never grows, no spine paints over a neighbour
 * (inward-facing pairs included), the foot stays on the board, the angle
 * survives a reload and a move, and a refusal says how much room there was.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { installLayoutHelpers } from "./layout-helpers";
import { shelf } from "./shelf-helpers";
import {
  assertPosedRowGeometry,
  measureShelf,
  spineTransitions,
} from "./shelf-geometry";

function mockBook(
  id: number,
  contentHash: string,
  slotIndex: number,
  shelfId = 1,
): Book {
  return {
    id,
    contentHash,
    format: "epub",
    title: `Volume ${id}`,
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
}

/** Six books hashes wide enough to vary every spine's width and height. */
const SIX = [
  "pose-seed-11",
  "pose-seed-23",
  "pose-seed-37",
  "pose-seed-41",
  "pose-seed-59",
  "pose-seed-67",
];

function sixBooks(leans: Record<number, number> = {}): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0)],
    books: SIX.map((hash, index) => mockBook(index + 1, hash, index)),
    spine: { queueStartPaused: true, leans },
  };
}

test("the layout box never grows, whatever angle the reader asks for", async ({
  page,
}) => {
  await seed(page, sixBooks({ 1: 10, 2: -10, 3: 8, 4: -8, 5: 6, 6: -6 }));
  await page.waitForTimeout(120);

  const row = await measureShelf(page);
  expect(row.spines).toHaveLength(SIX.length);
  assertPosedRowGeometry(row);

  // Every spine keeps the width it declares; only margins and paint differ.
  for (const spine of row.spines) {
    expect(spine.offsetWidth, `book ${spine.id} keeps its width`).toBe(
      spine.declaredWidth,
    );
  }
  // A lean reserves its wedge on the lean side and nothing on the other.
  for (const spine of row.spines) {
    if (Math.abs(spine.lean) < 0.01) continue;
    if (spine.lean > 0) {
      expect(spine.marginRight).toBeGreaterThan(0);
      expect(spine.marginLeft).toBe(0);
    } else {
      expect(spine.marginLeft).toBeGreaterThan(0);
      expect(spine.marginRight).toBe(0);
    }
  }
});

test("a 30-seed sweep never paints one spine over another", async ({ page }) => {
  await seed(page, sixBooks());
  for (let seedIndex = 0; seedIndex < 30; seedIndex += 1) {
    // Alternate the direction so adjacent pairs lean toward each other on
    // every other seed: those share one gap, which may hold both wedges.
    const leans: Record<number, number> = {};
    for (let book = 1; book <= SIX.length; book += 1) {
      const magnitude = ((seedIndex * 3 + book * 2) % 10) + 1;
      leans[book] = (seedIndex + book) % 2 === 0 ? magnitude : -magnitude;
    }
    // Write through the mock's persistence seam, exactly where a reader's pose
    // lands, then reload so the row plans from the stored angles.
    await page.evaluate((next) => {
      window.localStorage.setItem(
        "pocketlibrary.mock.bookLeans",
        JSON.stringify(next),
      );
    }, leans);
    await page.reload();
    await page.getByTestId("library-wall").waitFor();
    await page.waitForTimeout(40);

    const row = await measureShelf(page);
    assertPosedRowGeometry(row);
    for (const spine of row.spines) {
      if (spine.width >= spine.declaredWidth - 0.5) {
        expect(spine.offsetWidth).toBe(spine.declaredWidth);
      }
    }
  }
});

test("an unposed library renders a byte-identical row", async ({ page }) => {
  await seed(page, sixBooks());
  await page.waitForTimeout(80);
  const first = await measureShelf(page);
  const used = first.spines.reduce(
    (sum, spine) =>
      sum + spine.width + spine.marginLeft + spine.marginRight,
    0,
  );

  // The scatter may reserve wedges; what must not change is the *declared*
  // row width. A pose layer that silently widened a spine would move this.
  const declared = first.spines.reduce(
    (sum, spine) => sum + spine.declaredWidth,
    0,
  );
  expect(declared).toBe(first.spines.reduce((sum, spine) => sum + spine.width, 0));
  expect(used).toBeLessThanOrEqual(first.stripWidth + 0.5);

  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  await page.waitForTimeout(80);
  const second = await measureShelf(page);
  expect(second.spines.map((spine) => spine.width)).toEqual(
    first.spines.map((spine) => spine.width),
  );
  expect(second.spines.map((spine) => spine.lean)).toEqual(
    first.spines.map((spine) => spine.lean),
  );
});

test("a lean set in the panel survives a reload", async ({ page }) => {
  await seed(page, sixBooks());

  await page.getByTestId("spine").first().tap();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  const value = page.getByTestId("detail-lean-value");
  await expect(value).toHaveText("Upright");

  await page.getByTestId("detail-lean-right").tap();
  await expect(value).toHaveText("+1°");

  const stored = await page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
  expect(stored["1"]).toBe(1);

  await page.getByTestId("detail-back").tap();
  await page.waitForTimeout(60);
  const posed = await measureShelf(page);
  expect(posed.spines.find((spine) => spine.id === 1)?.lean).toBeCloseTo(1, 1);

  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  await page.waitForTimeout(80);
  expect(
    (await measureShelf(page)).spines.find((spine) => spine.id === 1)?.lean,
  ).toBeCloseTo(1, 1);

  // Clearing the pose returns the book to upright and leaves no row behind.
  await page.getByTestId("spine").first().tap();
  await page.getByTestId("detail-lean-reset").tap();
  await expect(page.getByTestId("detail-lean-value")).toHaveText("Upright");
  const cleared = await page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
  expect(cleared["1"]).toBeUndefined();
});

test("a lean is a property of the binding, so it renders on any shelf", async ({
  page,
}) => {
  // Book 1 is posed and sits on the second case; the pose is stored against
  // the book, not the shelf, so the second row is the one that leans.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      shelf(1, 0, 384),
      shelf(2, 1, 384),
    ],
    books: [
      mockBook(1, SIX[0], 0, 2),
      mockBook(2, SIX[1], 1, 2),
      mockBook(3, SIX[2], 0, 1),
      mockBook(4, SIX[3], 1, 1),
    ],
    spine: { queueStartPaused: true, leans: { 1: 6 } },
  });
  await page.waitForTimeout(100);

  const first = await measureShelf(page, 1);
  expect(first.spines.find((spine) => spine.id === 1)).toBeUndefined();
  const second = await measureShelf(page, 2);
  const posed = second.spines.find((spine) => spine.id === 1);
  expect(posed?.lean).toBeGreaterThan(0);
  assertPosedRowGeometry(second);

  // And the mock carries the signed angle as a property of the binding.
  const stored = await page.evaluate(
    () =>
      (
        window as unknown as {
          __POCKETLIBRARY_BOOK_LEANS__?: Record<number, number>;
        }
      ).__POCKETLIBRARY_BOOK_LEANS__,
  );
  expect(stored?.[1]).toBe(6);
});

test("a full row refuses honestly and stores only the angle it can render", async ({
  page,
}) => {
  const twelve = Array.from({ length: 12 }, (_, index) => index + 1);
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [shelf(1, 0)],
    books: twelve.map((id) => mockBook(id, `full-${id}`, id - 1)),
    spine: { queueStartPaused: true },
  });

  await page.getByTestId("spine").first().tap();
  const value = page.getByTestId("detail-lean-value");
  const note = page.getByTestId("detail-lean-note");
  // Ask for more than a full row can afford, one degree at a time, until the
  // row says what it could not give.
  for (let tap = 0; tap < 12; tap += 1) {
    await page.getByTestId("detail-lean-right").tap();
    await page.waitForTimeout(60);
    if ((await note.count()) > 0) break;
  }

  await expect(note).toBeVisible();
  await expect(note).toContainText("move a book or make room");
  await expect(note).toContainText("needs");
  await expect(note).toContainText("has");

  // What was stored is exactly what the row renders: never a bigger angle.
  const stored = await page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
  const applied = stored["1"] ?? 0;
  expect(applied).toBeLessThan(5);
  await expect(value).toHaveText(
    applied === 0 ? "Upright" : `+${Math.abs(applied)}°`,
  );
});

test("a reduced-motion reader gets the pose with no transition", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await seed(page, sixBooks());

  await page.getByTestId("spine").first().tap();
  await page.getByTestId("detail-lean-right").tap();
  await page.waitForTimeout(20);

  const animating = await spineTransitions(page);
  expect(
    animating.filter(
      (entry) =>
        entry.kind === "Animation" ||
        (entry.kind === "CSSTransition" &&
          entry.transitionProperty === "transform"),
    ),
    "the pose write never animates the row",
  ).toHaveLength(0);

  await page.getByTestId("detail-back").tap();
  await page.waitForTimeout(60);
  const row = await measureShelf(page);
  expect(row.spines.find((spine) => spine.id === 1)?.lean).toBeCloseTo(1, 1);
});

test("a lifted hand can set the lean from the drag strip, before the drop", async ({
  page,
}) => {
  await seed(page, sixBooks());
  await page.waitForTimeout(120);

  // Lift book 1: the existing long-press drag, no new gesture.
  const box = await page.evaluate(() => {
    const spine = document.querySelector<HTMLElement>(
      '[data-testid="spine"][data-book-id="1"]',
    );
    if (!spine) throw new Error("book 1 is missing");
    const rect = window.__pocketLibraryLayout!.untransformed(
      spine,
      (candidate) => candidate,
    );
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  });
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  await page.waitForTimeout(460);
  await expect(page.getByTestId("spine-drag-ghost")).toBeVisible();

  // The strip appears with the lift and shows the stored pose.
  const strip = page.getByTestId("lean-strip");
  await expect(strip).toBeVisible();
  await expect(page.getByTestId("lean-strip-value")).toHaveText("Upright");

  // Two degrees right, committed one at a time while the finger still holds
  // the book: each step builds on the angle the last one stored.
  await page.getByTestId("lean-strip-right").tap();
  await expect(page.getByTestId("lean-strip-value")).toHaveText("+1°");
  await page.getByTestId("lean-strip-right").tap();
  await expect(page.getByTestId("lean-strip-value")).toHaveText("+2°");

  // What the strip stored is what the mock keeps, before the drop.
  const stored = await page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.bookLeans");
    return raw ? (JSON.parse(raw) as Record<string, number>) : {};
  });
  expect(stored["1"]).toBe(2);

  // The strip goes with the ghost, and the pose survives the drop.
  await page.mouse.up();
  await expect(page.getByTestId("lean-strip")).toHaveCount(0);
  await page.waitForTimeout(120);
  const row = await measureShelf(page);
  expect(row.spines.find((spine) => spine.id === 1)?.lean).toBeCloseTo(2, 1);
});
