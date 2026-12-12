/**
 * Stacks: books lying flat, at a true phone size.
 *
 * The reader makes a pile with a deliberate vertical lift — a sideways drag
 * only ever reorders, and the prototype's 24 px nudge must never stack a book.
 * Once formed, a pile is one row item spending its footprint; a band dragged
 * out stands up, and a band dragged within its pile reorders. A pile that
 * cannot fit the row is refused with both numbers, and an object can rest on
 * the pile's painted top face.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { SPINE_GAP_PX } from "../../src/library/shelfRoom.ts";
import { shelf as mockShelf } from "./shelf-helpers";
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
  contentHash = `stack-hash-${id}`,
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
  // A seeded pile-only shelf has no spines; wait for either a spine or a pile.
  await page
    .locator('[data-testid="spine"], [data-testid="stack"]')
    .first()
    .waitFor();
  await page.waitForTimeout(150);
}

/** Six books, wide enough for a pile and then some. */
function sixBooks(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: Array.from({ length: 6 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
  };
}

/** Four books: enough row for a pile inside the drawn 352 px case. */
function fourBooks(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: Array.from({ length: 4 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
  };
}

function spine(page: Page, id: number) {
  return page.locator(`[data-testid="spine"][data-book-id="${id}"]`).first();
}

/**
 * Every row item's layout box and margins, in DOM order. The drag invariant:
 * from pointerdown to pointerup none of these may change — neighbours keep
 * their exact painted position, and only the lifted book (ghost) moves.
 */
async function rowSnapshot(page: Page, shelfId = 1) {
  return page.evaluate((id) => {
    const strip = document.querySelector<HTMLElement>(
      `section[data-shelf-id="${id}"] .spines`,
    );
    if (!strip) return null;
    return Array.from(
      strip.querySelectorAll<HTMLElement>(
        ":scope > .spine, :scope > .v4-stack-item",
      ),
    ).map((element) => ({
      id: element.dataset.bookId,
      left: element.offsetLeft,
      width: element.offsetWidth,
      marginLeft: getComputedStyle(element).marginLeft,
      marginRight: getComputedStyle(element).marginRight,
    }));
  }, shelfId);
}

/** The layout box of a spine with its lean suspended. */
async function layoutBox(page: Page, id: number) {
  return page.evaluate((bookId) => {
    const element = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${bookId}"]`,
    );
    if (!element) return null;
    const box = window.__pocketLibraryLayout!.untransformed(element, (rect) => ({
      x: rect.left + rect.width / 2,
      y: rect.top + rect.height * 0.35,
      top: rect.top,
      height: rect.height,
    }));
    return box;
  }, id);
}

/** Direct-drag a spine until its ghost lifts (no hold required). */
async function liftSpine(page: Page, id: number) {
  const box = await layoutBox(page, id);
  expect(box, `spine ${id} has a box`).not.toBeNull();
  if (!box) throw new Error("no box");
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  await page.mouse.move(box.x + 10, box.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  return box;
}

/**
 * What a lifted band's lettering looks like right now: the ghost's texts,
 * rules and art, the source band's texts, a doc-wide count of the title, and
 * the ghost title's painted box against its front face's painted box.
 */
async function bandLabelSnapshot(page: Page, bookId: number, title: string) {
  return page.evaluate(
    ({ id, text }) => {
      const ghostWrap = document.querySelector(
        '[data-testid="stack-band-drag-ghost"]',
      );
      const ghostSvg = document.querySelector(
        '[data-testid="stack-band-ghost"]',
      );
      const texts = Array.from(ghostSvg?.querySelectorAll("text") ?? []);
      const titleText = texts.find((node) => node.textContent === text);
      const front = Array.from(
        ghostSvg?.querySelectorAll("polygon") ?? [],
      ).find((node) =>
        (node.getAttribute("fill") ?? "").includes("stack-front-ghost"),
      );
      const rect = (node: Element | undefined) => {
        if (!node) return null;
        const box = node.getBoundingClientRect();
        return { x: box.x, y: box.y, width: box.width, height: box.height };
      };
      const band = document.querySelector(
        `[data-testid="stack-band"][data-book-id="${id}"]`,
      );
      return {
        ghostTexts: texts.map((node) => node.textContent),
        ghostLines: ghostSvg?.querySelectorAll("line").length ?? 0,
        ghostImages: ghostSvg?.querySelectorAll("image").length ?? 0,
        ghostPointerEvents: texts.map(
          (node) => getComputedStyle(node).pointerEvents,
        ),
        ghostUserSelect: texts.map(
          (node) => getComputedStyle(node).userSelect,
        ),
        ghostSvgUserSelect: ghostSvg ? getComputedStyle(ghostSvg).userSelect : null,
        titleRect: rect(titleText),
        frontRect: rect(front),
        sourceBandTexts: Array.from(band?.querySelectorAll("text") ?? []).map(
          (node) => node.textContent,
        ),
        sourceBandOpacity: band ? getComputedStyle(band).opacity : null,
        docTitleCount: Array.from(document.querySelectorAll("text")).filter(
          (node) => node.textContent === text,
        ).length,
        ghostPresent: !!ghostWrap,
      };
    },
    { id: bookId, text: title },
  );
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

test("a deliberate vertical lift forms a pile, which is one row item spending its footprint", async ({
  page,
}) => {
  await seed(page, fourBooks());
  const before = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(".v4-books > .spine"),
    ).map((spine) => spine.offsetWidth),
  );
  const rowBefore =
    before.reduce((sum, width) => sum + width, 0) +
    (before.length - 1) * SPINE_GAP_PX;

  // Lift book 1 and hold it well above the row, then lay it onto book 2.
  const source = await liftSpine(page, 1);
  const target = await layoutBox(page, 2);
  expect(target).not.toBeNull();
  if (!target) return;
  // Rise 120 px — a deliberate lift — then come down onto book 2's head.
  await page.mouse.move(source.x, source.y - 120, { steps: 8 });
  await page.mouse.move(target.x, target.y - 40, { steps: 8 });
  await page.mouse.up();

  // A pile of the two books is drawn, and neither stands as a spine.
  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();
  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveCount(0);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="2"]'),
  ).toHaveCount(0);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);

  // The pile is one row item spending its footprint, not two spines. That is
  // wider than either single spine (a pile is ~7 spines wide), so the row
  // *grows* — and that growth is exactly why forming on a nearly full board
  // must refuse rather than overflow.
  const pileWidth = Number(await pile.getAttribute("data-stack-width"));
  expect(pileWidth).toBeGreaterThan(Math.max(...before));
  const rowAfter = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        ".v4-books > .spine, .v4-books > .v4-stack-item",
      ),
    ).reduce((sum, item) => sum + item.offsetWidth, 0),
  );
  expect(rowAfter).toBeGreaterThan(rowBefore - 2 * Math.min(...before) - 1);
  // Stored bottom-first: book 2 is the base, book 1 lies on top of it.
  const bands = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="stack-band"][data-book-id]',
      ),
    ).map((band) => Number(band.dataset.bookId)),
  );
  expect(bands).toEqual([2, 1]);

  // A UI-formed pile stores the prototype's seeded stagger, not zeros:
  // base book 2 at dx −9/dz 0, top book 1 at dx +1/dz +4.
  const stored = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  expect(stored).toHaveLength(1);
  expect(
    [...stored[0].bands].sort((a, b) => a.position - b.position),
  ).toEqual([
    { bookId: 2, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
    { bookId: 1, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
  ]);

  // Surface treatment: a contact shadow grounds the pile, the front face
  // paints from its c1→c2 gradient, and the cover (top) face is lighter
  // than the front's dark stop.
  await expect(page.getByTestId("stack-contact-shadow")).toBeVisible();
  const surface = await page.evaluate(() => {
    const svg = document.querySelector('[data-testid="stack"] svg');
    const front = svg?.querySelector<SVGPolygonElement>(
      '[data-testid="stack-band"] polygon[fill^="url(#stack-front-"]',
    );
    const hexFills = svg
      ? Array.from(
          svg.querySelectorAll<SVGPolygonElement>(
            '[data-testid="stack-band"] polygon[fill^="#"]',
          ),
        ).map((polygon) => polygon.getAttribute("fill"))
      : [];
    const gradientId = front?.getAttribute("fill")?.slice(5, -1);
    const gradient = gradientId
      ? document.getElementById(gradientId)
      : null;
    const stops = gradient
      ? Array.from(gradient.querySelectorAll("stop")).map((stop) =>
          stop.getAttribute("stop-color"),
        )
      : [];
    const luminance = (hex: string | null) => {
      if (!hex || !hex.startsWith("#")) return -1;
      const rgb = [1, 3, 5].map((i) =>
        Number.parseInt(hex.slice(i, i + 2), 16),
      );
      const lin = rgb.map((v) => {
        const c = v / 255;
        return c <= 0.03928 ? c / 12.28 : Math.pow((c + 0.055) / 1.055, 2.4);
      });
      return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
    };
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .v4-books',
    );
    return {
      frontFill: front?.getAttribute("fill") ?? null,
      stops,
      // The cover is the lightest flat fill in the pile (ends are darkened).
      topLuminance: Math.max(...hexFills.map((fill) => luminance(fill))),
      darkStopLuminance: luminance(stops[stops.length - 1] ?? null),
      stripWidth: strip?.clientWidth ?? 0,
    };
  });
  expect(surface.frontFill).toMatch(/^url\(#stack-front-/);
  expect(surface.stops).toHaveLength(3);
  expect(surface.topLuminance).toBeGreaterThan(surface.darkStopLuminance);
  const stripWidth = surface.stripWidth;
  // At the 0.8 length scale even the widest seed pile stays a share of the
  // case, not the whole shelf life.
  expect(pileWidth).toBeLessThanOrEqual(0.68 * stripWidth);

  // The top (cover) face is the book's own saturated board colour under a
  // slight top light — never the cf0a6b9 cream mix that greyed it.
  const topStops = await page.evaluate(async () => {
    const { shelfSpineStyle } = await import("/src/library/spine.ts");
    const { mix } = await import("/src/library/spine/geometry.ts");
    const { platform } = await import("/src/platform.ts");
    const books = await platform.listBooks();
    const topBook = books.find((book) => book.id === 1);
    if (!topBook) return null;
    const c1 = shelfSpineStyle(topBook).c1;
    const gradient = document.getElementById("stack-top-2-1");
    return {
      stops: gradient
        ? Array.from(gradient.querySelectorAll("stop")).map((stop) =>
            stop.getAttribute("stop-color"),
          )
        : [],
      expected: [mix(c1, "#ffffff", 0.1), c1],
    };
  });
  expect(topStops?.stops).toEqual(topStops?.expected);
});

test("a seeded pile seats on the board line and paints spine art into its fronts", async ({
  page,
}) => {
  const strip =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='60' height='440'%3E%3Crect width='60' height='440' fill='%237a2a3a'/%3E%3C/svg%3E";
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      { ...mockBook(1, "Volume 1", 1, 0), spineDataUrl: strip },
      { ...mockBook(2, "Volume 2", 1, 1), spineDataUrl: strip },
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 1, 3),
    ],
    stacks: [
      {
        stackId: 2,
        shelfId: 1,
        bands: [
          { bookId: 2, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 1, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();
  // The art book's spine strip is clipped into the lying front face.
  await expect(
    pile.locator("image[href^='data:image']"),
  ).toHaveCount(2);
  // The contact shadow follows the bottom band's sloped front-bottom edge.
  const shadowTransform = await page
    .getByTestId("stack-contact-shadow")
    .getAttribute("transform");
  expect(shadowTransform).toContain("rotate(");
  // Seated: the pile's bottom edge shares the uprights' base line.
  const pileBox = await pile.boundingBox();
  const neighbourBox = await spine(page, 3).boundingBox();
  expect(pileBox).not.toBeNull();
  expect(neighbourBox).not.toBeNull();
  if (!pileBox || !neighbourBox) return;
  expect(
    Math.abs(pileBox.y + pileBox.height - (neighbourBox.y + neighbourBox.height)),
  ).toBeLessThanOrEqual(1.5);
});

test("a sideways drag only reorders; it never stacks", async ({ page }) => {
  await seed(page, sixBooks());
  const source = await liftSpine(page, 1);
  const last = await layoutBox(page, 6);
  expect(last).not.toBeNull();
  if (!last) return;
  // Stay at the row's height: this is the prototype's 24 px-nudge situation.
  // Aim past the last spine's right edge so the book reorders to the end.
  await page.mouse.move(last.x + 40, source.y, { steps: 10 });
  await page.mouse.up();

  await expect(page.getByTestId("stack")).toHaveCount(0);
  // It reordered to the end instead.
  const titles = await page.getByTestId("spine").allTextContents();
  expect(titles[titles.length - 1]).toBe("Volume 1");
});

test("a quick sideways drag only reorders; it never stacks", async ({ page }) => {
  await seed(page, sixBooks());
  const first = await layoutBox(page, 1);
  const last = await layoutBox(page, 6);
  expect(first).not.toBeNull();
  expect(last).not.toBeNull();
  if (!first || !last) return;
  const touch = await touchInput(page);
  // No hold: the press moves sideways at once and the book lifts.
  await touch("touchStart", { x: first.x, y: first.y });
  await touch("touchMove", { x: first.x + 20, y: first.y });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  // Aim past the last spine's right edge, but low in the row: the lower half
  // is "beside", not "onto", so this stays an ordinary reorder.
  await touch("touchMove", {
    x: last.x + 40,
    y: last.top + last.height * 0.8,
  });
  await page.waitForTimeout(20);
  await touch("touchEnd");

  await expect(page.getByTestId("stack")).toHaveCount(0);
  const titles = await page.getByTestId("spine").allTextContents();
  expect(titles[titles.length - 1]).toBe("Volume 1");
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("a standing spine dragged with no hold onto another's upper half forms a pile", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
      mockBook(4, "Delta", 1, 3),
    ],
  });
  // The reader starts on the plain wall: Edit is off, and the direct drag
  // alone must lay one book onto another.
  await expect(
    page.locator('section[data-shelf-id="1"]'),
  ).not.toHaveAttribute("data-edit-mode", "true");
  const source = await layoutBox(page, 1);
  const target = await layoutBox(page, 2);
  expect(source).not.toBeNull();
  expect(target).not.toBeNull();
  if (!source || !target) return;

  const before = await rowSnapshot(page);
  // Real touch, no wait at all: the first sideways movement lifts Alpha.
  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  await touch("touchMove", { x: source.x + 20, y: source.y });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  // Released over Beta's head (its upper half), so it is laid onto Beta.
  await touch("touchMove", {
    x: target.x,
    y: target.top + target.height * 0.25,
  });
  await page.waitForTimeout(20);
  // Grab-and-lay mid-drag: Beta (and every neighbour) has not moved — the
  // stack happens at the release, never as a travelling target.
  expect(await rowSnapshot(page)).toEqual(before);
  await touch("touchEnd");

  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();
  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveCount(0);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="2"]'),
  ).toHaveCount(0);
  const bands = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="stack-band"][data-book-id]',
      ),
    )
      .sort(
        (left, right) =>
          Number(left.dataset.position) - Number(right.dataset.position),
      )
      .map((band) => Number(band.dataset.bookId)),
  );
  expect(bands).toEqual([2, 1]);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("a vertical-first touch lift stacks on the plain wall", async ({
  page,
}) => {
  // Regression for "stack didn't work outside of the edit mode": a real
  // finger picks a book up by going up first, with no sideways nudge. The
  // mouse specs always nudged sideways to lift, hiding that a rising start
  // never lifted at all (and the wall's scroll claimed the gesture instead).
  await seed(page, fourBooks());
  await expect(page.getByTestId("stack-hint")).toHaveCount(0);
  const source = await layoutBox(page, 1);
  const target = await layoutBox(page, 2);
  expect(source && target).not.toBeNull();
  if (!source || !target) return;
  const before = await rowSnapshot(page);

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  // Up first, never sideways: the book must lift from the rising start.
  await touch("touchMove", { x: source.x, y: source.y - 20 });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  // Rise well clear, then come down over Volume 2's head.
  await touch("touchMove", { x: source.x, y: source.y - 120 });
  await touch("touchMove", {
    x: target.x,
    y: target.top + target.height * 0.25,
  });
  await page.waitForTimeout(20);
  // Live feedback: the target is outlined and the pill promises the stack —
  // but the target itself has not moved a pixel (outline only).
  await expect(page.getByTestId("edit-hud")).toContainText("Let go to stack");
  await expect(spine(page, 2)).toHaveClass(/is-stack-target/);
  expect(await rowSnapshot(page)).toEqual(before);
  await touch("touchEnd");

  await expect(page.getByTestId("stack").first()).toBeVisible();
  await expect(spine(page, 1)).toHaveCount(0);
  await expect(spine(page, 2)).toHaveCount(0);
});

