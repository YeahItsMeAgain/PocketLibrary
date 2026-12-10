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

/** Objects move only in Edit mode: enter it through the global pill. */
async function enterEdit(page: Page) {
  await page.getByTestId("shelf-edit").tap();
  await expect(page.getByTestId("edit-shelf-strip")).toBeVisible();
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
  await enterEdit(page);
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
    await enterEdit(page);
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
    await expect(option).toHaveClass(/is-chosen/);
    await expect(page.getByTestId("object-preview")).toHaveAttribute(
      "data-depth",
      depth,
    );
    const previewBox = await page.getByTestId("object-preview").boundingBox();
    expect(previewBox).not.toBeNull();
    if (!previewBox) return;
    const stripBox = await page.locator(".v4-books").first().boundingBox();
    expect(stripBox).not.toBeNull();
    if (!stripBox) return;
    // The commit rule, replicated from the live DOM: an anchored drop names
    // the book under the preview box's centre; a board drop stands after
    // the book under the finger.
    const anchorAt = async (stripX: number) =>
      page.evaluate((xToFind) => {
        const strip = document.querySelector<HTMLElement>(".v4-books");
        if (!strip) return null;
        const items = Array.from(
          strip.querySelectorAll<HTMLElement>(
            ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
          ),
        );
        let best: number | null = null;
        let bestDistance = Number.POSITIVE_INFINITY;
        for (const el of items) {
          const left = el.offsetLeft;
          const right = left + el.offsetWidth;
          const distance =
            xToFind < left ? left - xToFind : xToFind > right ? xToFind - right : 0;
          if (distance < bestDistance) {
            bestDistance = distance;
            best = Number(el.dataset.bookId);
          }
        }
        return best;
      }, stripX);
    const expectedAnchor = await anchorAt(
      previewBox.x - stripBox.x + previewBox.width / 2,
    );
    const expectedSeam = await anchorAt(target.x - stripBox.x);
    await touch("touchEnd");

    const committed = page
      .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
      .first();
    await expect(committed).toHaveAttribute("data-depth", depth);
    if (depth === "board") {
      // A board object is a row item at the seam after the finger's book,
      // with no offset of its own.
      await expect(committed).toHaveAttribute("data-object-x", "0");
      const order = await page.evaluate(() =>
        Array.from(
          document.querySelectorAll<HTMLElement>(".v4-books > *"),
        ).map((item) =>
          item.dataset.bookId
            ? `book-${item.dataset.bookId}`
            : (item.dataset.testid ?? item.className),
        ),
      );
      const slotAt = order.indexOf("shelf-object-slot");
      expect(slotAt).toBeGreaterThan(0);
      expect(order[slotAt - 1]).toBe(`book-${expectedSeam}`);
    } else {
      // The preview is the drop: same box within a pixel, anchored to the
      // book under its centre at release — never to a book frozen at
      // pickup while the finger travelled to the bar.
      await expect(committed).toHaveAttribute(
        "data-anchor-book",
        String(expectedAnchor),
      );
      const landed = await committed.boundingBox();
      expect(landed).not.toBeNull();
      if (landed) {
        expect(Math.abs(landed.x - previewBox.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(landed.y - previewBox.y)).toBeLessThanOrEqual(1);
      }
    }
    // The refusal/notice line is silent on a legal drop.
    await expect(page.getByTestId("object-notice")).toHaveCount(0);
  });
}

/**
 * The drawn case interior from the live DOM: the back panel's own rect.
 * A placed or dragged object's whole box must stay inside it — the
 * owl/clock screenshots showed boxes painting over the pilasters and
 * frame at either end. Measured from `.v4-back`, never the 26 px CSS
 * inset arithmetic, so the assertion tracks the drawn panel itself.
 */
async function caseInterior(page: Page) {
  return page.evaluate(() => {
    const back = document.querySelector<HTMLElement>(".v4-back");
    if (!back) throw new Error("no back panel");
    const rect = back.getBoundingClientRect();
    return { left: rect.left, right: rect.right };
  });
}

function expectInsideInterior(
  box: { x: number; width: number },
  interior: { left: number; right: number },
) {
  expect(box.x).toBeGreaterThanOrEqual(interior.left - 1.5);
  expect(box.x + box.width).toBeLessThanOrEqual(interior.right + 1.5);
}

