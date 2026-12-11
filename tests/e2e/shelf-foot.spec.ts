import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { FOOT_SEPARATION } from "../../src/library/footPlacement.ts";
import { installLayoutHelpers } from "./layout-helpers";

/**
 * Foot placement is pose, never order.
 *
 * A drag on the bottom sliver of a spine slides that book's paint along the
 * board. It may not change the book's slot, the row's visual order, the book's
 * width, or paint across a neighbour. On the shipped row the seam is about a
 * pixel, so most requests refuse with the numbers rather than squeezing.
 *
 * The clamp is measured against the neighbours' *painted* boxes, so a leaning
 * neighbour's rotated head counts even though its layout box is narrower.
 */

function mockBook(
  id: number,
  title: string,
  contentHash: string,
  leaning: boolean,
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
    shelfId: 1,
    slotIndex: id - 1,
    readingStatus: "unread",
    labels: [],
  };
}

/** Identical bindings: same width and height, so the row plans no leans. */
const FLUSH: Array<[number, string]> = [
  [1, "The Collector"],
  [2, "Ready Player One"],
  [3, "Rock Paper Scissors"],
];

/**
 * A row wide enough to leave real seam. Four narrow spines on the ~340px
 * strip (the 352px strip less its 11px seams) sit about 200px clear at the
 * end, and the identical binding keeps every height equal, so the lean
 * planner stays out of the way.
 */
const ROOM: Array<[number, string]> = [
  [1, "The Collector"],
  [2, "Ready Player One"],
  [3, "Rock Paper Scissors"],
  [4, "Killing Kate"],
];

/**
 * A packed row: nine equal spines with the 11px hand-placed seam fill the
 * ~340px strip, leaving a middle book about its seam of spendable travel.
 * This is the shipped shelf's real verdict, and the clamp must say so rather
 * than squeeze or overlap.
 */
const PACKED: Array<[number, string]> = Array.from(
  { length: 9 },
  (_, index): [number, string] => [index + 1, `Packed ${index + 1}`],
);

async function seed(page: Page, config: MockConfig) {
  await installLayoutHelpers(page);
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, config);
  await page.goto("/");
}

async function seedRow(page: Page, rows: Array<[number, string]>) {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: rows.map(([id, title]) =>
      mockBook(id, title, "one-binding", false),
    ),
  });
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(150);
}

interface RowBook {
  id: number;
  slot: string | null;
  left: number;
  right: number;
  top: number;
  bottom: number;
  width: number;
  declaredWidth: number;
  foot: number;
  lean: number;
  order: number;
}

interface RowReading {
  stripWidth: number;
  stripBottom: number;
  books: RowBook[];
}

/** Read the settled row: layout boxes, painted boxes, pose and order. */
async function readRow(page: Page): Promise<RowReading> {
  return page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .spines',
    );
    if (!strip) throw new Error("shelf strip is missing");
    const stripBox = strip.getBoundingClientRect();
    const elements = [
      ...strip.querySelectorAll<HTMLElement>(":scope > .spine"),
    ];
    const byLeft = [...elements].sort(
      (left, right) =>
        left.getBoundingClientRect().left - right.getBoundingClientRect().left,
    );
    return {
      stripWidth: strip.clientWidth,
      stripBottom: stripBox.bottom,
      books: elements.map((element) => {
        const rect = element.getBoundingClientRect();
        const style = getComputedStyle(element);
        return {
          id: Number(element.dataset.bookId),
          slot: element.dataset.slot ?? null,
          left: rect.left,
          right: rect.right,
          top: rect.top,
          bottom: rect.bottom,
          width: element.offsetWidth,
          declaredWidth: Number.parseFloat(
            style.getPropertyValue("--w").trim(),
          ),
          foot:
            Number.parseFloat(
              element.style.getPropertyValue("--foot").trim() || "0",
            ) || 0,
          lean: Number.parseFloat(style.getPropertyValue("--lean")) || 0,
          order: byLeft.findIndex((other) => other === element),
        };
      }),
    };
  });
}