test("a refused pile names both numbers and forms nothing", async ({ page }) => {
  // A board exactly as wide as its two spines plus their seam: a ~200 px pile
  // cannot fit. 31px per spine, one 11px seam.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 31 * 2 + SPINE_GAP_PX)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
    ],
  });
  const source = await liftSpine(page, 1);
  const target = await layoutBox(page, 2);
  expect(target).not.toBeNull();
  if (!target) return;
  await page.mouse.move(source.x, source.y - 120, { steps: 8 });
  await page.mouse.move(target.x, target.y - 40, { steps: 8 });
  await page.mouse.up();

  const notice = page.getByTestId("move-notice");
  await expect(notice).toBeVisible();
  await expect(notice).toContainText("needs");
  await expect(notice).toContainText("px free");
  await expect(page.getByTestId("stack")).toHaveCount(0);
  await expect(page.getByTestId("spine")).toHaveCount(2);
});

test("a lifted book dropped onto a pile joins it at the seam under the finger", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
  });
  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();
  const pileBox = await pile.boundingBox();
  const gamma = await layoutBox(page, 3);
  expect(pileBox).not.toBeNull();
  expect(gamma).not.toBeNull();
  if (!pileBox || !gamma) return;

  // Lift Gamma clear of the row, then lay it over the pile's upper half (the
  // seam on top, position 2).
  await page.mouse.move(gamma.x, gamma.y);
  await page.mouse.down();
  await page.mouse.move(gamma.x + 10, gamma.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await page.mouse.move(gamma.x, gamma.y - 120, { steps: 8 });
  await page.mouse.move(
    pileBox.x + pileBox.width / 2,
    pileBox.y + pileBox.height * 0.15,
    { steps: 8 },
  );
  await page.mouse.up();

  // The pile now holds three bands, bottom-first, with Gamma on top.
  await expect(
    page.locator('[data-testid="stack-band"][data-book-id]'),
  ).toHaveCount(3);
  const bands = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="stack-band"][data-book-id]',
      ),
    )
      .map((band) => ({
        id: Number(band.dataset.bookId),
        position: Number(band.dataset.position),
      }))
      .sort((left, right) => left.position - right.position)
      .map((band) => band.id),
  );
  expect(bands).toEqual([1, 2, 3]);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("an object can be lifted onto a pile through the depth control", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
    shelfObjects: [
      // Anchored to the pile's base, so `top` is a depth the shelf can honour.
      { id: 1, shelfId: 1, kind: "skull", depth: "front", bookId: 1, x: 0 },
    ],
  });
  // Objects lift only in Edit mode now.
  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  const object = page.getByTestId("shelf-object").first();
  const objectBox = await object.boundingBox();
  expect(objectBox).not.toBeNull();
  if (!objectBox) return;
  const grab = {
    x: objectBox.x + objectBox.width / 2,
    y: objectBox.y + objectBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await page.waitForTimeout(460);
  // The on-top option now exists, because the shelf holds a pile.
  const onTop = page.getByTestId("object-depth-top");
  await expect(onTop).toBeVisible();
  const optionBox = await onTop.boundingBox();
  expect(optionBox).not.toBeNull();
  if (!optionBox) return;
  await touch("touchMove", {
    x: optionBox.x + optionBox.width / 2,
    y: optionBox.y + optionBox.height / 2,
  });
  await page.waitForTimeout(20);
  await touch("touchEnd");
  await expect(object).toHaveAttribute("data-depth", "top");
});