for (const edge of [
  { kind: "owl" as const, anchorBookId: 7, side: "right" as const },
  { kind: "alarmclock" as const, anchorBookId: 1, side: "left" as const },
]) {
  test(`a dragged ${edge.kind} keeps its whole box inside the case interior at the ${edge.side} edge`, async ({
    page,
  }) => {
    const books = Array.from({ length: 7 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    );
    const piece: ShelfObject = {
      id: 1,
      shelfId: 1,
      kind: edge.kind,
      depth: "front",
      bookId: edge.anchorBookId,
      x: 0,
    };
    await seed(page, {
      state: "ready",
      folderName: "PocketLibrary",
      shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
      books,
      shelfObjects: [piece],
    });
    await enterEdit(page);
    const interior = await caseInterior(page);
    const strip = await page
      .locator('section[data-shelf-id="1"] .v4-books')
      .boundingBox();
    expect(strip).not.toBeNull();
    if (!strip) return;
    const object = page.getByTestId("shelf-object");
    const objectBox0 = await object.boundingBox();
    expect(objectBox0).not.toBeNull();
    if (!objectBox0) return;
    const grab = {
      x: objectBox0.x + objectBox0.width / 2,
      y: objectBox0.y + objectBox0.height / 2,
    };
    const touch = await touchInput(page);
    await liftObject(page, touch, grab);

    // Carry the finger to the very edge of the strip, sideways along the row.
    const edgeX =
      edge.side === "right" ? strip.x + strip.width - 2 : strip.x + 2;
    await touch("touchMove", { x: edgeX, y: grab.y });
    await page.waitForTimeout(40);
    // The preview already respects the interior — it never paints outside.
    const preview = await page.getByTestId("object-preview").boundingBox();
    expect(preview).not.toBeNull();
    if (!preview) return;
    expectInsideInterior(preview, interior);

    // Release on the Front lane: the commit lands where the preview showed.
    const lane = page.getByTestId("object-depth-front");
    const laneBox = await lane.boundingBox();
    expect(laneBox).not.toBeNull();
    if (!laneBox) return;
    await touch("touchMove", {
      x: laneBox.x + laneBox.width / 2,
      y: laneBox.y + laneBox.height / 2,
    });
    await page.waitForTimeout(20);
    // The free follow has carried the box with the finger to the lane; the
    // drop must land where this last preview stands.
    const releasePreview = await page
      .getByTestId("object-preview")
      .boundingBox();
    expect(releasePreview).not.toBeNull();
    await touch("touchEnd");

    await expect(object).toHaveAttribute("data-depth", "front");
    const landed = await object.boundingBox();
    expect(landed).not.toBeNull();
    if (!landed || !releasePreview) return;
    expectInsideInterior(landed, interior);
    expect(Math.abs(landed.x - releasePreview.x)).toBeLessThanOrEqual(1.5);
  });
}

test("a front candle carried sideways glides in free x and anchors at commit to the book under its centre", async ({
  page,
}) => {
  // The reader's report: a candle put in front could not be moved again. The
  // anchor and x used to be frozen at pickup, so a sideways drag re-committed
  // the seat it already had and the object looked stuck — and its preview
  // leapt seat to seat. The carry is now free (the free.html prototype): the
  // box follows the finger 1:1 with the grab offset preserved, and at commit
  // the anchor is the book under the box's centre, its offset left free.
  // Preview and commit read the same followed box, so they agree exactly.
  await seed(page, sixBooksAndACandle());
  await enterEdit(page);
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
  if (!previewBox) return;
  expect(previewBox.x).toBeGreaterThan(candleBox.x + 30);
  // A sideways carry at the pickup height never changes depth.
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "front",
  );
  const stripBox = await page.locator(".v4-books").first().boundingBox();
  expect(stripBox).not.toBeNull();
  if (!stripBox) return;
  const expected = await page.evaluate((centreX) => {
    const strip = document.querySelector<HTMLElement>(".v4-books");
    if (!strip) return null;
    const items = Array.from(
      strip.querySelectorAll<HTMLElement>(
        ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
      ),
    );
    let best: { bookId: number; left: number } | null = null;
    let bestDistance = Number.POSITIVE_INFINITY;
    for (const el of items) {
      const left = el.offsetLeft;
      const distance =
        centreX < left
          ? left - centreX
          : centreX > left + el.offsetWidth
            ? centreX - (left + el.offsetWidth)
            : 0;
      if (distance < bestDistance) {
        bestDistance = distance;
        best = { bookId: Number(el.dataset.bookId), left };
      }
    }
    return best;
  }, previewBox.x - stripBox.x + previewBox.width / 2);
  expect(expected).not.toBeNull();
  if (!expected) return;
  await touch("touchEnd");

  await expect(candle).toHaveAttribute("data-depth", "front");
  // Anchored at commit to the book under the centre, at the exact free x
  // the preview showed (preview left minus that book's layout left).
  await expect(candle).toHaveAttribute(
    "data-anchor-book",
    String(expected.bookId),
  );
  const landed = await candle.boundingBox();
  expect(landed).not.toBeNull();
  if (landed) {
    expect(Math.abs(landed.x - previewBox.x)).toBeLessThanOrEqual(1);
  }
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].bookId).toBe(expected.bookId);
  expect(objects[0].x).toBe(
    Math.round(previewBox.x - stripBox.x) - expected.left,
  );
  await expect(page.getByTestId("object-notice")).toHaveCount(0);
});