function book(row: RowReading, id: number): RowBook {
  const found = row.books.find((candidate) => candidate.id === id);
  if (!found) throw new Error(`book ${id} is missing from the row`);
  return found;
}

/** The visual order, left to right, as book ids. */
function visualOrder(row: RowReading): number[] {
  return [...row.books]
    .sort((left, right) => left.left - right.left)
    .map((entry) => entry.id);
}

/** The gap between two painted boxes, measured on their horizontal spans. */
function gap(left: RowBook, right: RowBook): number {
  return right.left - left.right;
}

/** A touch drag from one point to another, in small steps. */
async function touchDrag(
  page: Page,
  from: { x: number; y: number },
  to: { x: number; y: number },
  steps = 8,
) {
  const client = await page.context().newCDPSession(page);
  const send = (
    type: "touchStart" | "touchMove" | "touchEnd",
    point?: { x: number; y: number },
  ) =>
    client.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
  await send("touchStart", from);
  await page.waitForTimeout(30);
  for (let step = 1; step <= steps; step += 1) {
    await send("touchMove", {
      x: from.x + ((to.x - from.x) * step) / steps,
      y: from.y + ((to.y - from.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  await send("touchEnd");
}

/** The centre of a book's foot zone: the bottom ~18% of its own box. */
async function footPoint(page: Page, id: number) {
  return page.evaluate((bookId) => {
    const element = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${bookId}"]`,
    );
    if (!element) throw new Error(`book ${bookId} is missing`);
    const rect = window.__pocketLibraryLayout
      ? window.__pocketLibraryLayout.untransformed(element, (box) => box)
      : element.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.bottom - rect.height * 0.1 };
  }, id);
}

test("a foot drag slides the book without touching its slot or the order", async ({
  page,
}) => {
  await seedRow(page, ROOM);
  const before = await readRow(page);
  const target = book(before, 4);
  const point = await footPoint(page, 4);

  await touchDrag(page, point, { x: point.x + 60, y: point.y });
  await page.waitForTimeout(150);

  const after = await readRow(page);
  const moved = book(after, 4);

  // Pose changed, nothing else did.
  expect(moved.foot, "the foot moved").toBeGreaterThan(0);
  expect(moved.slot, "the stored slot is unchanged").toBe(target.slot);
  expect(visualOrder(after), "the visual order is unchanged").toEqual(
    visualOrder(before),
  );
  expect(moved.width, "the width is untouched").toBe(moved.declaredWidth);
  expect(moved.lean, "the lean is untouched").toBeCloseTo(target.lean, 2);

  // The book stayed on the shelf and inside the case.
  expect(moved.right).toBeLessThanOrEqual(19 + after.stripWidth + 0.01);
  expect(moved.left).toBeGreaterThanOrEqual(19 - 0.01);

  // The foot is still on the board.
  expect(Math.abs(moved.bottom - after.stripBottom)).toBeLessThanOrEqual(1.5);

  // Nothing was refused: the book had room for the whole ask.
  await expect(page.getByTestId("foot-notice")).toHaveCount(0);
});

test("a packed row refuses the extra travel with the numbers", async ({
  page,
}) => {
  await seedRow(page, PACKED);
  const before = await readRow(page);
  // Drag a middle book's foot far right: the hand-placed seam is spent in a
  // few px, so a 120px ask is refused with the seam it actually had.
  const point = await footPoint(page, 5);
  await touchDrag(page, point, { x: point.x + 120, y: point.y });
  await page.waitForTimeout(150);

  const after = await readRow(page);
  const moved = book(after, 5);
  const right = book(after, 6);
  // It stopped in its own seam: still to the left of its right neighbour.
  expect(gap(moved, right)).toBeGreaterThanOrEqual(0.9);
  expect(moved.right).toBeLessThan(right.left);
  // Its slot and the order are untouched.
  expect(moved.slot).toBe(book(before, 5).slot);
  expect(visualOrder(after)).toEqual(visualOrder(before));

  // The refusal carries the numbers and the honest advice.
  const notice = page.getByTestId("foot-notice");
  await expect(notice).toBeVisible();
  await expect(notice).toContainText("Need");
  await expect(notice).toContainText("px of seam");
  await expect(notice).toContainText("Move a book or widen a gap");

  // No spine shrank to absorb the nudge: this row cannot compress.
  for (const entry of after.books) {
    expect(entry.width).toBe(entry.declaredWidth);
  }
  expect(after.stripWidth).toBe(before.stripWidth);
});

test("a foot drag stops at the strip edge and says why", async ({ page }) => {
  await seedRow(page, ROOM);
  const point = await footPoint(page, 4);
  await touchDrag(page, point, { x: point.x + 260, y: point.y });
  await page.waitForTimeout(150);

  const row = await readRow(page);
  const last = book(row, 4);
  expect(last.right).toBeLessThanOrEqual(19 + row.stripWidth + 0.01);
  expect(last.right).toBeGreaterThanOrEqual(19 + row.stripWidth - 1);
  // The whole row still fits the strip: nothing shrank to make room.
  for (const entry of row.books) {
    expect(entry.width).toBe(entry.declaredWidth);
  }
  await expect(page.getByTestId("foot-notice")).toContainText("Need");
});

test("a nudge never paints across either neighbour", async ({ page }) => {
  await seedRow(page, ROOM);
  const before = await readRow(page);
  const point = await footPoint(page, 2);

  await touchDrag(page, point, { x: point.x + 90, y: point.y });
  await page.waitForTimeout(150);

  const after = await readRow(page);
  const middle = book(after, 2);
  const left = book(after, 1);
  const right = book(after, 3);
  expect(gap(left, middle), "gap to the left neighbour").toBeGreaterThanOrEqual(
    0.9,
  );
  expect(
    gap(middle, right),
    "gap to the right neighbour",
  ).toBeGreaterThanOrEqual(0.9);
  expect(middle.lean).toBe(0);
});

test("a leaning neighbour's painted head is the box the foot must not cross", async ({
  page,
}) => {
  // Heights alternate so the row plans a lean; book 2 is upright beside it.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [
      mockBook(1, "The Collector", "shelf-lean-824", true),
      mockBook(2, "Ready Player One", "shelf-lean-1007", true),
      mockBook(3, "Rock Paper Scissors", "shelf-lean-556", true),
      mockBook(4, "Killing Kate", "shelf-lean-466", true),
    ],
  });
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(200);

  const row = await readRow(page);
  const leaning = row.books.filter(
    (entry) => Math.abs(entry.lean) > 0.01,
  );
  expect(leaning.length, "the row leans").toBeGreaterThan(0);

  // Every neighbour pair still leaves at least the lean test's 0.9px, before
  // and after a nudge: a painted head is never crossed.
  const point = await footPoint(page, 2);
  await touchDrag(page, point, { x: point.x - 40, y: point.y });
  await page.waitForTimeout(150);

  const after = await readRow(page);
  const ordered = [...after.books].sort((left, right) => left.left - right.left);
  for (let index = 1; index < ordered.length; index += 1) {
    expect(
      gap(ordered[index - 1], ordered[index]),
      `gap between ${ordered[index - 1].id} and ${ordered[index].id}`,
    ).toBeGreaterThanOrEqual(0.9);
  }
});