test("a band dragged out of its pile stands up again", async ({ page }) => {
  await seed(page, fourBooks());
  // Form a pile first, with real touch, as a reader would.
  const touch = await touchInput(page);
  const one = await layoutBox(page, 1);
  const two = await layoutBox(page, 2);
  expect(one).not.toBeNull();
  expect(two).not.toBeNull();
  if (!one || !two) return;
  await touch("touchStart", { x: one.x, y: one.y });
  await touch("touchMove", { x: one.x + 10, y: one.y });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await touch("touchMove", { x: one.x, y: one.y - 120 });
  await page.waitForTimeout(20);
  await touch("touchMove", { x: two.x, y: two.y - 40 });
  await page.waitForTimeout(20);
  await touch("touchEnd");
  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();

  // Now drag the top band down and away from the pile: it stands up.
  const band = page
    .locator('[data-testid="stack-band"][data-book-id="1"]')
    .first();
  const bandBox = await band.boundingBox();
  const strip = await page.locator(".v4-books").first().boundingBox();
  expect(bandBox).not.toBeNull();
  expect(strip).not.toBeNull();
  if (!bandBox || !strip) return;
  await page.mouse.move(
    bandBox.x + bandBox.width / 2,
    bandBox.y + bandBox.height / 2,
  );
  await page.mouse.down();
  await page.mouse.move(
    bandBox.x + bandBox.width / 2 + 10,
    bandBox.y + bandBox.height / 2,
    { steps: 2 },
  );
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await page.mouse.move(strip.x + strip.width + 20, bandBox.y, { steps: 8 });
  await page.mouse.up();

  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveCount(1);
  // Only one band left, so the pile dissolves.
  await expect(page.getByTestId("stack")).toHaveCount(0);
});