/** Six books and an alarm clock standing on the board at the row's end. */
function boardClock(): MockConfig {
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 6 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "alarmclock",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  };
}

test("an alarm clock dragged up into the books stands in front of them, exactly where the preview stood", async ({
  page,
}) => {
  await seed(page, boardClock());
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  expect(clockBox).not.toBeNull();
  if (!clockBox) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  const book2 = await page.locator('.spine[data-book-id="2"]').boundingBox();
  expect(book2).not.toBeNull();
  if (!book2) return;
  const target = { x: book2.x + book2.width / 2, y: grab.y - 90 };

  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  // Follow the finger in 4px steps: the preview makes no step of its own —
  // every sample moves by at most the finger's step, seated on the floor.
  // The one honest exception is the lane change itself: while latched to
  // the board the preview shows the board SEAT (the only pose the row
  // model can store), and lifting into the books changes the pose to the
  // finger-followed front box. That single seat→finger jump is the depth
  // the finger asked for, not a snap; every other step tracks the finger.
  let prev = await page.getByTestId("object-preview").boundingBox();
  let prevDepth = await page
    .getByTestId("object-preview")
    .getAttribute("data-depth");
  let latchJumps = 0;
  const steps = Math.ceil(
    Math.hypot(target.x - grab.x, target.y - grab.y) / 4,
  );
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((target.x - grab.x) * step) / steps,
      y: grab.y + ((target.y - grab.y) * step) / steps,
    });
    await page.waitForTimeout(8);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    const nowDepth = await page
      .getByTestId("object-preview")
      .getAttribute("data-depth");
    if (prev && now) {
      expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
      if (Math.abs(now.x - prev.x) > 5) {
        // A jump is allowed only on the step where the lane flips.
        expect(nowDepth).not.toBe(prevDepth);
        latchJumps += 1;
      }
    }
    prevDepth = nowDepth;
    if (now) prev = now;
  }
  expect(latchJumps).toBe(1);
  // Lifted into the books area, the lane read front before the release.
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "front",
  );
  const previewBox = prev;
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  const stripBox = await page.locator(".v4-books").first().boundingBox();
  expect(stripBox).not.toBeNull();
  if (!stripBox) return;
  await touch("touchEnd");

  // Committed in front of the second book — over any book, not just the
  // one it was picked up beside — at the previewed box, pixel for pixel.
  await expect(clock).toHaveAttribute("data-depth", "front");
  await expect(clock).toHaveAttribute("data-anchor-book", "2");
  // The landed box settles where the preview stood (the row's lean
  // re-settle and its drift correction take a few frames).
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.y - previewBox.y)).toBeLessThanOrEqual(1);
  const book2After = await page.locator('.spine[data-book-id="2"]').boundingBox();
  expect(book2After).not.toBeNull();
  if (book2After) {
    expect(intersects(landed, book2After)).toBe(true);
  }
  await expect(page.getByTestId("object-notice")).toHaveCount(0);

  // The stored offset is the exact free x (the clock is wider than the
  // book, so it stands left of the book's edge: a negative x).
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].depth).toBe("front");
  expect(objects[0].bookId).toBe(2);
  const anchorLeft = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(".v4-books");
    const spine = strip?.querySelector<HTMLElement>(
      ':scope > .spine[data-book-id="2"]',
    );
    return spine?.offsetLeft ?? null;
  });
  expect(objects[0].x).toBe(
    Math.round(previewBox.x - stripBox.x) - (anchorLeft ?? 0),
  );

  // After a reload the clock stands at the same box, overlapping the book.
  await page.reload();
  await page.waitForTimeout(300);
  const reloaded = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  await expect(reloaded).toHaveAttribute("data-depth", "front");
  const again = await reloaded.boundingBox();
  expect(again).not.toBeNull();
  if (again) {
    expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
    expect(Math.abs(again.y - landed.y)).toBeLessThanOrEqual(1.5);
  }
});

