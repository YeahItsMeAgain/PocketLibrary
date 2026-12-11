import { expect, test } from "@playwright/test";

import type { Book, Label, MockConfig } from "../../src/platform";
import { SPINE_GAP_PX } from "../../src/library/shelfRoom.ts";
import { shelf as mockShelf } from "./shelf-helpers";

function mockLabel(id: number, name: string, colour: string): Label {
  return { id, name, colour, createdAt: 1_700_000_000 + id };
}

function mockBook(
  id: number,
  title: string,
  shelfId: number,
  slotIndex: number,
  labels: Label[] = [],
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
    labels,
  };
}

async function seed(
  page: Parameters<typeof test>[0]["page"],
  config: MockConfig,
) {
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
    window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
  }, config);
  await page.goto("/");
}

function spine(page: Parameters<typeof test>[0]["page"], title: string) {
  return page.locator(`[data-testid="spine"]`, { hasText: title }).first();
}

async function liftSpine(
  page: Parameters<typeof test>[0]["page"],
  target: ReturnType<typeof spine>,
) {
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) throw new Error("spine has no box");
  const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  // A direct drag lifts at once; there is no hold gesture any more.
  await page.mouse.move(start.x + 10, start.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);
  return start;
}

test("dragging within a shelf reorders and persists in the wall", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
    ],
  });

  const spines = page.getByTestId("spine");
  await expect(spines).toHaveCount(3);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
  const start = await liftSpine(page, spine(page, "Alpha"));

  const gammaBox = await spine(page, "Gamma").boundingBox();
  expect(gammaBox).not.toBeNull();
  if (!gammaBox) return;
  await page.mouse.move(start.x, gammaBox.y + gammaBox.height * 0.8, {
    steps: 6,
  });
  await page.mouse.move(
    gammaBox.x + gammaBox.width + 4,
    gammaBox.y + gammaBox.height * 0.8,
    { steps: 4 },
  );
  await page.mouse.up();

  await expect(spines.nth(0)).toHaveText("Beta");
  await expect(spines.nth(1)).toHaveText("Gamma");
  await expect(spines.nth(2)).toHaveText("Alpha");
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
});

test("a partly filled shelf packs books from the left", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
      mockBook(4, "Delta", 1, 3),
      mockBook(5, "Epsilon", 1, 4),
    ],
  });

  await expect(page.getByTestId("spine")).toHaveCount(5);
  const layout = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .spines',
    );
    if (!strip) throw new Error("shelf strip is missing");
    const spines = Array.from(
      strip.querySelectorAll<HTMLElement>(":scope > .spine"),
    );
    return {
      stripWidth: strip.getBoundingClientRect().width,
      spines: spines.map((spine) => {
        const style = getComputedStyle(spine);
        return {
          left: spine.offsetLeft,
          width: spine.offsetWidth,
          marginLeft: Number.parseFloat(style.marginLeft) || 0,
          marginRight: Number.parseFloat(style.marginRight) || 0,
        };
      }),
    };
  });

  expect(layout.spines).toHaveLength(5);
  // The first book sits against the left of the shelf, not its centre.
  expect(layout.spines[0].left).toBeLessThanOrEqual(1);
  // Spines are separated by the hand-placed seam, not stretched over the
  // board. A leaning book also reserves the wedge its head needs on the lean
  // side, so an adjacent gap may be that reserve instead of the ordinary
  // seam (SPINE_GAP_PX = 11).
  for (let index = 1; index < layout.spines.length; index += 1) {
    const previous = layout.spines[index - 1];
    const current = layout.spines[index];
    const gap = current.left - (previous.left + previous.width);
    const leanSpace = Math.max(previous.marginRight, current.marginLeft);
    expect(gap).toBeLessThanOrEqual(SPINE_GAP_PX + leanSpace + 0.01);
  }
  const last = layout.spines[layout.spines.length - 1];
  const emptyRight = layout.stripWidth - (last.left + last.width);
  expect(emptyRight).toBeGreaterThan(60);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("dragging a book into the middle inserts it before the next book", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
      mockBook(4, "Delta", 1, 3),
      mockBook(5, "Epsilon", 1, 4),
    ],
  });

  const spines = page.getByTestId("spine");
  await expect(spines).toHaveCount(5);
  // Every neighbour's layout box before the drag: the invariant is that
  // none of them moves until the release commits the reorder.
  const before = await spines.evaluateAll((elements) =>
    elements.map((element) => ({
      id: element.dataset.bookId,
      left: (element as HTMLElement).offsetLeft,
      width: (element as HTMLElement).offsetWidth,
      marginLeft: getComputedStyle(element).marginLeft,
      marginRight: getComputedStyle(element).marginRight,
    })),
  );
  const start = await liftSpine(page, spine(page, "Alpha"));

  const gammaBox = await spine(page, "Gamma").boundingBox();
  const deltaBox = await spine(page, "Delta").boundingBox();
  expect(gammaBox).not.toBeNull();
  expect(deltaBox).not.toBeNull();
  if (!gammaBox || !deltaBox) return;
  // Stay in the target's lower half: a direct drag that ends on an upper half
  // means "lay it on", which is a pile, not a reorder.
  const y = gammaBox.y + gammaBox.height * 0.8;
  // Past Gamma's centre and before Delta's, so Alpha belongs third.
  await page.mouse.move(start.x, y, { steps: 4 });
  await page.mouse.move(deltaBox.x + 2, y, { steps: 8 });

  // Mid-drag: DOM order and every layout box are exactly as they were; the
  // insertion seam is only a marker on the strip (index 2, before Delta).
  const strip = page.locator('section[data-shelf-id="1"] .spines');
  await expect(strip).toHaveAttribute("data-insertion-index", "2");
  expect(
    await spines.evaluateAll((elements) =>
      elements.map((element) => ({
        id: element.dataset.bookId,
        left: (element as HTMLElement).offsetLeft,
        width: (element as HTMLElement).offsetWidth,
        marginLeft: getComputedStyle(element).marginLeft,
        marginRight: getComputedStyle(element).marginRight,
      })),
    ),
  ).toEqual(before);

  await page.mouse.up();
  const expected = ["Beta", "Gamma", "Alpha", "Delta", "Epsilon"];
  await expect(spines).toHaveText(expected);
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
});