test("a band dragged out of a pile and back keeps the pile's order", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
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
        // Three bands: taking one out leaves a pile, so the "and back" half
        // exercises a real re-add rather than a dissolve.
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
          { bookId: 3, position: 2, yawDeg: 18, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
  });
  await expect(page.getByTestId("stack")).toBeVisible();

  const orderOf = () =>
    page.evaluate(() =>
      Array.from(
        document.querySelectorAll<HTMLElement>(
          '[data-testid="stack-band"][data-book-id]',
        ),
      )
        .sort(
          (left, right) =>
            Number(left.dataset.position) - Number(right.dataset.position),
        )
        .map((band) => Number(band.dataset.bookId)),
    );
  expect(await orderOf()).toEqual([1, 2, 3]);

  // Take the top band out. It stands up as a spine.
  const band = page.getByTestId("stack-band").last();
  const bandBox = await band.boundingBox();
  const strip = await page.locator(".v4-books").first().boundingBox();
  expect(bandBox && strip).not.toBeNull();
  if (!bandBox || !strip) return;
  await page.mouse.move(
    bandBox.x + bandBox.width / 2,
    bandBox.y + bandBox.height / 2,
  );
  await page.mouse.down();
  await page.mouse.move(
    bandBox.x + bandBox.width / 2 + 10,
    bandBox.y + bandBox.height / 2,
    { steps: 2 },
  );
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await page.mouse.move(strip.x + strip.width + 20, bandBox.y, { steps: 8 });
  await page.mouse.up();

  const gamma = page.locator('[data-testid="spine"][data-book-id="3"]');
  await expect(gamma).toHaveCount(1);
  await page.waitForTimeout(120);

  // And back on: lift it over the pile and drop it.
  const standing = await layoutBox(page, 3);
  const pileBox = await page.getByTestId("stack").first().boundingBox();
  expect(standing && pileBox).not.toBeNull();
  if (!standing || !pileBox) return;
  await page.mouse.move(standing.x, standing.y);
  await page.mouse.down();
  await page.mouse.move(standing.x + 10, standing.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await page.mouse.move(standing.x, standing.y - 120, { steps: 8 });
  await page.mouse.move(
    pileBox.x + pileBox.width / 2,
    pileBox.y + pileBox.height * 0.15,
    { steps: 8 },
  );
  await page.mouse.up();

  // The pile is whole again and Gamma, which left last, is back on top.
  expect(await orderOf()).toEqual([1, 2, 3]);
});

test("a frame on top stands on the cover, turned with the top book", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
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
      {
        id: 1,
        shelfId: 1,
        kind: "frame",
        depth: "top",
        bookId: 1,
        x: 60,
      },
    ],
  });

  const object = page.getByTestId("shelf-object").first();
  await expect(object).toBeVisible();
  await expect(object).toHaveAttribute("data-depth", "top");

  // Both painted bottom corners lie on the cover's mid-depth line (the
  // line joining the top face's short-edge midpoints), within 1.5 px —
  // the frame stands on the paper, turned with the book, not pasted on
  // its front lip. The top band here is yawed 18°, so a horizontal base
  // misses this line by ~4px across a frame's width.
  const [lineA, lineB] = await coverMidLine(page);
  const [left, right] = await objectBottomCorners(page);
  expect(distanceToLine(left, lineA, lineB)).toBeLessThanOrEqual(1.5);
  expect(distanceToLine(right, lineA, lineB)).toBeLessThanOrEqual(1.5);
});

test("a frame on a fully turned top book still stands on the cover", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
          { bookId: 3, position: 2, yawDeg: 45, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "frame", depth: "top", bookId: 1, x: 60 },
    ],
  });
  const object = page.getByTestId("shelf-object").first();
  await expect(object).toBeVisible();
  const [lineA, lineB] = await coverMidLine(page);
  const [left, right] = await objectBottomCorners(page);
  expect(distanceToLine(left, lineA, lineB)).toBeLessThanOrEqual(1.5);
  expect(distanceToLine(right, lineA, lineB)).toBeLessThanOrEqual(1.5);
});

test("the on-top seat holds at desktop width too", async ({ page }) => {
  // There is no scale layer, so the painted geometry is css pixels at every
  // width; a wider case must not move the seat. The ticket asks for both
  // scales, so this asserts the same 1.5 px at a desktop viewport.
  await page.setViewportSize({ width: 1100, height: 900 });
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "Beta", 1, 1),
      mockBook(3, "Gamma", 1, 2),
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
      { id: 1, shelfId: 1, kind: "skull", depth: "top", bookId: 1, x: 0 },
    ],
  });
  const object = page.getByTestId("shelf-object").first();
  await expect(object).toBeVisible();
  const [lineA, lineB] = await coverMidLine(page);
  const [left, right] = await objectBottomCorners(page);
  expect(distanceToLine(left, lineA, lineB)).toBeLessThanOrEqual(1.5);
  expect(distanceToLine(right, lineA, lineB)).toBeLessThanOrEqual(1.5);
});

test("several objects rest on one pile top without painting over each other", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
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
      { id: 1, shelfId: 1, kind: "globe", depth: "top", bookId: 1, x: 5 },
      { id: 2, shelfId: 1, kind: "frame", depth: "top", bookId: 1, x: 105 },
    ],
  });
  const globe = page.locator('[data-object-kind="globe"]').first();
  const frame = page.locator('[data-object-kind="frame"]').first();
  await expect(globe).toBeVisible();
  await expect(frame).toBeVisible();
  await expect(globe).toHaveAttribute("data-depth", "top");
  await expect(frame).toHaveAttribute("data-depth", "top");
  const globeBox = await globe.boundingBox();
  const frameBox = await frame.boundingBox();
  expect(globeBox).not.toBeNull();
  expect(frameBox).not.toBeNull();
  if (!globeBox || !frameBox) return;
  // Painted side by side: the frame starts where the globe ends (≤2px).
  expect(frameBox.x).toBeGreaterThanOrEqual(globeBox.x + globeBox.width - 2);
});

test("dragging a third object onto a full stack top is refused, never bumped", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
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
      { id: 1, shelfId: 1, kind: "globe", depth: "top", bookId: 1, x: 50 },
      { id: 2, shelfId: 1, kind: "skull", depth: "front", bookId: 1, x: 0 },
    ],
  });
  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
  const skull = page.locator('[data-object-kind="skull"]').first();
  const skullBox = await skull.boundingBox();
  const pileBox = await page.getByTestId("stack").first().boundingBox();
  expect(skullBox).not.toBeNull();
  expect(pileBox).not.toBeNull();
  if (!skullBox || !pileBox) return;
  const grab = {
    x: skullBox.x + skullBox.width / 2,
    y: skullBox.y + skullBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await page.waitForTimeout(460);
  const onTop = page.getByTestId("object-depth-top");
  await expect(onTop).toBeVisible();
  const optionBox = await onTop.boundingBox();
  expect(optionBox).not.toBeNull();
  if (!optionBox) return;
  await touch("touchMove", {
    x: optionBox.x + optionBox.width / 2,
    y: optionBox.y + optionBox.height / 2,
  });
  await page.waitForTimeout(30);
  // Carry the skull onto the pile's centre, over the globe.
  await touch("touchMove", {
    x: pileBox.x + pileBox.width / 2,
    y: pileBox.y + pileBox.height * 0.3,
  });
  await page.waitForTimeout(60);
  await touch("touchEnd");
  await page.waitForTimeout(250);

  // Refused: the skull stays in front, and the globe was not bumped.
  await expect(skull).toHaveAttribute("data-depth", "front");
  const globe = page.locator('[data-object-kind="globe"]').first();
  await expect(globe).toHaveAttribute("data-depth", "top");
  await expect(globe).toHaveAttribute("data-object-x", "50");
});

test("the tallest legal pile is not clipped by the cavity", async ({ page }) => {
  // Seven books: the widest legal pile. The service refuses more; this asserts
  // the legal one fits inside the 264 px cavity rather than painting past it.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: Array.from({ length: 6 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: Array.from({ length: 6 }, (_, index) => ({
          bookId: index + 1,
          position: index,
          yawDeg: index % 2 === 0 ? 18 : -9,
          dxPx: 0,
          dzPx: 0,
        })),
      },
    ],
  });
  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();
  const cavity = await page.locator(".v4-cavity").first().boundingBox();
  const pileBox = await pile.boundingBox();
  expect(cavity).not.toBeNull();
  expect(pileBox).not.toBeNull();
  if (!cavity || !pileBox) return;
  // Nothing paints above the cavity's head.
  expect(pileBox.y).toBeGreaterThanOrEqual(cavity.y - 0.5);
  const height = Number(await pile.getAttribute("data-stack-height"));
  expect(height).toBeLessThanOrEqual(264);
});