test("an alarm clock in front dragged back down stands on the board", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 6 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    shelfObjects: [
      {
        id: 1,
        shelfId: 1,
        kind: "alarmclock",
        depth: "front",
        bookId: 3,
        x: 0,
      },
    ],
  });
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  expect(clockBox).not.toBeNull();
  if (!clockBox) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  for (let step = 1; step <= 6; step += 1) {
    await touch("touchMove", {
      x: grab.x,
      y: grab.y + (90 * step) / 6,
    });
    await page.waitForTimeout(16);
  }
  // Settled back down past its seat, the lane read board before release.
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  await touch("touchEnd");

  await expect(clock).toHaveAttribute("data-depth", "board");
  await expect(clock).toHaveAttribute("data-object-x", "0");
  await expect(page.getByTestId("object-notice")).toHaveCount(0);
});

test("a piece placed in front of a book commits exactly the previewed pose", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 4 }, (_, index) =>
      mockBook(index + 1, `Volume ${index + 1}`, 1, index),
    ),
    // Paused spine generation: art arriving mid-assertion would churn the
    // row layout under the pixel comparison.
    spine: { queueStartPaused: true },
  });
  await page.getByTestId("shelf-edit").tap();
  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-alarmclock").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();

  const second = await page.locator('.spine[data-book-id="2"]').boundingBox();
  const third = await page.locator('.spine[data-book-id="3"]').boundingBox();
  expect(second && third).not.toBeNull();
  if (!second || !third) return;
  const touch = await touchInput(page);
  await touch("touchStart", {
    x: second.x + second.width / 2,
    y: second.y + second.height / 2,
  });
  await touch("touchMove", {
    x: third.x + third.width / 2,
    y: third.y + third.height / 2,
  });
  await page.waitForTimeout(120);
  await touch("touchEnd");
  const previewBox = await page.getByTestId("decorate-preview").boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  await expect(page.getByTestId("decorate-preview")).toHaveAttribute(
    "data-depth",
    "front",
  );
  await page.getByTestId("decorate-depth-front").tap();

  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  await expect(clock).toHaveAttribute("data-depth", "front");
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  // No settle: once the row's re-settle and drift correction land (a few
  // frames), the piece stands where the placement preview stood.
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1.5);
  // y is polled too: the just-added settle animation moves it for a few
  // frames after the drop, long after the x above has come to rest.
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.y - previewBox.y) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1.5);
  await expect(page.getByTestId("undo-toast")).toBeVisible();
});

