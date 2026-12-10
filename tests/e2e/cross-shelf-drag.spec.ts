import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { shelf as mockShelf } from "./shelf-helpers";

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

async function seed(page: Page, config: MockConfig) {
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, config);
  await page.goto("/");
}

function spine(page: Page, title: string) {
  return page.locator(`[data-testid="spine"]`, { hasText: title }).first();
}

async function shelfSpines(page: Page, shelfId: number) {
  return page
    .locator(`section[data-shelf-id="${shelfId}"]`)
    .getByTestId("spine")
    .allTextContents();
}

/** Touch input through CDP, so pointer events carry pointerType "touch". */
async function touchInput(page: Page) {
  const client = await page.context().newCDPSession(page);
  return (type: "touchStart" | "touchMove" | "touchEnd", point?: {
    x: number;
    y: number;
  }) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
}

const twoShelves: MockConfig = {
  state: "ready",
  folderName: "PocketLibrary",
  shelves: [mockShelf(1, 0), mockShelf(2, 1)],
  books: [
    mockBook(1, "Alpha", 1, 0),
    mockBook(2, "Beta", 1, 1),
    mockBook(3, "Gamma", 2, 0),
    mockBook(4, "Delta", 2, 1),
  ],
};

test("a direct touch drag onto the next shelf lands the book", async ({
  page,
}) => {
  await seed(page, twoShelves);
  await expect(page.getByTestId("spine")).toHaveCount(4);

  const alphaBox = await spine(page, "Alpha").boundingBox();
  const secondShelf = page.locator('section[data-shelf-id="2"]');
  const secondBox = await secondShelf.boundingBox();
  expect(alphaBox).not.toBeNull();
  expect(secondBox).not.toBeNull();
  if (!alphaBox || !secondBox) return;

  const start = {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  };
  // Stay above the bottom edge zone so this is a plain drop, not auto-scroll.
  const target = { x: secondBox.x + secondBox.width / 2, y: secondBox.y + 80 };
  const touch = await touchInput(page);

  await touch("touchStart", start);
  // A direct sideways nudge lifts the book; there is no hold gesture now.
  await touch("touchMove", { x: start.x + 10, y: start.y });
  await page.waitForTimeout(20);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);

  // Straight down onto the shelf below. No circling over the destination.
  const midpoint = { x: start.x, y: (start.y + target.y) / 2 };
  await touch("touchMove", midpoint);
  await page.waitForTimeout(20);
  await touch("touchMove", target);
  await page.waitForTimeout(20);
  await touch("touchEnd");

  await expect(secondShelf.getByTestId("spine")).toHaveCount(3);
  expect(await shelfSpines(page, 2)).toContain("Alpha");
  expect(await shelfSpines(page, 1)).toEqual(["Beta"]);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("a touch swipe that starts on a spine still scrolls the wall", async ({
  page,
}) => {
  await seed(page, twoShelves);
  await expect(page.getByTestId("spine")).toHaveCount(4);

  const alphaBox = await spine(page, "Alpha").boundingBox();
  expect(alphaBox).not.toBeNull();
  if (!alphaBox) return;
  const touch = await touchInput(page);
  const start = {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  };

  // Start scrolled down so a downward swipe has somewhere to scroll to.
  await page.evaluate(() => window.scrollTo(0, 200));
  await page.waitForTimeout(100);
  const beforeY = await page.evaluate(() => window.scrollY);
  const alphaBox2 = await spine(page, "Alpha").boundingBox();
  expect(alphaBox2).not.toBeNull();
  if (!alphaBox2) return;
  const start2 = {
    x: alphaBox2.x + alphaBox2.width / 2,
    y: alphaBox2.y + alphaBox2.height / 2,
  };
  await touch("touchStart", start2);
  // Move before the long-press timer, as a scroll gesture would. Downward
  // is the deterministic scroll case: an upward drag from a spine is the
  // deliberate stack-lift path by design (rising travel lifts), so the
  // browser-latch race there is not what this expectation pins.
  for (let step = 1; step <= 6; step += 1) {
    await page.waitForTimeout(20);
    await touch("touchMove", { x: start2.x, y: start2.y + step * 40 });
  }
  await touch("touchEnd");

  await expect
    .poll(() => page.evaluate(() => window.scrollY), {
      message: "swiping from a spine scrolls the wall, it does not lift a book",
      timeout: 2000,
    })
    .toBeLessThan(beforeY);
  expect(await shelfSpines(page, 1)).toEqual(["Alpha", "Beta"]);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(0);
});

/** Hold a still finger past the 200 ms press hold (the lift locks scroll),
 * then travel in steps to `target`, sampling `onMid` halfway. No sideways
 * nudge: the travel is the reader's own path. */
async function holdDrag(
  page: Page,
  touch: Awaited<ReturnType<typeof touchInput>>,
  start: { x: number; y: number },
  target: { x: number; y: number },
  onMid?: () => Promise<void>,
  onLift?: () => Promise<void>,
) {
  await touch("touchStart", start);
  await page.waitForTimeout(280);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);
  if (onLift) await onLift();
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: start.x + ((target.x - start.x) * step) / steps,
      y: start.y + ((target.y - start.y) * step) / steps,
    });
    await page.waitForTimeout(16);
    if (step === steps / 2 && onMid) await onMid();
  }
}