test("a pile paints over no standing spine at pitch 10", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: Array.from({ length: 5 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    stacks: [
      {
        stackId: 3,
        shelfId: 1,
        bands: [
          { bookId: 3, position: 0, yawDeg: 18, dxPx: 0, dzPx: 0 },
          { bookId: 4, position: 1, yawDeg: -9, dxPx: 0, dzPx: 0 },
        ],
      },
    ],
  });
  const overlaps = await page.evaluate(() => {
    const pile = document.querySelector<HTMLElement>(".v4-stack-item");
    if (!pile) return -1;
    const pileBox = pile.getBoundingClientRect();
    const piled = new Set(
      Array.from(pile.querySelectorAll("[data-book-id]")).map((element) =>
        Number(element.getAttribute("data-book-id")),
      ),
    );
    let overlaps = 0;
    for (const spine of Array.from(
      document.querySelectorAll<HTMLElement>(".v4-books > .spine"),
    )) {
      if (piled.has(Number(spine.dataset.bookId))) continue;
      const box = spine.getBoundingClientRect();
      const horizontal =
        Math.min(pileBox.right, box.right) - Math.max(pileBox.left, box.left);
      const vertical =
        Math.min(pileBox.bottom, box.bottom) - Math.max(pileBox.top, box.top);
      if (horizontal > 0.5 && vertical > 0.5) overlaps += 1;
    }
    return overlaps;
  });
  expect(overlaps).toBe(0);
});

test("a band's sideways drag inside its pile places its pose, not reorder", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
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
  });
  await expect(page.getByTestId("stack")).toBeVisible();

  const bands = () =>
    page.evaluate(() =>
      Array.from(
        document.querySelectorAll<HTMLElement>(
          '[data-testid="stack-band"][data-book-id]',
        ),
      )
        .sort(
          (left, right) =>
            Number(left.dataset.position) - Number(right.dataset.position),
        )
        .map((band) => ({
          id: Number(band.dataset.bookId),
          position: Number(band.dataset.position),
        })),
    );
  expect(await bands()).toEqual([
    { id: 1, position: 0 },
    { id: 2, position: 1 },
    { id: 3, position: 2 },
  ]);

  // Drag the top band sideways but stay level with the pile: the travel is
  // horizontal, so the band places (stores its pose) instead of reordering.
  const band = page.locator('[data-testid="stack-band"][data-book-id="3"]');
  const bandBox = await band.boundingBox();
  expect(bandBox).not.toBeNull();
  if (!bandBox) return;
  await page.mouse.move(
    bandBox.x + bandBox.width / 2,
    bandBox.y + bandBox.height / 2,
  );
  await page.mouse.down();
  await page.mouse.move(
    bandBox.x + bandBox.width / 2 + 10,
    bandBox.y + bandBox.height / 2,
    { steps: 2 },
  );
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await page.mouse.move(bandBox.x + bandBox.width / 2 + 40, bandBox.y + bandBox.height / 2, {
    steps: 8,
  });
  await page.mouse.up();
  await page.waitForTimeout(200);

  // The pose command ran; the order is untouched.
  expect(await bands()).toEqual([
    { id: 1, position: 0 },
    { id: 2, position: 1 },
    { id: 3, position: 2 },
  ]);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("a band's vertical drag inside its pile still reorders", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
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
  });
  await expect(page.getByTestId("stack")).toBeVisible();

  // Drag the middle band down and to the pile's bottom seam: vertical travel
  // dominates, so the band reorders below the base.
  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await band.boundingBox();
  const pile = await page.getByTestId("stack").first().boundingBox();
  expect(bandBox).not.toBeNull();
  expect(pile).not.toBeNull();
  if (!bandBox || !pile) return;
  await page.mouse.move(
    bandBox.x + bandBox.width / 2,
    bandBox.y + bandBox.height / 2,
  );
  await page.mouse.down();
  await page.mouse.move(
    bandBox.x + bandBox.width / 2 + 10,
    bandBox.y + bandBox.height / 2,
    { steps: 2 },
  );
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  await page.mouse.move(
    pile.x + pile.width / 2,
    pile.y + pile.height * 0.85,
    { steps: 10 },
  );
  await page.mouse.up();
  await page.waitForTimeout(200);

  const bands = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="stack-band"][data-book-id]',
      ),
    )
      .sort(
        (left, right) =>
          Number(left.dataset.position) - Number(right.dataset.position),
      )
      .map((band) => Number(band.dataset.bookId)),
  );
  // Beta moved below Alpha: bottom-first order changed.
  expect(bands[0]).toBe(2);
  expect(bands.length).toBe(3);
});

test("a band dropped onto a neighbouring spine's upper half forms without a lift", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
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
        ],
      },
    ],
  });
  await expect(page.getByTestId("stack")).toBeVisible();

  // The top band leaves its pile and is released on Delta's upper half: the
  // grab-and-lay path forms a pile of [Delta, Beta] without a hold-and-lift.
  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await band.boundingBox();
  expect(bandBox).not.toBeNull();
  if (!bandBox) return;
  await page.mouse.move(
    bandBox.x + bandBox.width / 2,
    bandBox.y + bandBox.height / 2,
  );
  await page.mouse.down();
  await page.mouse.move(
    bandBox.x + bandBox.width / 2 + 10,
    bandBox.y + bandBox.height / 2,
    { steps: 2 },
  );
  await page.waitForTimeout(20);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"], [data-testid="spine-drag-ghost"]'),
  ).toBeVisible();
  const delta = page.locator('[data-testid="spine"][data-book-id="4"]');
  const deltaBox = await delta.boundingBox();
  expect(deltaBox).not.toBeNull();
  if (!deltaBox) return;
  await page.mouse.move(
    deltaBox.x + deltaBox.width / 2,
    deltaBox.y + deltaBox.height * 0.25,
    { steps: 10 },
  );
  await page.mouse.up();
  await page.waitForTimeout(250);

  const bands = await page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid="stack-band"][data-book-id]',
      ),
    )
      .sort(
        (left, right) =>
          Number(left.dataset.position) - Number(right.dataset.position),
      )
      .map((band) => Number(band.dataset.bookId)),
  );
  // Delta is the base (the book under the finger), Beta lies on top. Alpha
  // dissolved from its own pile when Beta left it (a pile of one dissolves),
  // so it stands again.
  expect(bands).toEqual([4, 2]);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveCount(1);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("a pile the drawn case cannot paint is refused, not clipped", async ({
  page,
}) => {
  // A stored 640 px shelf is wider than the phone's drawn case (~352). Six
  // books fit that floor plan, but a pile's footprint replaces two spines with
  // one long lying book and no longer fits the case. The refusal must come
  // before the command, with the numbers, and nothing may paint past the edge.
  await seed(page, sixBooks());
  const source = await layoutBox(page, 1);
  const target = await layoutBox(page, 4);
  expect(source).not.toBeNull();
  expect(target).not.toBeNull();
  if (!source || !target) return;

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  // A direct drag that rises: no hold, and the rise is what makes a lay legal.
  await touch("touchMove", { x: source.x + 40, y: source.y - 30 });
  await page.waitForTimeout(40);
  await touch("touchMove", { x: target.x, y: target.top + target.height * 0.3 });
  await page.waitForTimeout(60);
  await touch("touchEnd");

  const notice = page.getByTestId("move-notice");
  await expect(notice).toBeVisible();
  await expect(notice).toContainText("no room left");
  await expect(notice).toContainText("px free");
  await expect(page.getByTestId("stack")).toHaveCount(0);

  const overflow = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(".v4-cavity .spines");
    if (!strip) return null;
    const edge = strip.getBoundingClientRect().right + 0.5;
    return Array.from(
      document.querySelectorAll<HTMLElement>(".v4-books > .spine"),
    )
      .map((spine) => spine.getBoundingClientRect().right)
      .filter((right) => right > edge).length;
  });
  expect(overflow).toBe(0);
});