test("several quick drags keep moving books while earlier moves finish", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    moveDelayMs: 1200,
    shelves: [mockShelf(1, 0)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
      mockBook(4, "Delta", 1, 3),
      mockBook(5, "Epsilon", 1, 4),
    ],
  });

  const spines = page.getByTestId("spine");
  await expect(spines).toHaveCount(5);

  // First move: Alpha to the end. The command deliberately takes 1.2s.
  const start = await liftSpine(page, spine(page, "Alpha"));
  const epsilonBox = await spine(page, "Epsilon").boundingBox();
  expect(epsilonBox).not.toBeNull();
  if (!epsilonBox) return;
  await page.mouse.move(
    epsilonBox.x + epsilonBox.width + 4,
    epsilonBox.y + epsilonBox.height / 2,
    { steps: 6 },
  );
  await page.mouse.up();
  await expect(spines).toHaveText([
    "Beta",
    "Gamma",
    "Delta",
    "Epsilon",
    "Alpha",
  ]);

  // Start the next drag before the first command resolves, as a hurried user
  // moving a pile of books would. Gamma goes before Beta.
  const second = await liftSpine(page, spine(page, "Gamma"));
  const betaBox = await spine(page, "Beta").boundingBox();
  expect(betaBox).not.toBeNull();
  if (!betaBox) return;
  await page.mouse.move(betaBox.x - 4, second.y, { steps: 6 });
  await page.mouse.up();

  await expect(spines).toHaveText([
    "Gamma",
    "Beta",
    "Delta",
    "Epsilon",
    "Alpha",
  ]);
});

test("cross-shelf drag with edge auto-scroll lands on the next shelf", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      mockShelf(1, 0),
      mockShelf(2, 1),
      mockShelf(3, 2),
    ],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Delta", 2, 0),
      mockBook(4, "Epsilon", 2, 1),
      mockBook(5, "Zeta", 3, 0),
    ],
  });

  const start = await liftSpine(page, spine(page, "Alpha"));
  const viewport = page.viewportSize();
  expect(viewport).not.toBeNull();
  if (!viewport) return;

  await page.mouse.move(start.x, viewport.height - 16, { steps: 8 });
  await expect
    .poll(async () => page.evaluate(() => window.scrollY), {
      message: "holding at the edge scrolls the wall",
      timeout: 3000,
    })
    .toBeGreaterThan(0);

  const nextShelf = page.locator('section[data-shelf-id="2"]');
  const nextBox = await nextShelf.boundingBox();
  expect(nextBox).not.toBeNull();
  if (!nextBox) return;
  await page.mouse.move(nextBox.x + nextBox.width / 2, nextBox.y + nextBox.height / 2, {
    steps: 8,
  });
  await page.waitForTimeout(80);
  await page.mouse.up();

  await expect(nextShelf.getByTestId("spine")).toHaveCount(3);
  await expect(nextShelf.getByTestId("spine").filter({ hasText: "Alpha" })).toHaveCount(1);
  await expect(
    page.locator('section[data-shelf-id="1"]').getByTestId("spine"),
  ).toHaveCount(1);
});