test("hold then vertical drag to the shelf below commits, and the wall never scrolls", async ({
  page,
}) => {
  await seed(page, twoShelves);
  const alphaBox = await spine(page, "Alpha").boundingBox();
  const secondBox = await page.locator('section[data-shelf-id="2"]').boundingBox();
  expect(alphaBox && secondBox).not.toBeNull();
  if (!alphaBox || !secondBox) return;
  const start = {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  };
  const target = { x: start.x, y: secondBox.y + 80 };
  const touch = await touchInput(page);
  let scrollMidDrag: number | null = null;
  await holdDrag(page, touch, start, target, async () => {
    scrollMidDrag = await page.evaluate(() => window.scrollY);
  });
  expect(scrollMidDrag).toBe(0);
  await touch("touchEnd");

  const secondShelf = page.locator('section[data-shelf-id="2"]');
  await expect(secondShelf.getByTestId("spine")).toHaveCount(3);
  expect(await shelfSpines(page, 2)).toContain("Alpha");
  expect(await shelfSpines(page, 1)).toEqual(["Beta"]);
  expect(await page.evaluate(() => window.scrollY)).toBe(0);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("hold then vertical drag up to the shelf above commits", async ({ page }) => {
  await seed(page, twoShelves);
  const gammaBox = await spine(page, "Gamma").boundingBox();
  const firstBox = await page.locator('section[data-shelf-id="1"]').boundingBox();
  expect(gammaBox && firstBox).not.toBeNull();
  if (!gammaBox || !firstBox) return;
  const start = {
    x: gammaBox.x + gammaBox.width / 2,
    y: gammaBox.y + gammaBox.height / 2,
  };
  const target = { x: start.x, y: firstBox.y + 80 };
  const touch = await touchInput(page);
  let scrollAtLift: number | null = null;
  let scrollMidDrag: number | null = null;
  await holdDrag(
    page,
    touch,
    start,
    target,
    async () => {
      scrollMidDrag = await page.evaluate(() => window.scrollY);
    },
    async () => {
      scrollAtLift = await page.evaluate(() => window.scrollY);
    },
  );
  // The wall did not scroll under the finger during the held drag: any
  // drift from the lift-time position is scroll anchoring on re-render
  // (a few px), never a scroll gesture (which would be 100s of px).
  expect(Math.abs((scrollMidDrag ?? 0) - (scrollAtLift ?? 0))).toBeLessThanOrEqual(6);
  await touch("touchEnd");

  expect(await shelfSpines(page, 1)).toContain("Gamma");
  expect(await shelfSpines(page, 2)).toEqual(["Delta"]);
});

test("hold-lift dwell at the bottom edge auto-scrolls to a below-fold shelf and commits there", async ({
  page,
}) => {
  const fourShelves: MockConfig = {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0), mockShelf(2, 1), mockShelf(3, 2), mockShelf(4, 3)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 2, 0),
      mockBook(4, "Delta", 2, 1),
      mockBook(5, "Epsilon", 3, 0),
      mockBook(6, "Zeta", 3, 1),
      mockBook(7, "Eta", 4, 0),
      mockBook(8, "Theta", 4, 1),
    ],
  };
  await seed(page, fourShelves);
  await expect(page.getByTestId("spine")).toHaveCount(8);
  const alphaBox = await spine(page, "Alpha").boundingBox();
  expect(alphaBox).not.toBeNull();
  if (!alphaBox) return;
  const start = {
    x: alphaBox.x + alphaBox.width / 2,
    y: alphaBox.y + alphaBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", start);
  await page.waitForTimeout(280);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);
  expect(await page.evaluate(() => window.scrollY)).toBe(0);

  // Travel to the bottom edge (inside the 64 px auto-scroll zone of the
  // 844 px-tall default viewport) and dwell: the wall must scroll under
  // the held finger until shelf 3 reaches the release point.
  const edge = { x: start.x, y: 830 };
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: start.x,
      y: start.y + ((edge.y - start.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  await expect
    .poll(() => page.evaluate(() => window.scrollY), { timeout: 8000 })
    .toBeGreaterThan(0);
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const el = document.querySelector('section[data-shelf-id="3"]');
          const r = el?.getBoundingClientRect();
          return r ? r.top <= 830 && 830 <= r.bottom : false;
        }),
      { timeout: 8000 },
    )
    .toBe(true);
  const scrolledY = await page.evaluate(() => window.scrollY);
  expect(scrolledY).toBeGreaterThan(0);
  await touch("touchEnd");

  expect(await shelfSpines(page, 3)).toContain("Alpha");
  expect(await shelfSpines(page, 1)).toEqual(["Beta"]);
});