test("a sideways carry that dwells over a neighbour stacks without a rise", async ({
  page,
}) => {
  // Forgiving dwell: hold the lifted book over the target at the row's own
  // height (no upward displacement at all) for >150ms — the outline appears
  // and the release stacks instead of reordering.
  await seed(page, fourBooks());
  const source = await layoutBox(page, 1);
  const target = await layoutBox(page, 2);
  expect(source && target).not.toBeNull();
  if (!source || !target) return;
  const before = await rowSnapshot(page);

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  await touch("touchMove", { x: source.x + 14, y: source.y });
  await page.waitForTimeout(20);
  await expect(page.locator('[data-testid="spine-drag-ghost"]')).toBeVisible();
  // Sideways only, at the source's own height (inside the zone), then dwell.
  // No intermediate "not outlined yet" assertion: the dwell matures on a
  // 150 ms wall clock, so any negative check races its own poll under load
  // (the timing rule itself is pinned deterministically in
  // tests/unit/stack-drag.test.ts). The outline appearing at all, with the
  // row unreordered, is the dwell's observable outcome.
  await touch("touchMove", { x: target.x, y: source.y });
  await expect(spine(page, 2)).toHaveClass(/is-stack-target/);
  expect(await rowSnapshot(page)).toEqual(before);
  await touch("touchEnd");

  await expect(page.getByTestId("stack").first()).toBeVisible();
  await expect(spine(page, 1)).toHaveCount(0);
  await expect(spine(page, 2)).toHaveCount(0);
});

test("a quick flick up and over stacks in one motion", async ({ page }) => {
  await seed(page, fourBooks());
  const source = await layoutBox(page, 1);
  const target = await layoutBox(page, 2);
  expect(source && target).not.toBeNull();
  if (!source || !target) return;

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  await touch("touchMove", { x: source.x + 8, y: source.y - 30 });
  await touch("touchMove", {
    x: target.x,
    y: target.top + target.height * 0.3,
  });
  await page.waitForTimeout(16);
  await expect(spine(page, 2)).toHaveClass(/is-stack-target/);
  await touch("touchEnd");

  await expect(page.getByTestId("stack").first()).toBeVisible();
  await expect(spine(page, 1)).toHaveCount(0);
});

test("a drop just outside the target's edge still stacks; low beside it reorders", async ({
  page,
}) => {
  await seed(page, fourBooks());
  const source = await layoutBox(page, 1);
  const target = await layoutBox(page, 2);
  expect(source && target).not.toBeNull();
  if (!source || !target) return;

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  await touch("touchMove", { x: source.x, y: source.y - 80 });
  await page.waitForTimeout(20);
  // 13px past the target's left edge: inside the 20px-expanded zone.
  const zone = await page.evaluate((bookId) => {
    const el = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${bookId}"]`,
    );
    if (!el) return null;
    const strip = el.closest<HTMLElement>(".spines");
    const stripRect = strip?.getBoundingClientRect();
    if (!stripRect) return null;
    return {
      x: stripRect.left + el.offsetLeft - 13,
      centreY: stripRect.top + el.offsetHeight * 0.3,
    };
  }, 2);
  expect(zone).not.toBeNull();
  if (!zone) return;
  await touch("touchMove", { x: zone.x, y: zone.centreY });
  await page.waitForTimeout(30);
  await expect(spine(page, 2)).toHaveClass(/is-stack-target/);
  await touch("touchEnd");
  await expect(page.getByTestId("stack").first()).toBeVisible();
});

test("a release in the target's lower third reorders instead of stacking", async ({
  page,
}) => {
  await seed(page, fourBooks());
  const source2 = await layoutBox(page, 1);
  const target2 = await layoutBox(page, 2);
  expect(source2 && target2).not.toBeNull();
  if (!source2 || !target2) return;
  const touch2 = await touchInput(page);
  await touch2("touchStart", { x: source2.x, y: source2.y });
  await touch2("touchMove", { x: source2.x, y: source2.y - 80 });
  await page.waitForTimeout(20);
  await touch2("touchMove", {
    x: target2.x,
    y: target2.top + target2.height * 0.85,
  });
  await page.waitForTimeout(30);
  await expect(spine(page, 2)).not.toHaveClass(/is-stack-target/);
  await touch2("touchEnd");
  await expect(page.getByTestId("stack")).toHaveCount(0);
  await expect(spine(page, 1)).toBeVisible();
});

test("a drop at a pile's edge joins the pile", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 1, 1),
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 1, 3),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  const pile = page.getByTestId("stack").first();
  await expect(pile).toBeVisible();
  const pileBox = await pile.boundingBox();
  const source = await layoutBox(page, 4);
  expect(pileBox && source).not.toBeNull();
  if (!pileBox || !source) return;

  const touch = await touchInput(page);
  await touch("touchStart", { x: source.x, y: source.y });
  await touch("touchMove", { x: source.x, y: source.y - 90 });
  await page.waitForTimeout(20);
  // Just past the pile's right edge, at its mid-height: inside the zone.
  await touch("touchMove", {
    x: pileBox.x + pileBox.width + 14,
    y: pileBox.y + pileBox.height * 0.5,
  });
  await page.waitForTimeout(30);
  await expect(pile).toHaveClass(/is-stack-target/);
  await touch("touchEnd");

  await expect(spine(page, 4)).toHaveCount(0);
  const bands = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const stacks = await platform.listStacks();
    return stacks[0]?.bands.map((band) => band.bookId) ?? [];
  });
  expect(bands).toContain(4);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
});