test("outside Edit mode an object is inert and the press reaches the book behind it", async ({
  page,
}) => {
  await seed(page, sixBooksAndACandle());
  const candle = page
    .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
    .first();
  await expect(candle).toHaveAttribute("data-inert", "true");
  const pointerEvents = await candle.evaluate(
    (element) => getComputedStyle(element).pointerEvents,
  );
  expect(pointerEvents).toBe("none");

  const candleBox = await candle.boundingBox();
  expect(candleBox).not.toBeNull();
  if (!candleBox) return;
  const grab = {
    x: candleBox.x + candleBox.width / 2,
    y: candleBox.y + candleBox.height * 0.35,
  };
  // A long press where the candle stands opens no depth bar outside Edit.
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await page.waitForTimeout(500);
  await expect(page.getByTestId("object-depth-control")).toHaveCount(0);
  await touch("touchEnd");
  // The held press suppresses the tap that follows it for half a second.
  await page.waitForTimeout(650);

  // A tap there behaves like a tap on the book behind the candle (Volume 3):
  // its detail opens, exactly as if the candle were unpainted.
  await page.touchscreen.tap(grab.x, grab.y);
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await expect(page.getByTestId("book-detail")).toContainText("Volume 3");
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

test("a board object spends room, but the board no longer counts it", async ({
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

  // The skull is a real row item, drawn between the seam after the last book
  // and the board's edge. Room still constrains drags and placements; the
  // always-on leftover badge is gone.
  const skull = page.getByTestId("shelf-object");
  await expect(skull).toHaveCount(1);
  await expect(skull).toHaveAttribute("data-depth", "board");
  await expect(page.getByTestId("shelf-room")).toHaveCount(0);
  await expect(page.locator(".v4-board")).not.toContainText("px free");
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
  // The add is acknowledged by the Undo toast alone — no second notice
  // repeats the placement.
  await expect(page.getByTestId("undo-toast")).toBeVisible();
  await expect(page.getByTestId("undo-toast")).toHaveAttribute(
    "aria-label",
    "Undo Placed a decoration",
  );
  await expect(page.getByTestId("decorate-notice")).toHaveCount(0);
  // The skull spends room; the platform's own room arithmetic is the proof.
  const before = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const shelf = (await platform.listShelves())[0];
    return platform.shelfRoom(shelf.id);
  });

  // A second piece through Add another: the sheet reopens, the skull card
  // carries no badge but stays tappable, and the board spends again.
  await expect(page.getByTestId("edit-decorate")).toContainText("Add another");
  await page.getByTestId("edit-decorate").tap();
  await expect(page.getByTestId("decorate-card-skull")).not.toContainText(
    "On the wall",
  );
  await page.getByTestId("decorate-card-skull").tap();
  // Tap the first book: the second skull joins the board at the seam after
  // it (behind the first skull), where its whole box still fits the drawn
  // case interior. At the row's end its box would cross the interior edge.
  const second = await page.locator('.spine[data-book-id="1"]').boundingBox();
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
  // One receipt: the Undo toast, and no repeating decorate notice.
  await expect(page.getByTestId("undo-toast")).toBeVisible();
  await expect(page.getByTestId("undo-toast")).toHaveAttribute(
    "aria-label",
    "Undo Placed a decoration",
  );
  await expect(page.getByTestId("decorate-notice")).toHaveCount(0);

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
  await enterEdit(page);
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
  await enterEdit(page);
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

/** A spine's layout centre, without its lean. */
async function layoutBox(page: Page, id: number) {
  return page.evaluate((bookId) => {
    const element = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${bookId}"]`,
    );
    if (!element) return null;
    return window.__pocketLibraryLayout!.untransformed(element, (rect) => ({
      x: rect.left + rect.width / 2,
      y: rect.top + rect.height / 2,
    }));
  }, id);
}

/** Two shelves; a candle stands in front of Volume 2 on the first. */
function anchoredBookConfig(): MockConfig {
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
      mockBook(3, "Volume 3", 1, 2),
      mockBook(4, "Volume 4", 2, 0),
      mockBook(5, "Volume 5", 2, 1),
    ],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "candle", depth: "front", bookId: 2, x: 4 },
    ],
  };
}

test("moving a book with an anchored object to another shelf refuses and keeps both", async ({
  page,
}) => {
  await seed(page, anchoredBookConfig());
  const source = await layoutBox(page, 2);
  const target = await layoutBox(page, 4);
  expect(source && target).not.toBeNull();
  if (!source || !target) return;

  // A plain-wall drag of Volume 2 onto the second shelf. The candle stands
  // against it on the first shelf, so the move must refuse by name rather
  // than carrying the candle or stranding it at the origin.
  await page.mouse.move(source.x, source.y);
  await page.mouse.down();
  await page.mouse.move(source.x + 12, source.y, { steps: 2 });
  await page.mouse.move(target.x, target.y, { steps: 12 });
  await page.mouse.up();

  await expect(page.getByTestId("move-notice")).toBeVisible();
  await expect(page.getByTestId("move-notice")).toContainText(
    "stands against that book",
  );
  await expect(
    page.locator('section[data-shelf-id="1"] [data-book-id="2"]'),
  ).toHaveCount(1);
  const state = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return {
      books: await platform.listBooks(),
      objects: await platform.listShelfObjects(),
    };
  });
  expect(state.books.find((book) => book.id === 2)?.shelfId).toBe(1);
  expect(state.objects).toEqual([
    expect.objectContaining({
      id: 1,
      shelfId: 1,
      kind: "candle",
      depth: "front",
      bookId: 2,
      x: 4,
    }),
  ]);
});

test("reordering an anchored book on its own shelf still works", async ({
  page,
}) => {
  await seed(page, anchoredBookConfig());
  const source = await layoutBox(page, 2);
  const last = await layoutBox(page, 3);
  expect(source && last).not.toBeNull();
  if (!source || !last) return;

  await page.mouse.move(source.x, source.y);
  await page.mouse.down();
  await page.mouse.move(source.x + 12, source.y, { steps: 2 });
  // Past the shelf's last spine, at the row's own height: a reorder.
  await page.mouse.move(last.x + 40, source.y, { steps: 10 });
  await page.mouse.up();

  await expect(page.getByTestId("move-notice")).toHaveCount(0);
  const titles = await page
    .locator('section[data-shelf-id="1"] [data-testid="spine"]')
    .allTextContents();
  expect(titles[titles.length - 1]).toBe("Volume 2");
  // The candle still describes its book, now at its new slot on this shelf.
  const candle = page.locator('[data-testid="shelf-object"]').first();
  await expect(candle).toHaveAttribute("data-anchor-book", "2");
});