test("a leaning book refuses a foot nudge instead of stacking the two poses", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [
      mockBook(1, "The Collector", "shelf-lean-824", true),
      mockBook(2, "Ready Player One", "shelf-lean-1007", true),
      mockBook(3, "Rock Paper Scissors", "shelf-lean-556", true),
    ],
  });
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(200);

  const row = await readRow(page);
  const leaning = row.books.find((entry) => Math.abs(entry.lean) > 0.01);
  expect(leaning, "a leaning book to grab").toBeTruthy();
  if (!leaning) return;

  const point = await footPoint(page, leaning.id);
  await touchDrag(page, point, { x: point.x + 30, y: point.y });
  await page.waitForTimeout(150);

  const after = await readRow(page);
  expect(book(after, leaning.id).foot, "the lean spent the seam").toBe(0);
  await expect(page.getByTestId("foot-notice")).toContainText("leaning");
});

test("a body drag still reorders, and only a foot drag places the foot", async ({
  page,
}) => {
  await seedRow(page, ROOM);
  const before = await readRow(page);
  const bodyPoint = await page.evaluate(() => {
    const element = document.querySelector<HTMLElement>(
      '[data-testid="spine"][data-book-id="1"]',
    );
    if (!element) throw new Error("source spine is missing");
    const rect = window.__pocketLibraryLayout!.untransformed(
      element,
      (box) => box,
    );
    // Upper half: the body, not the foot.
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height * 0.35 };
  });
  await page.mouse.move(bodyPoint.x, bodyPoint.y);
  await page.mouse.down();
  await page.mouse.move(bodyPoint.x + 10, bodyPoint.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(page.getByTestId("spine-drag-ghost")).toBeVisible();

  const last = page.getByTestId("spine").nth(ROOM.length - 1);
  const lastBox = await last.boundingBox();
  expect(lastBox).not.toBeNull();
  if (!lastBox) return;
  await page.mouse.move(lastBox.x + lastBox.width + 6, lastBox.y + lastBox.height * 0.8, {
    steps: 8,
  });
  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await page.waitForTimeout(250);

  const after = await readRow(page);
  expect(visualOrder(after)).toEqual([2, 3, 4, 1]);
  // The reorder did not nudge anything: a foot offset is a separate pose.
  for (const entry of after.books) expect(entry.foot).toBe(0);
  expect(book(after, 1).slot).not.toBe(book(before, 1).slot);
});