test("an immediate downward swipe from a spine still scrolls, a quick tap still opens", async ({
  page,
}) => {
  await seed(page, twoShelves);
  await expect(page.getByTestId("spine")).toHaveCount(4);
  await page.evaluate(() => window.scrollBy(0, 120));
  await page.waitForTimeout(100);
  const beforeY = await page.evaluate(() => window.scrollY);
  const gammaBox = await spine(page, "Gamma").boundingBox();
  expect(gammaBox).not.toBeNull();
  if (!gammaBox) return;
  const start = {
    x: gammaBox.x + gammaBox.width / 2,
    y: gammaBox.y + gammaBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", start);
  for (let step = 1; step <= 6; step += 1) {
    await page.waitForTimeout(16);
    await touch("touchMove", { x: start.x, y: start.y + step * 30 });
  }
  await touch("touchEnd");
  await expect
    .poll(() => page.evaluate(() => window.scrollY), { timeout: 2000 })
    .toBeLessThan(beforeY);
  expect(await shelfSpines(page, 2)).toEqual(["Gamma", "Delta"]);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(0);

  const alphaBox = await spine(page, "Alpha").boundingBox();
  expect(alphaBox).not.toBeNull();
  if (!alphaBox) return;
  await page
    .locator('[data-testid="spine"]', { hasText: "Alpha" })
    .first()
    .tap();
  await expect(page.getByTestId("book-detail")).toBeVisible();
});

/** The owner's shelf plus a target shelf: Killing Kate upright, Ready
 * Player One leaning, The Collector, Rock Paper Scissors leaning. */
const ownersGapShelf: MockConfig = {
  state: "ready",
  folderName: "PocketLibrary",
  shelves: [mockShelf(1, 0, 352), mockShelf(2, 1, 352)],
  books: [
    { ...mockBook(1, "Killing Kate", 1, 0), leanDeg: 0 },
    { ...mockBook(2, "Ready Player One", 1, 1), leanDeg: 8 },
    { ...mockBook(3, "The Collector", 1, 2), leanDeg: 0 },
    { ...mockBook(4, "Rock Paper Scissors", 1, 3), leanDeg: -8 },
    mockBook(5, "Gamma", 2, 0),
  ],
};

/** Layout gaps between shelf 1's row items (spines and stack items), in
 * DOM order, plus the strip's stylesheet column gap. */
async function shelf1Gaps(page: Page) {
  return page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .v4-books',
    );
    if (!strip) throw new Error("no strip");
    const items = Array.from(
      strip.querySelectorAll<HTMLElement>(":scope > .spine, :scope > .v4-stack-item"),
    ).map((el) => ({
      id: Number(el.dataset.bookId),
      left: el.offsetLeft,
      width: el.offsetWidth,
    }));
    const gaps: number[] = [];
    for (let i = 1; i < items.length; i++) {
      gaps.push(items[i].left - (items[i - 1].left + items[i - 1].width));
    }
    return {
      items,
      gaps,
      columnGap: Number.parseFloat(getComputedStyle(strip).columnGap) || 0,
    };
  });
}

/** A press point verified to land on this spine (a leaning spine's
 * axis-aligned bounding-box centre can fall outside its rotated body
 * and press its neighbour instead). */