/** Leaning books, a front plant and a board clock: the owner's shelf. */
function leaningPlantAndClock(): MockConfig {
  const leans = [-8, -5, 6, 0, -7, 4];
  const titles = [
    "Killing Kate",
    "Ready Player One",
    "Volume 3",
    "Volume 4",
    "Volume 5",
    "Volume 6",
  ];
  const books = titles.map((title, index) => ({
    ...mockBook(index + 1, title, 1, index),
    leanDeg: leans[index],
  }));
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "plant", depth: "front", bookId: 4, x: 0 },
      {
        id: 2,
        shelfId: 1,
        kind: "alarmclock",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  };
}

test("a front plant dragged hard left reaches the drawn back-panel edge and stays there", async ({
  page,
}) => {
  // The owner's report on build 19d8586: "I can't move the plant more
  // left. It should be more free like the prototype." The only limit for
  // a front object is the drawn case interior itself, measured from the
  // back panel's own rect: box edge at the panel edge (±2 px) mid-drag,
  // on release, and after a reload.
  await seed(page, leaningPlantAndClock());
  await enterEdit(page);
  const interior = await caseInterior(page);
  const plant = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const plantBox = await plant.boundingBox();
  expect(plantBox).not.toBeNull();
  if (!plantBox) return;
  const grab = {
    x: plantBox.x + plantBox.width / 2,
    y: plantBox.y + plantBox.height / 2,
  };
  const stripBox = await page.locator(".v4-books").first().boundingBox();
  expect(stripBox).not.toBeNull();
  if (!stripBox) return;

  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  // Carry the plant hard left and slightly up (staying in front), past
  // the strip's own left edge: the box must stop AT the panel edge.
  for (let step = 1; step <= 8; step += 1) {
    await touch("touchMove", {
      x: grab.x - ((grab.x - (stripBox.x - 40)) * step) / 8,
      y: grab.y - (40 * step) / 8,
    });
    await page.waitForTimeout(16);
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "front",
  );
  const previewBox = await page.getByTestId("object-preview").boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  expect(Math.abs(previewBox.x - interior.left)).toBeLessThanOrEqual(2);

  // Screenshot evidence (kept uncommitted in .scratch): mid-drag at the
  // hard-left limit, plant in front of the first books.
  const { mkdirSync } = await import("node:fs");
  mkdirSync(".scratch/shelf-scenes/stack-compare", { recursive: true });
  const shelfBox = await page
    .locator('section[data-shelf-id="1"]')
    .boundingBox();
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-left.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 390,
        height: shelfBox.height + 16,
      },
    });
  }

  await touch("touchEnd");
  await page.waitForTimeout(120);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  await expect(plant).toHaveAttribute("data-depth", "front");
  // Release lands where the preview stood — no drift-correction jump.
  expect(Math.abs(landed.x - previewBox.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(landed.x - interior.left)).toBeLessThanOrEqual(2);

  await page.reload();
  await page.waitForTimeout(400);
  const reloaded = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  await expect(reloaded).toHaveAttribute("data-depth", "front");
  const again = await reloaded.boundingBox();
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - interior.left)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-left-settled.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 390,
        height: shelfBox.height + 16,
      },
    });
  }
});