test("a foot drag works with touch, and never lifts a ghost", async ({
  page,
}) => {
  await seedRow(page, ROOM);
  const before = await readRow(page);
  // The last book has the strip's clear space to its right; a middle book on
  // this row would (correctly) refuse, which is a different test.
  const point = await footPoint(page, 4);
  await touchDrag(page, point, { x: point.x + 60, y: point.y });
  await page.waitForTimeout(150);

  // No ghost: a foot drag is a pose, not a move.
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);

  const after = await readRow(page);
  expect(book(after, 4).foot).toBeGreaterThan(0);
  expect(visualOrder(after)).toEqual(visualOrder(before));
  expect(book(after, 4).slot).toBe(book(before, 4).slot);
});

test("a middle book on a flush row has no seam and refuses, not squeezes", async ({
  page,
}) => {
  // Flush means every painted box already sits FOOT_SEPARATION from its
  // neighbour, so the seam is spent before the finger moves. Stored offsets
  // make the row flush: three books sit FOOT_SEPARATION apart around the
  // middle one, closing its seam exactly.
  const flush = FOOT_SEPARATION;
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    // The 11px flex seam minus FOOT_SEPARATION is the spendable slack: book 2
    // spends it rightward (flush against book 3's left edge), book 4 spends
    // it leftward (flush against book 3's right edge). Stored offsets ride
    // the mock's own spine config, like the reader's real ones do.
    books: ROOM.map(([id, title]) => mockBook(id, title, "one-binding", false)),
    spine: { footOffsets: { 2: 10, 4: -10 } },
  });
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(200);
  const before = await readRow(page);
  const middle = book(before, 3);
  const left = book(before, 2);
  const right = book(before, 4);
  // The neighbours are parked flush on both sides: no seam left to spend.
  expect(gap(left, middle), "left seam is spent").toBeLessThanOrEqual(
    flush + 0.01,
  );
  expect(gap(middle, right), "right seam is spent").toBeLessThanOrEqual(
    flush + 0.01,
  );
  const point = await footPoint(page, 3);
  await touchDrag(page, point, { x: point.x + 40, y: point.y });
  await page.waitForTimeout(150);

  const after = await readRow(page);
  // A flush seam is already spent, so the book cannot move.
  expect(book(after, 3).foot, "the seam is already closed").toBe(0);
  expect(book(after, 3).slot).toBe(book(before, 3).slot);
  expect(visualOrder(after)).toEqual(visualOrder(before));
  await expect(page.getByTestId("foot-notice")).toContainText(
    "Move a book or widen a gap",
  );
});