test("the top band of a pile restacks onto another pile (no already-stacked refusal)", async ({
  page,
}) => {
  // A wide viewport so two piles fit the drawn case side by side.
  await page.setViewportSize({ width: 900, height: 800 });
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 900)],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 1, 1),
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 1, 3),
      mockBook(5, "Volume 5", 1, 4),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
      {
        stackId: 3,
        shelfId: 1,
        bands: [
          { bookId: 3, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 4, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  const topBand = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await topBand.boundingBox();
  const targetPile = page.locator(
    '[data-testid="stack"][data-stack-id="3"]',
  );
  const pileBox = await targetPile.boundingBox();
  expect(bandBox && pileBox).not.toBeNull();
  if (!bandBox || !pileBox) return;

  const touch = await touchInput(page);
  await touch("touchStart", {
    x: bandBox.x + bandBox.width / 2,
    y: bandBox.y + bandBox.height / 2,
  });
  await touch("touchMove", {
    x: bandBox.x + bandBox.width / 2 + 24,
    y: bandBox.y + bandBox.height / 2,
  });
  await page.waitForTimeout(30);
  await touch("touchMove", {
    x: pileBox.x + pileBox.width / 2,
    y: pileBox.y + pileBox.height * 0.5,
  });
  await page.waitForTimeout(40);
  await expect(targetPile).toHaveClass(/is-stack-target/);
  await touch("touchEnd");
  await page.waitForTimeout(250);

  // Book 2 left pile A (now dissolved to a lone standing book 1) and joined
  // pile B — with no bare refusal notice on the way.
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
  const stacks = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  expect(stacks).toHaveLength(1);
  expect(stacks[0].stackId).toBe(3);
  expect(stacks[0].bands.map((band) => band.bookId)).toContain(2);
  await expect(spine(page, 1)).toBeVisible();
});

test("a long-press on a stacked band never selects its lettering", async ({
  page,
}) => {
  // On the phone, Android's WebView started a text selection (and dragged
  // it with the finger) on a long-press of a band's SVG title, so the band
  // never lifted. Desktop Chromium does not reproduce that native gesture,
  // so the guard here is the surface itself: computed `user-select: none`
  // on the band, its svg, its text and its spine art, the lettering taking
  // no pointer events, and an empty selection through a >=600ms hold.
  const strip =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='60' height='440'%3E%3Crect width='60' height='440' fill='%237a2a3a'/%3E%3C/svg%3E";
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      {
        ...mockBook(2, "Volume 2", 1, 1),
        authors: ["Some Author"],
        spineDataUrl: strip,
      },
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 1, 3),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  await expect(page.getByTestId("stack")).toBeVisible();
  await page.evaluate(() => {
    const w = window as unknown as { __selectionChanges: number };
    w.__selectionChanges = 0;
    document.addEventListener("selectionchange", () => {
      w.__selectionChanges += 1;
    });
  });

  const surface = await page.evaluate(() => {
    const band = document.querySelector(
      '[data-testid="stack-band"][data-book-id="2"]',
    );
    const svg = document.querySelector('[data-testid="stack"] svg');
    return {
      band: band ? getComputedStyle(band).userSelect : null,
      svg: svg ? getComputedStyle(svg).userSelect : null,
      texts: Array.from(band?.querySelectorAll("text") ?? []).map(
        (text) => getComputedStyle(text).userSelect,
      ),
      textPointerEvents: Array.from(band?.querySelectorAll("text") ?? []).map(
        (text) => getComputedStyle(text).pointerEvents,
      ),
      images: Array.from(band?.querySelectorAll("image") ?? []).map((image) => ({
        userSelect: getComputedStyle(image).userSelect,
        pointerEvents: getComputedStyle(image).pointerEvents,
      })),
    };
  });
  expect(surface.band).toBe("none");
  expect(surface.svg).toBe("none");
  expect(surface.texts.length).toBeGreaterThan(0);
  expect(surface.texts.every((value) => value === "none")).toBe(true);
  expect(surface.textPointerEvents.every((value) => value === "none")).toBe(
    true,
  );
  expect(surface.images.length).toBeGreaterThan(0);
  expect(
    surface.images.every(
      (image) => image.userSelect === "none" && image.pointerEvents === "none",
    ),
  ).toBe(true);

  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await band.boundingBox();
  expect(bandBox).not.toBeNull();
  if (!bandBox) return;
  const centre = {
    x: bandBox.x + bandBox.width / 2,
    y: bandBox.y + bandBox.height / 2,
  };
  const selection = () =>
    page.evaluate(() => {
      const sel = window.getSelection();
      const w = window as unknown as { __selectionChanges: number };
      return {
        text: sel?.toString() ?? null,
        rangeCount: sel?.rangeCount ?? null,
        changes: w.__selectionChanges,
      };
    });

  const touch = await touchInput(page);
  await touch("touchStart", centre);
  // Past the WebView's long-press threshold, with no travel at all: the
  // press-held lift shows, and nothing is selected.
  await page.waitForTimeout(650);
  await expect(band).toHaveClass(/is-pressing/);
  expect(await selection()).toEqual({ text: "", rangeCount: 0, changes: 0 });

  // A hold followed by travel lifts the band instead of extending a
  // selection across its lettering.
  await touch("touchMove", { x: centre.x + 24, y: centre.y });
  await page.waitForTimeout(60);
  expect(await selection()).toEqual({ text: "", rangeCount: 0, changes: 0 });
  await touch("touchEnd");
  await page.waitForTimeout(200);
  expect(await selection()).toEqual({ text: "", rangeCount: 0, changes: 0 });
  // A long hold is not a tap: it opens nothing.
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
});