test("an active filter dims books but never blocks or moves a drag", async ({
  page,
}) => {
  const gothic = mockLabel(1, "Gothic", "#6e2630");
  const winter = mockLabel(2, "Winter", "#6b4d18");
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    labels: [gothic, winter],
    shelves: [mockShelf(1, 0)],
    books: [
      mockBook(1, "Alpha", 1, 0, [gothic]),
      mockBook(2, "Beta", 1, 1, [gothic]),
      mockBook(3, "Gamma", 1, 2, [winter]),
    ],
  });

  const spines = page.getByTestId("spine");
  await expect(spines).toHaveCount(3);
  const before = await spines.evaluateAll((elements) =>
    elements.map((element) => element.getBoundingClientRect().left),
  );

  await page
    .getByTestId("filter-label-chip")
    .filter({ hasText: "Gothic" })
    .click();
  await expect(page.getByTestId("filter-count")).toHaveText(
    "2 of 3 books match",
  );
  await expect(spines.nth(2)).toHaveAttribute("data-dimmed", "true");
  // Dimming changes paint, not layout.
  expect(
    await spines.evaluateAll((elements) =>
      elements.map((element) => element.getBoundingClientRect().left),
    ),
  ).toEqual(before);

  const start = await liftSpine(page, spine(page, "Alpha"));
  const betaBox = await spine(page, "Beta").boundingBox();
  expect(betaBox).not.toBeNull();
  if (!betaBox) return;
  // Drop low (below the stack zone's upper two-thirds): this is a
  // reorder past Beta, never a lay-on-top stack.
  await page.mouse.move(
    betaBox.x + betaBox.width + 4,
    betaBox.y + betaBox.height * 0.8,
    { steps: 6 },
  );
  await page.mouse.up();

  expect(
    await spines.evaluateAll((elements) =>
      elements.map((element) => element.dataset.bookId),
    ),
  ).toEqual(["2", "1", "3"]);
  // The filter still only dims: the non-matching Gamma stays put and stays dim.
  await expect(spines.nth(2)).toContainText("Gamma");
  await expect(spines.nth(2)).toHaveAttribute("data-dimmed", "true");
  await expect(spines.nth(0)).not.toHaveAttribute("data-dimmed", "true");
  await expect(page.getByTestId("filter-count")).toHaveText(
    "2 of 3 books match",
  );
});

test("a short tap still opens the book detail", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0)],
    books: [mockBook(1, "Alpha", 1, 0)],
  });

  await spine(page, "Alpha").click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await expect(page.getByTestId("detail-title")).toHaveText("Alpha");
});

test("no drag or stack hint is shown on the wall", async ({ page }) => {
  await page.addInitScript((nextConfig) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = nextConfig;
  }, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0)],
    books: [mockBook(1, "Alpha", 1, 0)],
  } satisfies MockConfig);
  await page.goto("/");

  // The tutorial helpers are gone for good: no first-run drag lesson and no
  // persistent stack pill, on first load or after a reload.
  await expect(page.getByTestId("drag-hint")).toHaveCount(0);
  await expect(page.getByTestId("stack-hint")).toHaveCount(0);
  await page.reload();
  await expect(page.getByTestId("drag-hint")).toHaveCount(0);
  await expect(page.getByTestId("stack-hint")).toHaveCount(0);
});

test("dropping outside a shelf returns the book to its original slot", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0), mockShelf(2, 1)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 2, 0),
    ],
  });

  await expect(page.getByTestId("spine")).toHaveCount(3);
  const before = await page.getByTestId("spine").allTextContents();
  const start = await liftSpine(page, spine(page, "Alpha"));
  await page.mouse.move(start.x, 6, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(260);

  await expect(page.getByTestId("spine").nth(0)).toHaveText("Alpha");
  await expect(page.getByTestId("spine").nth(1)).toHaveText("Beta");
  expect(await page.getByTestId("spine").allTextContents()).toEqual(before);
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
});