test("the stored foot offset survives a re-render and settles legal", async ({
  page,
}) => {
  await seedRow(page, ROOM);
  const point = await footPoint(page, 4);
  await touchDrag(page, point, { x: point.x + 80, y: point.y });
  await page.waitForTimeout(150);
  const placed = await readRow(page);
  const offset = book(placed, 4).foot;
  expect(offset).toBeGreaterThan(0);

  // A resize re-plans the row: the pose is stored, so it is applied again
  // rather than lost with the planner's cleared margins.
  await page.setViewportSize({ width: 430, height: 844 });
  await page.waitForTimeout(200);
  const resized = await readRow(page);
  expect(book(resized, 4).foot).toBeGreaterThan(0);
  const ordered = [...resized.books].sort((left, right) => left.left - right.left);
  for (let index = 1; index < ordered.length; index += 1) {
    expect(gap(ordered[index - 1], ordered[index])).toBeGreaterThanOrEqual(0.9);
  }
});

test("a 30-seed sweep of stored foot offsets never overlaps or leaves the shelf", async ({
  page,
}) => {
  // Each seed stores a wild offset on every book and mounts the row through
  // the real path, so the shelf's settle — not a raw style write — is what is
  // under test. A reload per seed is the honest way to seed stored state.
  for (let seed = 0; seed < 30; seed += 1) {
    const state = { value: seed * 7919 + 13 };
    const next = () => {
      state.value = (state.value * 1103515245 + 12345) % 2147483648;
      return state.value / 2147483648;
    };
    const books = ROOM.map(([id, title]) => ({
      ...mockBook(id, title, "one-binding", false),
      footOffset: Math.round((next() * 200 - 100) * 10) / 10,
    }));

    await page.addInitScript((nextConfig) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = nextConfig;
      window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
    }, {
      state: "ready",
      folderName: "PocketLibrary",
      shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
      books,
    } satisfies MockConfig);
    await page.goto("/");
    await page.getByTestId("spine").first().waitFor();
    await page.waitForTimeout(60);

    const row = await readRow(page);
    const ordered = [...row.books].sort(
      (left, right) => left.left - right.left,
    );
    expect(visualOrder(row), `seed ${seed} keeps the order`).toEqual(
      ROOM.map(([id]) => id),
    );
    for (const entry of ordered) {
      expect(
        entry.width,
        `seed ${seed}: book ${entry.id} keeps its width`,
      ).toBe(entry.declaredWidth);
      expect(
        entry.left,
        `seed ${seed}: book ${entry.id} stays on the shelf`,
      ).toBeGreaterThanOrEqual(19 - 0.01);
      expect(
        entry.right,
        `seed ${seed}: book ${entry.id} stays inside the case`,
      ).toBeLessThanOrEqual(19 + row.stripWidth + 0.01);
      expect(
        entry.bottom,
        `seed ${seed}: book ${entry.id} keeps its foot on the board`,
      ).toBeCloseTo(row.stripBottom, 1);
    }
    for (let index = 1; index < ordered.length; index += 1) {
      expect(
        gap(ordered[index - 1], ordered[index]),
        `seed ${seed}: ${ordered[index - 1].id} does not cross ${ordered[index].id}`,
      ).toBeGreaterThanOrEqual(0.9);
    }
  }
});