test("hold-then-drag a top band onto another pile restacks, with no selection", async ({
  page,
}) => {
  // The on-device sequence that failed: hold in one touch past the
  // selection threshold, then travel and release over another pile.
  await page.setViewportSize({ width: 900, height: 800 });
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 900)],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 1, 1),
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 1, 3),
      mockBook(5, "Volume 5", 1, 4),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
      {
        stackId: 3,
        shelfId: 1,
        bands: [
          { bookId: 3, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 4, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  const before = await rowSnapshot(page);
  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await band.boundingBox();
  const targetPile = page.locator(
    '[data-testid="stack"][data-stack-id="3"]',
  );
  const pileBox = await targetPile.boundingBox();
  expect(bandBox && pileBox).not.toBeNull();
  if (!bandBox || !pileBox) return;
  const centre = {
    x: bandBox.x + bandBox.width / 2,
    y: bandBox.y + bandBox.height / 2,
  };

  const touch = await touchInput(page);
  await touch("touchStart", centre);
  await page.waitForTimeout(650);
  await expect(band).toHaveClass(/is-pressing/);
  // The same touch now travels: lift, carry to the other pile, release.
  await touch("touchMove", { x: centre.x + 24, y: centre.y });
  await page.waitForTimeout(40);
  await expect(page.locator('[data-testid="stack-band-drag-ghost"]')).toBeVisible();
  // The lifted band's ghost surface is selection-proof too.
  const ghostUserSelect = await page.evaluate(() => {
    const ghost = document.querySelector(
      '[data-testid="stack-band-drag-ghost"] svg',
    );
    return ghost ? getComputedStyle(ghost).userSelect : null;
  });
  expect(ghostUserSelect).toBe("none");
  expect(await rowSnapshot(page)).toEqual(before);
  await touch("touchMove", {
    x: pileBox.x + pileBox.width / 2,
    y: pileBox.y + pileBox.height * 0.5,
  });
  await page.waitForTimeout(40);
  await expect(targetPile).toHaveClass(/is-stack-target/);
  await touch("touchEnd");
  await page.waitForTimeout(250);

  await expect(page.getByTestId("move-notice")).toHaveCount(0);
  const stacks = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  expect(stacks).toHaveLength(1);
  expect(stacks[0].stackId).toBe(3);
  expect(stacks[0].bands.map((band) => band.bookId)).toContain(2);
  await expect(spine(page, 1)).toBeVisible();
  const selection = await page.evaluate(() => {
    const sel = window.getSelection();
    return { text: sel?.toString() ?? null, rangeCount: sel?.rangeCount ?? null };
  });
  expect(selection).toEqual({ text: "", rangeCount: 0 });
});

test("a dragged band carries its spine lettering on the ghost, exactly once", async ({
  page,
}) => {
  // The reported bug: lifting a stacked book stripped its title/author from
  // the ghost for the whole drag. The ghost must wear the settled band's own
  // label — art, gold rules, title, author — inside its front face, while
  // the source slot fades blank so no second copy ever shows.
  const strip =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='60' height='440'%3E%3Crect width='60' height='440' fill='%237a2a3a'/%3E%3C/svg%3E";
  await page.setViewportSize({ width: 900, height: 800 });
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 900)],
    books: [
      { ...mockBook(1, "Volume 1", 1, 0), authors: ["Alice One"] },
      {
        ...mockBook(2, "Volume 2", 1, 1),
        authors: ["Bob Two"],
        spineDataUrl: strip,
      },
      { ...mockBook(3, "Volume 3", 1, 2), authors: ["Cara Three"] },
      { ...mockBook(4, "Volume 4", 1, 3), authors: ["Dan Four"] },
      mockBook(5, "Volume 5", 1, 4),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
      {
        stackId: 3,
        shelfId: 1,
        bands: [
          { bookId: 3, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 4, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  await expect(page.getByTestId("stack")).toHaveCount(2);
  const settled = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(settled.docTitleCount).toBe(1);
  expect(settled.sourceBandTexts).toEqual(["VOLUME 2", "BOB TWO"]);

  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await band.boundingBox();
  const targetPile = page.locator('[data-testid="stack"][data-stack-id="3"]');
  const pileBox = await targetPile.boundingBox();
  expect(bandBox && pileBox).not.toBeNull();
  if (!bandBox || !pileBox) return;
  const centre = {
    x: bandBox.x + bandBox.width / 2,
    y: bandBox.y + bandBox.height / 2,
  };

  const touch = await touchInput(page);
  await touch("touchStart", centre);
  await page.waitForTimeout(650);
  await expect(band).toHaveClass(/is-pressing/);
  await touch("touchMove", { x: centre.x + 24, y: centre.y });
  await page.waitForTimeout(60);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"]'),
  ).toBeVisible();

  // Mid-drag: the ghost wears the whole label, inside its front face, and it
  // is the only copy on the page — the source slot faded blank (opacity
  // kept, lettering gone), and the lettering still takes no press.
  const mid = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(mid.ghostTexts).toEqual(["VOLUME 2", "BOB TWO"]);
  expect(mid.ghostLines).toBe(2);
  expect(mid.ghostImages).toBeGreaterThan(0);
  expect(mid.docTitleCount).toBe(1);
  expect(mid.sourceBandTexts).toEqual([]);
  expect(mid.sourceBandOpacity).toBe("0.2");
  expect(mid.ghostPointerEvents.every((value) => value === "none")).toBe(true);
  expect(mid.ghostUserSelect.every((value) => value === "none")).toBe(true);
  expect(mid.ghostSvgUserSelect).toBe("none");
  expect(mid.titleRect && mid.frontRect).not.toBeNull();
  if (!mid.titleRect || !mid.frontRect) return;
  expect(mid.titleRect.width).toBeGreaterThan(10);
  expect(mid.titleRect.height).toBeGreaterThan(2);
  const eps = 2;
  expect(mid.titleRect.x).toBeGreaterThanOrEqual(mid.frontRect.x - eps);
  expect(mid.titleRect.y).toBeGreaterThanOrEqual(mid.frontRect.y - eps);
  expect(mid.titleRect.x + mid.titleRect.width).toBeLessThanOrEqual(
    mid.frontRect.x + mid.frontRect.width + eps,
  );
  expect(mid.titleRect.y + mid.titleRect.height).toBeLessThanOrEqual(
    mid.frontRect.y + mid.frontRect.height + eps,
  );

  // Carry it over the other pile: still exactly one copy, on the ghost.
  await touch("touchMove", {
    x: pileBox.x + pileBox.width / 2,
    y: pileBox.y + pileBox.height * 0.5,
  });
  await page.waitForTimeout(40);
  await expect(targetPile).toHaveClass(/is-stack-target/);
  const over = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(over.ghostTexts).toEqual(["VOLUME 2", "BOB TWO"]);
  expect(over.docTitleCount).toBe(1);

  await touch("touchEnd");
  await page.waitForTimeout(250);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"]'),
  ).toHaveCount(0);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
  const stacks = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  expect(stacks).toHaveLength(1);
  expect(stacks[0].stackId).toBe(3);
  expect(stacks[0].bands.map((entry) => entry.bookId)).toContain(2);
  // After the restack the settled band shows its lettering exactly once.
  const after = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(after.docTitleCount).toBe(1);
  expect(after.sourceBandOpacity).toBe("1");
  expect(after.sourceBandTexts).toEqual(["VOLUME 2", "BOB TWO"]);
  await expect(spine(page, 1)).toBeVisible();
});

test("a cancelled band drag settles back with its lettering exactly once", async ({
  page,
}) => {
  // A non-art band (gradient front, no spine strip): the ghost still carries
  // title + author + gold rules, and a release that lands nowhere puts the
  // book home with its lettering intact, once.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      { ...mockBook(1, "Volume 1", 1, 0), authors: ["Alice One"] },
      {
        ...mockBook(2, "Volume 2", 1, 1),
        authors: ["Bob Two"],
        spineStyle: "cloth",
      },
      { ...mockBook(3, "Volume 3", 1, 2), authors: ["Cara Three"] },
      { ...mockBook(4, "Volume 4", 1, 3), authors: ["Dan Four"] },
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  await expect(page.getByTestId("stack")).toBeVisible();
  const settled = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(settled.docTitleCount).toBe(1);

  const band = page.locator('[data-testid="stack-band"][data-book-id="2"]');
  const bandBox = await band.boundingBox();
  expect(bandBox).not.toBeNull();
  if (!bandBox) return;
  const centre = {
    x: bandBox.x + bandBox.width / 2,
    y: bandBox.y + bandBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", centre);
  await page.waitForTimeout(650);
  await touch("touchMove", { x: centre.x + 50, y: centre.y - 90 });
  await page.waitForTimeout(80);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"]'),
  ).toBeVisible();

  const mid = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(mid.ghostTexts).toEqual(["VOLUME 2", "BOB TWO"]);
  expect(mid.ghostLines).toBe(2);
  expect(mid.ghostImages).toBe(0);
  expect(mid.docTitleCount).toBe(1);
  expect(mid.sourceBandTexts).toEqual([]);
  expect(mid.ghostPointerEvents.every((value) => value === "none")).toBe(true);
  expect(mid.titleRect && mid.frontRect).not.toBeNull();
  if (mid.titleRect && mid.frontRect) {
    const eps = 2;
    expect(mid.titleRect.x).toBeGreaterThanOrEqual(mid.frontRect.x - eps);
    expect(mid.titleRect.y).toBeGreaterThanOrEqual(mid.frontRect.y - eps);
    expect(mid.titleRect.x + mid.titleRect.width).toBeLessThanOrEqual(
      mid.frontRect.x + mid.frontRect.width + eps,
    );
    expect(mid.titleRect.y + mid.titleRect.height).toBeLessThanOrEqual(
      mid.frontRect.y + mid.frontRect.height + eps,
    );
  }
  // Phone-size evidence of the lifted band wearing its lettering.
  await page.screenshot({
    path: ".scratch/shelf-scenes/stack-compare/drag-ghost-after.png",
  });

  // Release away from any target: the band settles back where it was.
  await touch("touchMove", { x: centre.x + 40, y: centre.y - 120 });
  await page.waitForTimeout(80);
  await touch("touchEnd");
  await page.waitForTimeout(500);
  await expect(
    page.locator('[data-testid="stack-band-drag-ghost"]'),
  ).toHaveCount(0);
  await expect(page.getByTestId("move-notice")).toHaveCount(0);
  const after = await bandLabelSnapshot(page, 2, "VOLUME 2");
  expect(after.docTitleCount).toBe(1);
  expect(after.sourceBandOpacity).toBe("1");
  expect(after.sourceBandTexts).toEqual(["VOLUME 2", "BOB TWO"]);
  const stacks = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listStacks();
  });
  expect(stacks).toHaveLength(1);
  expect(stacks[0].stackId).toBe(1);
  expect(stacks[0].bands.map((entry) => entry.bookId)).toEqual([1, 2]);
});

test("a quick tap on a band still opens its book", async ({ page }) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [mockShelf(1, 0, 640)],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 1, 1),
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 1, 3),
    ],
    stacks: [
      {
        stackId: 1,
        shelfId: 1,
        bands: [
          { bookId: 1, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 2, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
  });
  await expect(page.getByTestId("stack")).toBeVisible();
  await page
    .locator('[data-testid="stack-band"][data-book-id="2"]')
    .tap();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await expect(page.getByTestId("book-detail")).toContainText("Volume 2");
});