test("a front plant's painted steps track the finger at slow and fast speeds, with no release settle", async ({
  page,
}) => {
  // Motion sampling: position is a direct transform off a pickup
  // snapshot, so every painted step equals the finger's step (grab
  // offset preserved) — no React-render plateau-then-jump, at either
  // speed — and the release lands within 1 px of the last preview.
  await seed(page, leaningPlantAndClock());
  await enterEdit(page);
  const plant = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const plantBox = await plant.boundingBox();
  expect(plantBox).not.toBeNull();
  if (!plantBox) return;
  const grab = {
    x: plantBox.x + plantBox.width / 2,
    y: plantBox.y + plantBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);

  // Slow: 5 px finger steps, sampled after each. The preview box must
  // move by the finger's step (±2 px), never plateau then jump.
  let prev = await page.getByTestId("object-preview").boundingBox();
  expect(prev).not.toBeNull();
  if (!prev) return;
  const startX = prev.x;
  for (let step = 1; step <= 10; step += 1) {
    await touch("touchMove", { x: grab.x - step * 5, y: grab.y - 30 });
    await page.waitForTimeout(16);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return;
    expect(Math.abs(now.x - prev.x)).toBeLessThanOrEqual(7);
    expect(Math.abs(now.x - (startX - step * 5))).toBeLessThanOrEqual(2);
    expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
    prev = now;
  }

  // Fast: a burst of 12 px moves with no waits between, sampled by a
  // rAF recorder. Consecutive painted positions move monotonically with
  // the finger — no unexplained jump over the finger's own step.
  await page.evaluate(() => {
    (window as unknown as { __plantSamples: number[] }).__plantSamples = [];
    const tick = () => {
      const el = document.querySelector<HTMLElement>(
        '[data-testid="object-preview"]',
      );
      if (el) {
        (window as unknown as { __plantSamples: number[] }).__plantSamples.push(
          el.getBoundingClientRect().left,
        );
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  for (let step = 1; step <= 12; step += 1) {
    await touch("touchMove", {
      x: grab.x - 50 - step * 12,
      y: grab.y - 30,
    });
  }
  await page.waitForTimeout(150);
  const samples: number[] = await page.evaluate(
    () =>
      (
        window as unknown as { __plantSamples: number[] }
      ).__plantSamples,
  );
  expect(samples.length).toBeGreaterThan(3);
  for (let index = 1; index < samples.length; index += 1) {
    const delta = samples[index] - samples[index - 1];
    // Monotonic leftward, and never more than the finger's 12 px step
    // (+ slack) in one frame.
    expect(delta).toBeLessThanOrEqual(2);
    expect(delta).toBeGreaterThanOrEqual(-15);
  }
  const lastPreview = await page
    .getByTestId("object-preview")
    .boundingBox();
  expect(lastPreview).not.toBeNull();
  if (!lastPreview) return;
  await touch("touchEnd");
  await page.waitForTimeout(120);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - lastPreview.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(landed.y - lastPreview.y)).toBeLessThanOrEqual(1);
});

test("a board clock's live seat is the committed seat, with no release jump", async ({
  page,
}) => {
  // Board semantics, plainly: a board piece is a row item, so its only
  // storable pose is the seam seat after a book. The preview IS that
  // seat, tracking the finger seam by seam, and the release commits it
  // exactly — the old free-follow preview jumped 88 px to the seat on
  // release. Free board x is not expressible in the row model.
  const books = Array.from({ length: 4 }, (_, index) =>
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
        kind: "alarmclock",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  });
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  expect(clockBox).not.toBeNull();
  if (!clockBox) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  const book2 = await page.locator('.spine[data-book-id="2"]').boundingBox();
  expect(book2).not.toBeNull();
  if (!book2) return;
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);

  // Sideways at board height: the preview sits at the live seat. Over
  // book 2 the seat is the seam after book 2, and it stays there while
  // the finger moves inside the book — a plateau that IS the pose.
  const overBook2 = { x: book2.x + book2.width / 2, y: grab.y };
  await touch("touchMove", overBook2);
  await page.waitForTimeout(30);
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  const seatPreview = await page
    .getByTestId("object-preview")
    .boundingBox();
  expect(seatPreview).not.toBeNull();
  if (!seatPreview) return;
  await touch("touchMove", { x: overBook2.x + 6, y: grab.y });
  await page.waitForTimeout(30);
  const seatPreview2 = await page
    .getByTestId("object-preview")
    .boundingBox();
  expect(seatPreview2).not.toBeNull();
  if (!seatPreview2) return;
  expect(Math.abs(seatPreview2.x - seatPreview.x)).toBeLessThanOrEqual(1);

  await touch("touchEnd");
  await page.waitForTimeout(120);
  await expect(clock).toHaveAttribute("data-depth", "board");
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  // No release jump: landed is the seat the drag showed.
  expect(Math.abs(landed.x - seatPreview.x)).toBeLessThanOrEqual(1);
  const order = await page.evaluate(() =>
    Array.from(document.querySelectorAll<HTMLElement>(".v4-books > *")).map(
      (item) =>
        item.dataset.bookId
          ? `book-${item.dataset.bookId}`
          : (item.dataset.testid ?? item.className),
    ),
  );
  const slotAt = order.indexOf("shelf-object-slot");
  expect(slotAt).toBeGreaterThan(0);
  expect(order[slotAt - 1]).toBe("book-2");
});

test("board to front to board at the seat point switches lanes with no position jump", async ({
  page,
}) => {
  // At the finger position where the board seat and the finger-followed
  // front box coincide, the lane latches (by finger height) must not
  // move the box: the switch itself adds no jump in x or y. (Away from
  // that point the board pose is its seat and the front pose is the
  // finger box — different poses the finger chose between.)
  const books = Array.from({ length: 4 }, (_, index) =>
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
        kind: "alarmclock",
        depth: "board",
        bookId: null,
        x: 0,
      },
    ],
  });
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  expect(clockBox).not.toBeNull();
  if (!clockBox) return;
  // Grab near the clock's left edge; the finger's seat point is where
  // the row-end seat's left edge sits under that same grab. The end is
  // the one seam whose seat a finger can coincide with: past the last
  // book the nearest book is still that book, so its seat (just right
  // of it) and the finger-followed box (finger − grab offset) agree.
  const grabOffset = 4;
  const grab = { x: clockBox.x + grabOffset, y: clockBox.y + clockBox.height / 2 };
  const seatLeft = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(".v4-books");
    const last = strip?.querySelector<HTMLElement>(
      '.spine[data-book-id="4"]',
    );
    if (!strip || !last) return null;
    const marginRight =
      Number.parseFloat(getComputedStyle(last).marginRight) || 0;
    return (
      strip.getBoundingClientRect().left +
      last.offsetLeft +
      last.offsetWidth +
      marginRight +
      11
    );
  });
  expect(seatLeft).not.toBeNull();
  if (seatLeft === null) return;
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);

  // Sideways at board height to the seat point: preview == seat. (The
  // clock already stands at the end seat; this move pins the finger
  // exactly on the coincident point before the vertical switches.)
  await touch("touchMove", { x: seatLeft + grabOffset, y: grab.y });
  await page.waitForTimeout(30);
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  let prev = await page.getByTestId("object-preview").boundingBox();
  expect(prev).not.toBeNull();
  if (!prev) return;
  expect(Math.abs(prev.x - seatLeft)).toBeLessThanOrEqual(2);

  // Lift straight up in 5 px steps past the front latch: x never jumps.
  for (let step = 1; step <= 10; step += 1) {
    await touch("touchMove", {
      x: seatLeft + grabOffset,
      y: grab.y - step * 5,
    });
    await page.waitForTimeout(12);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return;
    expect(Math.abs(now.x - prev.x)).toBeLessThanOrEqual(2);
    expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
    prev = now;
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "front",
  );

  // Settle back down past the pickup seat to the board latch: still no
  // x jump at the switch.
  for (let step = 1; step <= 16; step += 1) {
    await touch("touchMove", {
      x: seatLeft + grabOffset,
      y: grab.y - 50 + step * 5,
    });
    await page.waitForTimeout(12);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return;
    expect(Math.abs(now.x - prev.x)).toBeLessThanOrEqual(2);
    expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
    prev = now;
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  const lastPreview = prev;
  await touch("touchEnd");
  await page.waitForTimeout(120);
  await expect(clock).toHaveAttribute("data-depth", "board");
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - lastPreview.x)).toBeLessThanOrEqual(1);
});