async function pressPointsFor(page: Page, shelfId: number, bookId: number) {
  return page.evaluate(
    async ({ shelfId: sid, bookId: bid }) => {
      // Let any settle animation finish so the verified point is still
      // over this spine when the touch lands moments later.
      await new Promise<void>((resolve) =>
        requestAnimationFrame(() =>
          requestAnimationFrame(() => resolve()),
        ),
      );
      const strip = document.querySelector<HTMLElement>(
        `section[data-shelf-id="${sid}"] .v4-books`,
      )!;
      const el = strip.querySelector<HTMLElement>(
        `:scope > .spine[data-book-id="${bid}"]`,
      )!;
      const sr = strip.getBoundingClientRect();
      const r = el.getBoundingClientRect();
      const layout = (fx: number, fy: number) => ({
        x: sr.left + el.offsetLeft + el.offsetWidth * fx,
        y: sr.top + el.offsetHeight * fy,
      });
      // The lean pivot corner is rotation-invariant: a point just inside
      // it stays on this spine at any angle, unlike centres (a leaning
      // spine's bbox centre can land on its neighbour's rotated body).
      const deg = Number.parseFloat(el.style.getPropertyValue("--lean")) || 0;
      const pivot =
        deg > 0.5 ? layout(0.85, 0.9) : deg < -0.5 ? layout(0.15, 0.9) : layout(0.5, 0.5);
      const candidates = [
        pivot,
        layout(0.9, 0.95),
        layout(0.2, 0.25),
        layout(0.35, 0.4),
        layout(0.65, 0.85),
        layout(0.15, 0.55),
        { x: r.left + r.width / 2, y: r.top + r.height / 2 },
        layout(0.5, 0.5),
        layout(0.75, 0.75),
        layout(0.25, 0.75),
        layout(0.75, 0.25),
        layout(0.25, 0.25),
      ];
      const verified = candidates.filter((point) => {
        const hit = document.elementFromPoint(point.x, point.y);
        return hit?.closest(`[data-book-id="${bid}"]`) === el;
      });
      return verified.length > 0 ? verified : [candidates[0]];
    },
    { shelfId, bookId },
  );
}

/**
 * Hold-drag the named book to `target`, verifying by the lifted source's
 * book id that the press actually landed on it (a leaning spine's rotated
 * body can drift under a stale point between verification and touch);
 * a wrong grab releases where it stands and retries the next point.
 */
async function holdDragBook(
  page: Page,
  touch: Awaited<ReturnType<typeof touchInput>>,
  shelfId: number,
  bookId: number,
  target: { x: number; y: number },
) {
  const points = await pressPointsFor(page, shelfId, bookId);
  for (const start of points) {
    await touch("touchStart", start);
    await page.waitForTimeout(280);
    // The lift's render can lag the hold under load: poll briefly for the
    // source class instead of sampling it once.
    let grabbed: string | null = null;
    try {
      await expect
        .poll(
          async () =>
            page.evaluate(
              () =>
                document
                  .querySelector(".spine.is-dragging-source")
                  ?.getAttribute("data-book-id") ?? null,
            ),
          { timeout: 1500 },
        )
        .toBe(String(bookId));
      grabbed = String(bookId);
    } catch {
      grabbed = await page.evaluate(
        () =>
          document.querySelector(".spine.is-dragging-source")?.getAttribute(
            "data-book-id",
          ) ?? null,
      );
    }
    if (grabbed === String(bookId)) {
      const steps = 24;
      for (let step = 1; step <= steps; step += 1) {
        await touch("touchMove", {
          x: start.x + ((target.x - start.x) * step) / steps,
          y: start.y + ((target.y - start.y) * step) / steps,
        });
        await page.waitForTimeout(16);
      }
      await touch("touchEnd");
      return;
    }
    await touch("touchEnd");
    await page.waitForTimeout(200);
  }
  throw new Error(`could not grab book ${bookId} at any verified point`);
}

function expectClosedGaps(
  measured: { gaps: number[]; columnGap: number },
  count: number,
) {
  expect(measured.gaps).toHaveLength(count);
  for (const gap of measured.gaps) {
    expect(Math.abs(gap - measured.columnGap)).toBeLessThanOrEqual(2);
  }
}