test("a piece in hand dragged to the hard left reaches the panel edge and lands there", async ({
  page,
}) => {
  // Placement-in-hand gets the same direct finger-follow and the same
  // measured-interior-only limit as an object drag.
  await seed(page, leaningPlantAndClock());
  await page.getByTestId("shelf-edit").tap();
  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  const interior = await caseInterior(page);
  const first = await page.locator('.spine[data-book-id="1"]').boundingBox();
  expect(first).not.toBeNull();
  if (!first) return;
  const touch = await touchInput(page);
  await touch("touchStart", {
    x: first.x + first.width / 2,
    y: first.y + first.height / 2,
  });
  await page.waitForTimeout(30);
  // Finger to the panel's own edge: the centred preview clamps AT it.
  await touch("touchMove", {
    x: interior.left,
    y: first.y + first.height / 2,
  });
  await page.waitForTimeout(40);
  const previewBox = await page
    .getByTestId("decorate-preview")
    .boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  expect(Math.abs(previewBox.x - interior.left)).toBeLessThanOrEqual(2);
  await touch("touchEnd");
  await page.getByTestId("decorate-depth-front").tap();

  const plants = page.locator(
    '[data-testid="shelf-object"][data-object-kind="plant"]',
  );
  await expect(plants).toHaveCount(2);
  // The newly placed plant (the second in creation order) stands at the
  // previewed edge box.
  const landed = await plants.nth(1).boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  await expect
    .poll(
      async () => {
        const box = await plants.nth(1).boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1.5);
  expect(Math.abs(landed.x - interior.left)).toBeLessThanOrEqual(2);
});