test("books leaving a shelf repack it to the column gap immediately, and undo restores", async ({
  page,
}) => {
  await seed(page, ownersGapShelf);
  await expect(page.getByTestId("spine")).toHaveCount(5);
  expectClosedGaps(await shelf1Gaps(page), 3);

  const secondBox = await page.locator('section[data-shelf-id="2"]').boundingBox();
  expect(secondBox).not.toBeNull();
  if (!secondBox) return;
  const touch = await touchInput(page);

  // Move The Collector (middle) to shelf 2 by hold + vertical drag.
  await holdDragBook(page, touch, 1, 3, {
    x: secondBox.x + secondBox.width / 2,
    y: secondBox.y + 80,
  });
  await page.waitForTimeout(300);
  expect(await shelfSpines(page, 1)).toEqual([
    "Killing Kate",
    "Ready Player One",
    "Rock Paper Scissors",
  ]);
  // Immediate repack, same session: no phantom slot where Collector stood.
  expectClosedGaps(await shelf1Gaps(page), 2);

  // Move Ready Player One out too: Killing Kate + Rock Paper Scissors
  // remain, a leaning pair whose bottoms stay at the column gap (the
  // lean rest rests the tops, it does not separate the feet).
  await holdDragBook(page, touch, 1, 2, {
    x: secondBox.x + secondBox.width / 2,
    y: secondBox.y + 80,
  });
  await page.waitForTimeout(300);
  expect(await shelfSpines(page, 1)).toEqual([
    "Killing Kate",
    "Rock Paper Scissors",
  ]);
  expectClosedGaps(await shelf1Gaps(page), 1);

  // Screenshot evidence (uncommitted .scratch): the closed pair.
  const { mkdirSync } = await import("node:fs");
  mkdirSync(".scratch/shelf-scenes/stack-compare", { recursive: true });
  const shelfBox = await page
    .locator('section[data-shelf-id="1"]')
    .boundingBox();
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/gap-closed.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 390,
        height: shelfBox.height + 16,
      },
    });
  }

  // Undo restores the removed book and the row's gaps exactly.
  const undoToast = page.getByTestId("undo-toast");
  await expect(undoToast).toBeVisible();
  await undoToast.tap();
  await page.waitForTimeout(300);
  expect(await shelfSpines(page, 1)).toEqual([
    "Killing Kate",
    "Ready Player One",
    "Rock Paper Scissors",
  ]);
  expectClosedGaps(await shelf1Gaps(page), 2);
});

test("a shelf seeded with only the remaining pair packs to the column gap on load", async ({
  page,
}) => {
  // The reload shape of the repack above: the mock reseeds books on
  // reload (only shelf-object styles persist), so determinism from
  // stored state is pinned by seeding exactly the stored result — the
  // pair a reload would load — and asserting the same closed gap.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 352), mockShelf(2, 1, 352)],
    books: [
      { ...mockBook(1, "Killing Kate", 1, 0), leanDeg: 0 },
      { ...mockBook(4, "Rock Paper Scissors", 1, 1), leanDeg: -8 },
      mockBook(5, "Gamma", 2, 0),
      { ...mockBook(2, "Ready Player One", 2, 1), leanDeg: 8 },
      mockBook(3, "The Collector", 2, 2),
    ],
  });
  await expect(page.getByTestId("spine")).toHaveCount(5);
  await page.waitForTimeout(200);
  expect(await shelfSpines(page, 1)).toEqual([
    "Killing Kate",
    "Rock Paper Scissors",
  ]);
  expectClosedGaps(await shelf1Gaps(page), 1);
});

test("forming a stack repacks the shelf around it to the column gap", async ({
  page,
}) => {
  await seed(page, ownersGapShelf);
  await expect(page.getByTestId("spine")).toHaveCount(5);
  const rpoBox = await spine(page, "Ready Player One").boundingBox();
  const collectorBox = await spine(page, "The Collector").boundingBox();
  expect(rpoBox && collectorBox).not.toBeNull();
  if (!rpoBox || !collectorBox) return;
  const touch = await touchInput(page);
  const start = {
    x: rpoBox.x + rpoBox.width / 2,
    y: rpoBox.y + rpoBox.height / 2,
  };
  // Lift Ready Player One up and over onto The Collector's upper half.
  await touch("touchStart", start);
  await page.waitForTimeout(280);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);
  const target = {
    x: collectorBox.x + collectorBox.width / 2,
    y: collectorBox.y + collectorBox.height * 0.25,
  };
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: start.x + ((target.x - start.x) * step) / steps,
      y: start.y + ((target.y - start.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  await touch("touchEnd");
  await page.waitForTimeout(300);
  await expect(page.getByTestId("stack").first()).toBeVisible();
  expectClosedGaps(await shelf1Gaps(page), 2);
});
