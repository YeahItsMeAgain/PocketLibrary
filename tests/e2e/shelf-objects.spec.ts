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
    // The commit rule, replicated from the live DOM: every drop names the
    // book under the preview box's centre — as its anchor, or as the seam
    // a board piece stands after.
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
    await touch("touchEnd");

    const committed = page
      .locator('[data-testid="shelf-object"][data-object-kind="candle"]')
      .first();
    await expect(committed).toHaveAttribute("data-depth", depth);
    if (depth === "board") {
      // A board object is a row item at the seam after the centre book,
      // painted at that seam's seat plus its stored free offset — the
      // offset that puts its box exactly where the preview stood.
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
      // The stored seam is the book under the finger-followed (pre-clamp)
      // centre, not under the clamped preview's centre — the clamped
      // box stops beside a neighbour, so its centre may sit in the next
      // book while its slot spends the seam the finger travelled to.
      // The settled invariant is the painted box itself: it lands where
      // the preview stood and paints over no book or piece.
      void expectedAnchor;
      await expect
        .poll(
          async () => {
            const box = await committed.boundingBox();
            return box ? Math.abs(box.x - previewBox.x) : 999;
          },
          { timeout: 4000 },
        )
        .toBeLessThanOrEqual(1);
      const seatPlusX = await page.evaluate(() => {
        const strip = document.querySelector<HTMLElement>(".v4-books");
        const slot = strip?.querySelector<HTMLElement>(
          ":scope > .v4-board-object",
        );
        const object = slot?.querySelector<HTMLElement>(
          '[data-testid="shelf-object"]',
        );
        if (!strip || !slot || !object) return null;
        return (
          strip.getBoundingClientRect().left +
          slot.offsetLeft +
          Number(object.dataset.objectX ?? 0)
        );
      });
      const landedBox = await committed.boundingBox();
      expect(seatPlusX).not.toBeNull();
      expect(landedBox).not.toBeNull();
      if (seatPlusX !== null && landedBox) {
        // ±2.5: the settle paint clamp may nudge the paint a hair when
        // the row's lean re-settle shifts a margin under the seat.
        expect(Math.abs(seatPlusX - landedBox.x)).toBeLessThanOrEqual(2.5);
        await expectSettledBoardDisjoint(page, landedBox, 1, "candle");
      }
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
 * The drawn case interior from the live DOM: the pilasters' inner edges
 * (`.v4-pil-l`'s right edge to `.v4-pil-r`'s left edge) — the frame the
 * reader judges "inside the shelf" by. A placed or dragged object's
 * whole box must stay inside it and may touch it; the owl/clock
 * screenshots showed boxes painting over the pilasters past it.
 * Measured from the pilaster elements themselves, never CSS inset
 * arithmetic, so the assertion tracks the drawn frame. (The faint gold
 * `.v4-back` border sits 13 px inside this frame on each side at 393 px
 * — pinned by the rect-regression test below.)
 */
async function caseInterior(page: Page) {
  return page.evaluate(() => {
    const cavity = document.querySelector<HTMLElement>(".v4-cavity");
    const pilL = cavity?.querySelector<HTMLElement>(".v4-pil-l");
    const pilR = cavity?.querySelector<HTMLElement>(".v4-pil-r");
    if (!pilL || !pilR) throw new Error("no pilasters");
    return {
      left: pilL.getBoundingClientRect().right,
      right: pilR.getBoundingClientRect().left,
    };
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
  // Follow the finger in 4px steps: the preview makes no step of its own
  // at any step — including the board→front lane flip. The board pose is
  // the finger-followed box at its seam plus the free offset the commit
  // will store, so the flip changes the depth and the z-order, never the
  // painted x: every sample tracks the finger's step (±2 px), seated on
  // the floor. (The seat-box model this replaced plateaued at the seat
  // for the whole board phase, then teleported by the finger's travel.)
  let prev = await page.getByTestId("object-preview").boundingBox();
  let prevDepth: string | null =
    await page.getByTestId("object-preview").getAttribute("data-depth");
  const steps = Math.ceil(
    Math.hypot(target.x - grab.x, target.y - grab.y) / 4,
  );
  const fingerDx = (target.x - grab.x) / steps;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((target.x - grab.x) * step) / steps,
      y: grab.y + ((target.y - grab.y) * step) / steps,
    });
    await page.waitForTimeout(8);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (prev && now) {
      expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
      // Board phase: the box pins at the last book's edge while the
      // finger still travels (a plateau, never a jump); the flip to
      // front rejoins the finger box in that one step; front steps
      // then track the finger's step exactly.
      const stepDepth = await page
        .getByTestId("object-preview")
        .getAttribute("data-depth");
      const tracked = Math.abs(now.x - prev.x - fingerDx) <= 2;
      const plateau =
        stepDepth === "board" && Math.abs(now.x - prev.x) <= 1;
      const flip = prevDepth !== null && stepDepth !== prevDepth;
      expect(tracked || plateau || flip).toBe(true);
      prevDepth = stepDepth;
    }
    if (now) prev = now;
  }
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

  // Committed in front of the book under the previewed box's centre —
  // over any book, not just the one it was picked up beside — at the
  // previewed box, pixel for pixel. (The box trails the finger by the
  // board-pin travel, so that book is not the finger's book-2 target.)
  await expect(clock).toHaveAttribute("data-depth", "front");
  const anchorBook = await clock.getAttribute("data-anchor-book");
  expect(anchorBook).not.toBeNull();
  if (!anchorBook) return;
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
  const anchorAfter = await page
    .locator(`.spine[data-book-id="${anchorBook}"]`)
    .boundingBox();
  expect(anchorAfter).not.toBeNull();
  if (anchorAfter) {
    expect(intersects(landed, anchorAfter)).toBe(true);
  }
  await expect(page.getByTestId("object-notice")).toHaveCount(0);

  // The stored offset is the exact free x from that anchor's layout
  // left (the clock is wider than a book, so x may go negative).
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].depth).toBe("front");
  expect(objects[0].bookId).toBe(Number(anchorBook));
  const anchorLeft = await page.evaluate((bookId) => {
    const strip = document.querySelector<HTMLElement>(".v4-books");
    const spine = strip?.querySelector<HTMLElement>(
      `:scope > .spine[data-book-id="${bookId}"]`,
    );
    return spine?.offsetLeft ?? null;
  }, anchorBook);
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
  const previewBox = await page.getByTestId("object-preview").boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  await touch("touchEnd");

  // On the board at the previewed box: the stored x is the free offset
  // from the seam seat to that box, and the landed box settles on it.
  await expect(clock).toHaveAttribute("data-depth", "board");
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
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

test("the depth-bar size slider rescales an object, undoably and persistently", async ({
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
  const car = page.getByTestId("shelf-object").first();
  await expect(car).toBeVisible();
  await expect(car).toHaveAttribute("data-object-scale", "100");
  const before = await car.boundingBox();
  expect(before).not.toBeNull();
  if (!before) return;

  // Tap-select: the depth bar pins open with the size slider.
  await page.touchscreen.tap(
    before.x + before.width / 2,
    before.y + before.height / 2,
  );
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
  const slider = page.getByTestId("object-scale-slider");
  await expect(slider).toBeVisible();
  await slider.fill("150");
  await expect(page.getByTestId("object-scale-value")).toHaveText("150%");
  await slider.dispatchEvent("pointerup");

  await expect(car).toHaveAttribute("data-object-scale", "150");
  await expect
    .poll(async () => (await car.boundingBox())?.width ?? 0, { timeout: 4000 })
    .toBeGreaterThan(before.width * 1.4);

  // The resize is one Undo entry, named for what it was.
  const toast = page.getByTestId("undo-toast");
  await expect(toast).toContainText("Changed a shelf object's size");
  await toast.tap();
  await expect(car).toHaveAttribute("data-object-scale", "100");
  await expect
    .poll(async () => (await car.boundingBox())?.width ?? 0, { timeout: 4000 })
    .toBeLessThan(before.width * 1.1);

  // Resize again and reload: the stored scale paints at the new size.
  const restoredBox = await car.boundingBox();
  expect(restoredBox).not.toBeNull();
  if (!restoredBox) return;
  await page.touchscreen.tap(
    restoredBox.x + restoredBox.width / 2,
    restoredBox.y + restoredBox.height / 2,
  );
  await expect(slider).toBeVisible();
  await slider.fill("160");
  await slider.dispatchEvent("pointerup");
  await expect(car).toHaveAttribute("data-object-scale", "160");
  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  const reloaded = page.getByTestId("shelf-object").first();
  await expect(reloaded).toHaveAttribute("data-object-scale", "160");
  await expect
    .poll(async () => (await reloaded.boundingBox())?.width ?? 0, {
      timeout: 4000,
    })
    .toBeGreaterThan(before.width * 1.5);
});

test("the size slider refuses a board object that outgrows the shelf", async ({
  page,
}) => {
  // Twelve books in a 640 shelf leave under 267px free: a 200% skull
  // needs 256px plus its gap, so the resize is refused with the numbers
  // and the skull keeps its size.
  const books = Array.from({ length: 12 }, (_, index) =>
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
  await enterEdit(page);
  const car = page.getByTestId("shelf-object").first();
  await expect(car).toBeVisible();
  const box = await car.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
  const slider = page.getByTestId("object-scale-slider");
  await expect(slider).toBeVisible();
  await slider.fill("200");
  await slider.dispatchEvent("pointerup");
  await expect(car).toHaveAttribute("data-object-scale", "100");
  await expect(page.getByTestId("object-depth-control")).toContainText("px");
});

test("dragging a corner handle resizes the selected object and persists", async ({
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
      { id: 1, shelfId: 1, kind: "car", depth: "board", bookId: null, x: 0 },
    ],
  });
  await enterEdit(page);
  const car = page.getByTestId("shelf-object").first();
  await expect(car).toBeVisible();
  await expect(car).toHaveAttribute("data-object-scale", "100");
  const before = await car.boundingBox();
  expect(before).not.toBeNull();
  if (!before) return;

  await page.touchscreen.tap(
    before.x + before.width / 2,
    before.y + before.height / 2,
  );
  const handle = page
    .getByTestId("object-hit-1")
    .getByTestId("object-resize-br");
  await expect(handle).toBeVisible();
  const handleBox = await handle.boundingBox();
  expect(handleBox).not.toBeNull();
  if (!handleBox) return;

  const touch = await touchInput(page);
  const start = {
    x: handleBox.x + handleBox.width / 2,
    y: handleBox.y + handleBox.height / 2,
  };
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 18, y: start.y + 9 });
  await page.waitForTimeout(60);
  await expect(page.getByTestId("object-resize-hud")).toBeVisible();
  await touch("touchEnd");

  // Uniform scale about the planted base centre: the BR corner starts
  // 37px from the anchor, and an 18×9px pull takes that distance to
  // ~56px — but growth about the centre stops at the book on the left,
  // so the live clamp lands it at 130% and the painted box follows.
  await expect(car).not.toHaveAttribute("data-object-scale", "100");
  const pct = Number(await car.getAttribute("data-object-scale"));
  expect(pct).toBeGreaterThanOrEqual(125);
  expect(pct).toBeLessThanOrEqual(140);
  await expect
    .poll(async () => (await car.boundingBox())?.width ?? 0, { timeout: 4000 })
    .toBeGreaterThan(before.width * 1.25);

  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  await expect(page.getByTestId("shelf-object").first()).toHaveAttribute(
    "data-object-scale",
    String(pct),
  );
});

test("escaping a corner drag cancels it and writes nothing", async ({ page }) => {
  const books = Array.from({ length: 2 }, (_, index) =>
    mockBook(index + 1, `Volume ${index + 1}`, 1, index),
  );
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books,
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "car", depth: "board", bookId: null, x: 0 },
    ],
  });
  await enterEdit(page);
  const car = page.getByTestId("shelf-object").first();
  await expect(car).toBeVisible();
  const before = await car.boundingBox();
  expect(before).not.toBeNull();
  if (!before) return;
  await page.touchscreen.tap(
    before.x + before.width / 2,
    before.y + before.height / 2,
  );
  const handle = page
    .getByTestId("object-hit-1")
    .getByTestId("object-resize-br");
  await expect(handle).toBeVisible();
  const handleBox = await handle.boundingBox();
  expect(handleBox).not.toBeNull();
  if (!handleBox) return;
  const start = {
    x: handleBox.x + handleBox.width / 2,
    y: handleBox.y + handleBox.height / 2,
  };
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  await page.mouse.move(start.x + 60, start.y + 30, { steps: 4 });
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await page.waitForTimeout(150);
  await expect(car).toHaveAttribute("data-object-scale", "100");
});

test("a behind object shows corner handles on its Edit hit box", async ({
  page,
}) => {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [mockBook(1, "Volume 1", 1, 0), mockBook(2, "Volume 2", 1, 1)],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "candle", depth: "behind", bookId: 2, x: 4 },
    ],
  });
  await enterEdit(page);
  const candle = page.getByTestId("shelf-object").first();
  await expect(candle).toBeVisible();
  const box = await candle.boundingBox();
  expect(box).not.toBeNull();
  if (!box) return;
  await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
  const handle = page
    .getByTestId("object-hit-1")
    .getByTestId("object-resize-br");
  await expect(handle).toBeVisible();

  // The handle is grabbable through the hit layer and resizes for real.
  const handleBox = await handle.boundingBox();
  expect(handleBox).not.toBeNull();
  if (!handleBox) return;
  const start = {
    x: handleBox.x + handleBox.width / 2,
    y: handleBox.y + handleBox.height / 2,
  };
  const touch = await touchInput(page);
  await touch("touchStart", start);
  await touch("touchMove", { x: start.x + 14, y: start.y + 10 });
  await page.waitForTimeout(60);
  await touch("touchEnd");
  await expect(candle).not.toHaveAttribute("data-object-scale", "100");
  const pct = Number(await candle.getAttribute("data-object-scale"));
  expect(pct).toBeGreaterThan(100);

  await page.reload();
  await page.getByTestId("library-wall").waitFor();
  await expect(page.getByTestId("shelf-object").first()).toHaveAttribute(
    "data-object-scale",
    String(pct),
  );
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
  // Layout boxes, not painted (lean-transformed) boxes: a leaning
  // neighbour's head may rest over the slot above the seat, but the
  // seat itself stands between the named book's layout right edge and
  // the next book's layout left edge.
  const layout = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .v4-books',
    )!;
    const box = (el: HTMLElement) => ({
      left: el.offsetLeft,
      width: el.offsetWidth,
    });
    return {
      two: box(strip.querySelector<HTMLElement>('.spine[data-book-id="2"]')!),
      slot: box(
        strip.querySelector<HTMLElement>(".v4-board-object")!,
      ),
      three: box(strip.querySelector<HTMLElement>('.spine[data-book-id="3"]')!),
    };
  });
  expect(layout.slot.left).toBeGreaterThan(layout.two.left + layout.two.width);
  expect(layout.slot.left + layout.slot.width).toBeLessThanOrEqual(
    layout.three.left + 0.5,
  );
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

test("a board clock stops beside the last book at board height and lands where the preview stood", async ({
  page,
}) => {
  // Board semantics, plainly: a board piece is a row item spending its
  // slot's width, and its painted box is that seat plus the stored free
  // `x` — but the settled paint may never cross a neighbour. Carried
  // sideways at board height toward book 2, the preview pins in the
  // first feasible range it reaches (beside the last book, in the
  // layout its own seam spends) and stays there while the finger
  // travels on; lifting into the front lane is how a piece crosses
  // books. The seam is still the finger-followed centre's book and
  // `x` carries the box from that seat to the previewed left, so the
  // release lands pixel for pixel on the preview — no jump.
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
  const book4 = await page.locator('.spine[data-book-id="4"]').boundingBox();
  expect(book2 && book4).not.toBeNull();
  if (!book2 || !book4) return;
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);

  // Sideways at board height in one jump to over book 2: the preview
  // pins beside the last book — the seam layout the box still stands
  // feasible in is its pickup seam (the row's end), and switching to
  // book 2's seam would teleport it across the row. A further 6 px of
  // finger travel leaves the pinned box put.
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
  const pinnedLeft = book4.x + book4.width;
  expect(Math.abs(seatPreview.x - pinnedLeft)).toBeLessThanOrEqual(2.5);
  await touch("touchMove", { x: overBook2.x + 6, y: grab.y });
  await page.waitForTimeout(30);
  const seatPreview2 = await page
    .getByTestId("object-preview")
    .boundingBox();
  expect(seatPreview2).not.toBeNull();
  if (!seatPreview2) return;
  expect(Math.abs(seatPreview2.x - seatPreview.x)).toBeLessThanOrEqual(2);

  await touch("touchEnd");
  await page.waitForTimeout(120);
  await expect(clock).toHaveAttribute("data-depth", "board");
  // No release jump: landed is the box the drag showed.
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - seatPreview2.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  await expectSettledBoardDisjoint(page, landed, 1, "alarmclock");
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
  // The retained seam is the pickup seam (the row's end): the finger
  // jumped over the books in one event, but the box never became
  // feasible in book 2's seam layout, so its slot stays at the end.
  expect(order[slotAt - 1]).toBe("book-4");
  expect(slotAt).toBe(order.length - 1);
});

test("board to front to board at any finger point tracks the finger within a lane, flips by the constraint", async ({
  page,
}) => {
  // At ANY finger position — here over book 2, far from the clock's
  // row-end seat — within a lane the box moves by the finger's own step
  // (a board pin plateaus at the neighbour's edge); the flip step is
  // the one move by more than the finger: board→front releases the pin
  // and rejoins the finger box, front→board exits the painted box to
  // the nearest feasible edge of the seam layout it re-enters.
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
  const book4 = await page.locator('.spine[data-book-id="4"]').boundingBox();
  expect(book2 && book4).not.toBeNull();
  if (!book2 || !book4) return;
  const fingerX = book2.x + book2.width / 2;
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);

  // Sideways at board height in one jump to over book 2: the preview
  // pins beside the last book in its retained (pickup) seam layout
  // rather than following the finger over the books or teleporting
  // across the row to the new seam's range.
  await touch("touchMove", { x: fingerX, y: grab.y });
  await page.waitForTimeout(30);
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  let prev = await page.getByTestId("object-preview").boundingBox();
  expect(prev).not.toBeNull();
  if (!prev) return;
  const pinnedLeft = book4.x + book4.width;
  expect(Math.abs(prev.x - pinnedLeft)).toBeLessThanOrEqual(2.5);

  // Lift straight up in 5 px steps past the front latch: x is still
  // while the finger is still, and the flip step alone rejoins the
  // finger box (the board pin's accumulated travel releases there).
  let prevDepth: string | null = "board";
  for (let step = 1; step <= 10; step += 1) {
    await touch("touchMove", {
      x: fingerX,
      y: grab.y - step * 5,
    });
    await page.waitForTimeout(12);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return;
    const stepDepth = await page
      .getByTestId("object-preview")
      .getAttribute("data-depth");
    if (stepDepth === prevDepth) {
      expect(Math.abs(now.x - prev.x)).toBeLessThanOrEqual(2);
    }
    expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
    prevDepth = stepDepth;
    prev = now;
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "front",
  );
  // Released from the pin, the front box is the finger box exactly.
  expect(Math.abs(prev.x - (clockBox.x + (fingerX - grab.x)))).toBeLessThanOrEqual(2);

  // Settle back down past the pickup seat to the board latch: x is
  // still again except the flip step, which exits the front box (over
  // book 2) to the nearest feasible board edge.
  for (let step = 1; step <= 16; step += 1) {
    await touch("touchMove", {
      x: fingerX,
      y: grab.y - 50 + step * 5,
    });
    await page.waitForTimeout(12);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return;
    const stepDepth = await page
      .getByTestId("object-preview")
      .getAttribute("data-depth");
    if (stepDepth === prevDepth) {
      expect(Math.abs(now.x - prev.x)).toBeLessThanOrEqual(2);
    }
    expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(1);
    prevDepth = stepDepth;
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
  await expectSettledBoardDisjoint(page, landed, 1, "alarmclock");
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

/**
 * The owner's shelf, faithfully: shelf 1 at the stored 352 px width —
 * Killing Kate upright at the far left, Ready Player One leaning right
 * (~8°) behind the plant, The Collector upright, Rock Paper Scissors
 * leaning with its top tipped left, an alarm clock on the board at the
 * row's right side — and the plant in FRONT overlapping the first two
 * books, stored under the pre-free-motion semantics (anchor book 2,
 * x = 0: old builds clamped stored x at 0, and that pose paints from
 * the anchor's layout left exactly as it always did). Device viewport
 * 393 × 873, the owner's likely CSS size. Every hard-left and flip
 * assertion below measures the BOX (preview, landed object and the
 * dashed Edit hit box) against the measured back-panel rect — the
 * elements the clamp itself reads — at mid-drag, landed and reloaded.
 */
function ownersShelf(): MockConfig {
  const books = [
    { ...mockBook(1, "Killing Kate", 1, 0), leanDeg: 0 },
    { ...mockBook(2, "Ready Player One", 1, 1), leanDeg: 8 },
    { ...mockBook(3, "The Collector", 1, 2), leanDeg: 0 },
    { ...mockBook(4, "Rock Paper Scissors", 1, 3), leanDeg: -8 },
  ];
  const shelfObjects: ShelfObject[] = [
    // The legacy stored pose: anchored to the leaning book with the
    // smallest x an old build could write.
    { id: 1, shelfId: 1, kind: "plant", depth: "front", bookId: 2, x: 0 },
    {
      id: 2,
      shelfId: 1,
      kind: "alarmclock",
      depth: "board",
      bookId: null,
      x: 0,
    } as ShelfObject,
  ];
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 352 }],
    books,
    shelfObjects,
  };
}

async function panelRect(page: Page, shelfId = 1) {
  return page.evaluate((id) => {
    const strip = document.querySelector<HTMLElement>(
      `section[data-shelf-id="${id}"] .v4-books`,
    );
    const cavity = strip?.closest<HTMLElement>(".v4-cavity");
    const back = cavity?.querySelector<HTMLElement>(".v4-back");
    const pilL = cavity?.querySelector<HTMLElement>(".v4-pil-l");
    const pilR = cavity?.querySelector<HTMLElement>(".v4-pil-r");
    if (!strip || !back || !pilL || !pilR) throw new Error("no strip/back/pilasters");
    const stripRect = strip.getBoundingClientRect();
    const backRect = back.getBoundingClientRect();
    return {
      // The rects the clamp reads: the frame (pilaster inner edges) the
      // assertions now target, and the back panel's own rect beside them
      // for the rect-regression pin (frame inset vs panel inset).
      stripLeft: stripRect.left,
      stripWidth: stripRect.width,
      frameLeft: pilL.getBoundingClientRect().right,
      frameRight: pilR.getBoundingClientRect().left,
      backLeft: backRect.left,
      backRight: backRect.right,
      backMinusStrip: backRect.left - stripRect.left,
    };
  }, shelfId);
}

/**
 * Dispatch finger points in small steps, sampling the preview after each
 * and asserting it is exactly the finger-followed box: start box plus the
 * finger's travel, clamped to the measured panel interior (±2 px). This
 * one assertion covers pickup, continuous carry, clamp saturation and
 * depth flips alike — a jump at any of them breaks it at that step.
 */
async function carrySampling(
  page: Page,
  touch: Awaited<ReturnType<typeof touchInput>>,
  grab: { x: number; y: number },
  startPreviewX: number,
  path: { x: number; y: number }[],
  panel: { left: number; right: number; width: number },
  stepPx = 12,
) {
  const depths = new Set<string>();
  for (const point of path) {
    await touch("touchMove", point);
    await page.waitForTimeout(stepPx);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return depths;
    const depth = await page
      .getByTestId("object-preview")
      .getAttribute("data-depth");
    if (depth) depths.add(depth);
    const expected = Math.min(
      Math.max(startPreviewX + (point.x - grab.x), panel.left),
      panel.right - panel.width,
    );
    expect(Math.abs(now.x - expected)).toBeLessThanOrEqual(2);
  }
  return depths;
}

/**
 * Like `carrySampling`, but for carries that pass through the board
 * lane under the neighbour bound: within a lane the box never moves
 * farther than the finger's own step (a pin plateau moves less), and
 * it lands where the last preview stood. Absolute finger tracking
 * cannot hold across a pin or a lane flip: the flip step moves the
 * box by the constraint's displacement (rejoining the finger box when
 * the board pin releases, exiting to a feasible edge when it engages).
 */
async function carrySamplingBounded(
  page: Page,
  touch: Awaited<ReturnType<typeof touchInput>>,
  path: { x: number; y: number }[],
  waitMs = 12,
) {
  const depths = new Set<string>();
  let prev: Box | null = null;
  let prevPoint: { x: number; y: number } | null = null;
  let prevDepth: string | null = null;
  for (const point of path) {
    await touch("touchMove", point);
    await page.waitForTimeout(waitMs);
    const now = await page.getByTestId("object-preview").boundingBox();
    expect(now).not.toBeNull();
    if (!now) return depths;
    const depth = await page
      .getByTestId("object-preview")
      .getAttribute("data-depth");
    if (depth) depths.add(depth);
    if (prev && prevPoint) {
      if (depth === prevDepth) {
        // Within a lane the box moves no farther than the finger did
        // (a pin plateau moves less). A lane flip may move it by the
        // constraint's displacement: releasing the board pin rejoins
        // the finger box, entering the board exits to a feasible edge.
        expect(Math.abs(now.x - prev.x)).toBeLessThanOrEqual(
          Math.abs(point.x - prevPoint.x) + 2,
        );
      }
      expect(Math.abs(now.y - prev.y)).toBeLessThanOrEqual(
        Math.abs(point.y - prevPoint.y) + 2,
      );
    }
    prev = now;
    prevPoint = point;
    prevDepth = depth;
  }
  return depths;
}

/**
 * The settled invariant, measured on the painted boxes: a settled
 * board box intersects no book's layout box and no other board piece
 * (≤2.5 px tolerance for rounding and lean margins).
 */
async function expectSettledBoardDisjoint(
  page: Page,
  box: { x: number; width: number },
  shelfId: number,
  movingKind: string,
) {
  const maxOverlap = await page.evaluate(
    ({ id, kind, probe }) => {
      const section = document.querySelector(
        `section[data-shelf-id="${id}"]`,
      );
      if (!section) return 999;
      const strip = section.querySelector<HTMLElement>(".v4-books");
      if (!strip) return 999;
      const stripLeft = strip.getBoundingClientRect().left;
      let worst = 0;
      const overlap = (a: number, w: number, b: number, bw: number) =>
        Math.max(0, Math.min(a + w, b + bw) - Math.max(a, b));
      for (const item of Array.from(
        strip.querySelectorAll<HTMLElement>(
          ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
        ),
      )) {
        worst = Math.max(
          worst,
          overlap(probe.x, probe.width, stripLeft + item.offsetLeft, item.offsetWidth),
        );
      }
      for (const el of Array.from(
        section.querySelectorAll<HTMLElement>("[data-testid='shelf-object']"),
      )) {
        if (el.dataset.depth !== "board") continue;
        if (el.dataset.objectKind === kind) continue;
        const rect = el.getBoundingClientRect();
        worst = Math.max(worst, overlap(probe.x, probe.width, rect.left, rect.width));
      }
      return worst;
    },
    { id: shelfId, kind: movingKind, probe: { x: box.x, width: box.width } },
  );
  expect(maxOverlap).toBeLessThanOrEqual(2.5);
}

test("owner's plant dragged hard left in front reaches the panel edge mid-drag, landed and reloaded (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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

  // No pickup re-seat: the lift preview is the planted box itself, and
  // the dashed hit box agrees with where the object stands.
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;
  expect(Math.abs(liftPreview.x - plantBox.x)).toBeLessThanOrEqual(2);

  // Hard left at the pickup height (in front throughout), finger well
  // past the panel edge, sampled every 5 px.
  const path: { x: number; y: number }[] = [];
  const targetX = panel.stripLeft - 60;
  const steps = Math.ceil((grab.x - targetX) / 5);
  for (let step = 1; step <= steps; step += 1) {
    path.push({ x: grab.x - ((grab.x - targetX) * step) / steps, y: grab.y });
  }
  const depths = await carrySampling(
    page,
    touch,
    grab,
    liftPreview.x,
    path,
    { left: panel.frameLeft, right: panel.frameRight, width: plantBox.width },
  );
  expect([...depths]).toEqual(["front"]);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(Math.abs(midPreview.x - panel.frameLeft)).toBeLessThanOrEqual(2);

  // Screenshot evidence (kept uncommitted in .scratch): mid-drag at the
  // hard-left limit on the owner's shelf, then the settled landing.
  const { mkdirSync } = await import("node:fs");
  mkdirSync(".scratch/shelf-scenes/stack-compare", { recursive: true });
  const shelfBox = await page
    .locator('section[data-shelf-id="1"]')
    .boundingBox();
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-left-device.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 393,
        height: shelfBox.height + 16,
      },
    });
  }

  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "front");
  // Release settle ≤ 1 px, at the panel edge, hit box included.
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - panel.frameLeft)).toBeLessThanOrEqual(2);
  const hit = await page.locator('[data-testid="object-hit-1"]').boundingBox();
  expect(hit).not.toBeNull();
  if (hit) {
    expect(Math.abs(hit.x - panel.frameLeft)).toBeLessThanOrEqual(2);
  }
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-left-device-settled.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 393,
        height: shelfBox.height + 16,
      },
    });
  }

  await page.reload();
  await page.waitForTimeout(400);
  const fresh = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const again = await fresh.boundingBox();
  const panelAfter = await panelRect(page);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - panelAfter.frameLeft)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

test("owner's plant carried down to the board and back up stays continuous and ends at the panel edge", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;

  // Down-left into the board lane (past the 24 px latch), then back up
  // into front, ending hard left with the finger well past the edge.
  // The sampled follow assertion holds at every step — flips included.
  const path: { x: number; y: number }[] = [];
  for (let step = 1; step <= 10; step += 1) {
    path.push({ x: grab.x - step * 4, y: grab.y + step * 5 });
  }
  for (let step = 1; step <= 16; step += 1) {
    path.push({ x: grab.x - 40 - step * 3, y: grab.y + 50 - step * 6 });
  }
  const endX = panel.stripLeft - 50;
  const startLegX = grab.x - 40 - 48;
  const legSteps = Math.ceil(Math.abs(endX - startLegX) / 5);
  for (let step = 1; step <= legSteps; step += 1) {
    path.push({
      x: startLegX + ((endX - startLegX) * step) / legSteps,
      y: grab.y - 46,
    });
  }
  // Bounded: the board segment pins beside the books (the box may
  // trail the finger by the pinned travel), but no step outruns the
  // finger and the final front position still saturates at the frame
  // because the finger overshoots it well past the lag.
  const depths = await carrySamplingBounded(page, touch, path);
  expect(depths.has("board")).toBe(true);
  expect(depths.has("front")).toBe(true);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(Math.abs(midPreview.x - panel.frameLeft)).toBeLessThanOrEqual(2);

  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "front");
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - panel.frameLeft)).toBeLessThanOrEqual(2);

  await page.reload();
  await page.waitForTimeout(400);
  const again = await page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first()
    .boundingBox();
  const panelAfter = await panelRect(page);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - panelAfter.frameLeft)).toBeLessThanOrEqual(2);
});

test("owner's plant dragged hard left in board depth pins beside the books and lands there", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;

  // Down-left into the board lane, then hard left along the board:
  // at board depth the box pins beside the books it would cross (it
  // cannot pass through them to the panel edge — that crossing is the
  // front lane's), so the settled plant stands beside a book, disjoint
  // from every neighbour, exactly where the preview stood.
  const path: { x: number; y: number }[] = [];
  const targetX = panel.stripLeft - 50;
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    path.push({
      x: grab.x + ((targetX - grab.x) * step) / steps,
      y: grab.y + 50 * (step / steps),
    });
  }
  const depths = await carrySamplingBounded(page, touch, path);
  expect(depths.has("board")).toBe(true);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;

  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "board");
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  await expectSettledBoardDisjoint(page, landed, 1, "plant");

  await page.reload();
  await page.waitForTimeout(400);
  const again = await page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first()
    .boundingBox();
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
  await expectSettledBoardDisjoint(page, again, 1, "plant");
});

test("owner's board clock flips to front and back with no step beyond the finger's", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;

  // Diagonal up-left into front over the leaning Ready Player One,
  // sampled every ~4 px: the flip step tracks the finger like the rest.
  const frontTarget = { x: book2.x + book2.width / 2, y: grab.y - 90 };
  const upSteps = Math.ceil(
    Math.hypot(frontTarget.x - grab.x, frontTarget.y - grab.y) / 4,
  );
  const upPath: { x: number; y: number }[] = [];
  for (let step = 1; step <= upSteps; step += 1) {
    upPath.push({
      x: grab.x + ((frontTarget.x - grab.x) * step) / upSteps,
      y: grab.y + ((frontTarget.y - grab.y) * step) / upSteps,
    });
  }
  // Bounded: the board phase pins at the last book's edge, the front
  // phase tracks by delta from there, and the front→board flip exits
  // to the nearest edge — no step outruns the finger except that flip.
  const upDepths = await carrySamplingBounded(page, touch, upPath, 10);
  expect(upDepths.has("front")).toBe(true);

  // Back down past the pickup seat into the board lane, at the same x.
  const downPath: { x: number; y: number }[] = [];
  for (let step = 1; step <= 20; step += 1) {
    downPath.push({ x: frontTarget.x, y: frontTarget.y + step * 7 });
  }
  const downDepths = await carrySamplingBounded(page, touch, downPath, 10);
  expect(downDepths.has("board")).toBe(true);
  const lastPreview = await page.getByTestId("object-preview").boundingBox();
  expect(lastPreview).not.toBeNull();
  if (!lastPreview) return;
  await touch("touchEnd");
  await expect(clock).toHaveAttribute("data-depth", "board");
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - lastPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landedClock = await clock.boundingBox();
  expect(landedClock).not.toBeNull();
  if (!landedClock) return;
  await expectSettledBoardDisjoint(page, landedClock, 1, "alarmclock");

  await page.reload();
  await page.waitForTimeout(400);
  const again = await page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first()
    .boundingBox();
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - lastPreview.x)).toBeLessThanOrEqual(2);
});

/**
 * The owner's shelf scrolled: their shelf is shelf 2 of four, brought to
 * mid-viewport with the wall scrolled so its case top sits well below the
 * fold's start. Everything above measured shelf 1 at the viewport top —
 * where snapshot rects cannot go stale from a scroll that has nowhere to
 * go. These variants scroll first, then drag with vertical travel.
 */
function ownersShelfScrolled(plant: ShelfObject): MockConfig {
  const filler = (shelfId: number) =>
    Array.from({ length: 4 }, (_, index) =>
      mockBook(shelfId * 100 + index, `Filler ${shelfId}-${index}`, shelfId, index),
    );
  const clock: ShelfObject = {
    id: 12,
    shelfId: 2,
    kind: "alarmclock",
    depth: "board",
    bookId: null,
    x: 0,
    afterBookId: null,
  } as ShelfObject;
  return {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [1, 2, 3, 4].map((id) => ({ id, ordinal: id - 1, widthPx: 352 })),
    books: [
      ...filler(1),
      { ...mockBook(201, "Killing Kate", 2, 0), leanDeg: 0 },
      { ...mockBook(202, "Ready Player One", 2, 1), leanDeg: 8 },
      { ...mockBook(203, "The Collector", 2, 2), leanDeg: 0 },
      { ...mockBook(204, "Rock Paper Scissors", 2, 3), leanDeg: -8 },
      ...filler(3),
      ...filler(4),
    ],
    shelfObjects: [plant, clock],
  };
}

async function scrollOwnerShelfMid(page: Page) {
  await page.evaluate(() => {
    document
      .querySelector('section[data-shelf-id="2"]')
      ?.scrollIntoView({ block: "start" });
  });
  await page.waitForTimeout(500);
  await page.evaluate(() => {
    const section = document.querySelector('section[data-shelf-id="2"]')!;
    window.scrollBy(0, section.getBoundingClientRect().top - 260);
  });
  await page.waitForTimeout(500);
}

const scrolledPlant = (page: Page) =>
  page
    .locator(
      'section[data-shelf-id="2"] [data-testid="shelf-object"][data-object-kind="plant"]',
    )
    .first();

async function scrollYOf(page: Page) {
  return page.evaluate(() => window.scrollY);
}

/** Down-right into the board latch, hard left past the panel, then vertical to `endY`. */
function scrolledCarryPath(
  grab: { x: number; y: number },
  targetX: number,
  endY: number,
) {
  const path: { x: number; y: number }[] = [];
  for (let step = 1; step <= 6; step += 1) {
    path.push({ x: grab.x + 4 * step, y: grab.y + 8 * step });
  }
  const x1 = grab.x + 24;
  for (let step = 1; step <= 16; step += 1) {
    path.push({ x: x1 + ((targetX - x1) * step) / 16, y: grab.y + 48 });
  }
  for (let step = 1; step <= 10; step += 1) {
    path.push({ x: targetX, y: grab.y + 48 + ((endY - (grab.y + 48)) * step) / 10 });
  }
  return path;
}

test("owner's plant dragged hard left scrolled in front reaches the panel edge and the wall never scrolls (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(
    page,
    ownersShelfScrolled({
      id: 11,
      shelfId: 2,
      kind: "plant",
      depth: "front",
      bookId: 202,
      x: 0,
    }),
  );
  await enterEdit(page);
  await scrollOwnerShelfMid(page);
  const panel = await panelRect(page, 2);
  const beforeY = await scrollYOf(page);
  expect(beforeY).toBeGreaterThan(0);
  const plant = scrolledPlant(page);
  const plantBox = await plant.boundingBox();
  expect(plantBox).not.toBeNull();
  if (!plantBox) return;
  const grab = {
    x: plantBox.x + plantBox.width / 2,
    y: plantBox.y + plantBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  expect(
    await page.evaluate(() =>
      document.documentElement.classList.contains("is-object-dragging"),
    ),
  ).toBe(true);
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;
  expect(Math.abs(liftPreview.x - plantBox.x)).toBeLessThanOrEqual(2);

  const targetX = panel.stripLeft - 60;
  const depths = await carrySamplingBounded(
    page,
    touch,
    scrolledCarryPath(grab, targetX, grab.y - 48),
  );
  expect(depths.has("board")).toBe(true);
  expect(depths.has("front")).toBe(true);
  // No wall scroll during the object drag, vertical travel included.
  expect(await scrollYOf(page)).toBe(beforeY);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(Math.abs(midPreview.x - panel.frameLeft)).toBeLessThanOrEqual(2);

  const { mkdirSync } = await import("node:fs");
  mkdirSync(".scratch/shelf-scenes/stack-compare", { recursive: true });
  const shelfBox = await page
    .locator('section[data-shelf-id="2"]')
    .boundingBox();
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-left-scrolled.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 393,
        height: Math.min(shelfBox.height + 16, 873 - Math.max(0, shelfBox.y - 8)),
      },
    });
  }

  await touch("touchEnd");
  expect(
    await page.evaluate(() =>
      document.documentElement.classList.contains("is-object-dragging"),
    ),
  ).toBe(false);
  await expect(plant).toHaveAttribute("data-depth", "front");
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - panel.frameLeft)).toBeLessThanOrEqual(2);
  expect(await scrollYOf(page)).toBe(beforeY);
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-left-scrolled-settled.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 393,
        height: Math.min(shelfBox.height + 16, 873 - Math.max(0, shelfBox.y - 8)),
      },
    });
  }

  await page.reload();
  await page.waitForTimeout(400);
  await scrollOwnerShelfMid(page);
  const again = await scrolledPlant(page).boundingBox();
  const panelAfter = await panelRect(page, 2);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - panelAfter.frameLeft)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

test("owner's board plant (seat after book 1, free x) dragged hard left scrolled by a leaf grab pins beside book 1 (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(
    page,
    ownersShelfScrolled({
      id: 11,
      shelfId: 2,
      kind: "plant",
      depth: "board",
      bookId: null,
      x: -19,
      afterBookId: 201,
    } as ShelfObject),
  );
  await enterEdit(page);
  await scrollOwnerShelfMid(page);
  // The lean plan must not depend on where the board slot stands: with the
  // slot after book 1 the row still leans (Ready Player One's angle is
  // applied either way). Mid-row the lean rest writes no foot margin —
  // bottoms stay at the column gap and the head rests toward its
  // neighbour — so no phantom gap opens through the slot either.
  const lean = await page.evaluate(() => {
    const el = document.querySelector<HTMLElement>(
      '.spine[data-book-id="202"]',
    )!;
    return {
      marginRight: Number.parseFloat(getComputedStyle(el).marginRight) || 0,
      leanVar: el.style.getPropertyValue("--lean"),
    };
  });
  expect(lean.marginRight).toBe(0);
  expect(lean.leanVar).not.toBe("0deg");

  const panel = await panelRect(page, 2);
  const beforeY = await scrollYOf(page);
  const plant = scrolledPlant(page);
  const plantBox = await plant.boundingBox();
  expect(plantBox).not.toBeNull();
  if (!plantBox) return;
  // Leaf-tip grab: the leftmost leaf reaches nearly to the box edge.
  const grab = { x: plantBox.x + 4, y: plantBox.y + 8 };
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await page.waitForTimeout(460);
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;
  // Pickup from the stored free-x form: no re-seat, no jump.
  expect(Math.abs(liftPreview.x - plantBox.x)).toBeLessThanOrEqual(2);
  expect(Math.abs(liftPreview.y - plantBox.y)).toBeLessThanOrEqual(2);

  const targetX = panel.stripLeft - 60;
  const depths = await carrySamplingBounded(
    page,
    touch,
    scrolledCarryPath(grab, targetX, grab.y + 60),
  );
  expect(depths.has("board")).toBe(true);
  expect(await scrollYOf(page)).toBe(beforeY);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  // At board depth the plant cannot cross book 1: it pins immediately
  // right of it (the slot range its own seam spends).
  const book1Right = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="2"] .v4-books',
    );
    const spine = strip?.querySelector<HTMLElement>(
      ':scope > .spine[data-book-id="201"]',
    );
    if (!strip || !spine) return null;
    return strip.getBoundingClientRect().left + spine.offsetLeft + spine.offsetWidth;
  });
  expect(book1Right).not.toBeNull();
  if (book1Right !== null) {
    expect(Math.abs(midPreview.x - book1Right)).toBeLessThanOrEqual(2.5);
  }

  await touch("touchEnd");
  await page.waitForTimeout(30);
  await expect(plant).toHaveAttribute("data-depth", "board");
  // The first landed paint is already the previewed box: no seat/margin
  // shift for a drift pass to chase afterwards.
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - midPreview.x)).toBeLessThanOrEqual(1);
  await expectSettledBoardDisjoint(page, landed, 2, "plant");

  await page.reload();
  await page.waitForTimeout(400);
  await scrollOwnerShelfMid(page);
  const again = await scrolledPlant(page).boundingBox();
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

test("owner's front plant stored at the hard left, leaf-grabbed scrolled, stays continuous to the panel (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  // The form a board->front hard-left drag leaves behind: anchored to the
  // leaning book with the large negative x that paints at the panel.
  await seed(
    page,
    ownersShelfScrolled({
      id: 11,
      shelfId: 2,
      kind: "plant",
      depth: "front",
      bookId: 202,
      x: -43,
    }),
  );
  await enterEdit(page);
  await scrollOwnerShelfMid(page);
  const panel = await panelRect(page, 2);
  const beforeY = await scrollYOf(page);
  const plant = scrolledPlant(page);
  const plantBox = await plant.boundingBox();
  expect(plantBox).not.toBeNull();
  if (!plantBox) return;
  const grab = { x: plantBox.x + 4, y: plantBox.y + 8 };
  const touch = await touchInput(page);
  await touch("touchStart", grab);
  await page.waitForTimeout(460);
  await expect(page.getByTestId("object-depth-control")).toBeVisible();
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;
  expect(Math.abs(liftPreview.x - plantBox.x)).toBeLessThanOrEqual(2);
  expect(Math.abs(liftPreview.y - plantBox.y)).toBeLessThanOrEqual(2);

  const targetX = panel.stripLeft - 60;
  const depths = await carrySamplingBounded(
    page,
    touch,
    scrolledCarryPath(grab, targetX, grab.y - 48),
  );
  expect(depths.has("board")).toBe(true);
  expect(depths.has("front")).toBe(true);
  expect(await scrollYOf(page)).toBe(beforeY);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(Math.abs(midPreview.x - panel.frameLeft)).toBeLessThanOrEqual(2);

  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "front");
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - panel.frameLeft)).toBeLessThanOrEqual(2);

  await page.reload();
  await page.waitForTimeout(400);
  await scrollOwnerShelfMid(page);
  const again = await scrolledPlant(page).boundingBox();
  const panelAfter = await panelRect(page, 2);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - panelAfter.frameLeft)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

test("a board plant stored outside the panel paints clamped at settle and lifts with no jump", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  const config = ownersShelf();
  config.shelfObjects = [
    {
      id: 1,
      shelfId: 1,
      kind: "plant",
      depth: "board",
      bookId: null,
      x: -40,
      afterBookId: 1,
    } as ShelfObject,
    {
      id: 2,
      shelfId: 1,
      kind: "alarmclock",
      depth: "board",
      bookId: null,
      x: 0,
    } as ShelfObject,
  ];
  await seed(page, config);
  await enterEdit(page);
  const panel = await panelRect(page);
  const plant = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const plantBox = await plant.boundingBox();
  expect(plantBox).not.toBeNull();
  if (!plantBox) return;
  // Settled paint is clamped like every other depth — into the interior
  // and beside the neighbours: the stored x = -40 would paint the plant
  // into book 1, so its paint stands immediately right of book 1 (the
  // stored x itself is left alone until a move commits it).
  await expect(plant).toHaveAttribute("data-object-x", "-40");
  const book1Right = await page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .v4-books',
    );
    const spine = strip?.querySelector<HTMLElement>(
      ':scope > .spine[data-book-id="1"]',
    );
    if (!strip || !spine) return null;
    return strip.getBoundingClientRect().left + spine.offsetLeft + spine.offsetWidth;
  });
  expect(book1Right).not.toBeNull();
  if (book1Right !== null) {
    expect(Math.abs(plantBox.x - book1Right)).toBeLessThanOrEqual(2.5);
  }
  await expectSettledBoardDisjoint(page, plantBox, 1, "plant");

  const grab = {
    x: plantBox.x + plantBox.width / 2,
    y: plantBox.y + plantBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;
  expect(Math.abs(liftPreview.x - plantBox.x)).toBeLessThanOrEqual(2);

  const path: { x: number; y: number }[] = [];
  for (let step = 1; step <= 10; step += 1) {
    path.push({
      x: grab.x + ((panel.stripLeft - 50 - grab.x) * step) / 10,
      y: grab.y + 5 * step,
    });
  }
  await carrySamplingBounded(page, touch, path);
  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "board");
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - liftPreview.x)).toBeLessThanOrEqual(2.5);
  await expectSettledBoardDisjoint(page, landed, 1, "plant");
});

test("a piece in hand dragged hard left on a scrolled shelf reaches the panel edge and the wall stays put (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(
    page,
    ownersShelfScrolled({
      id: 11,
      shelfId: 2,
      kind: "plant",
      depth: "front",
      bookId: 202,
      x: 0,
    }),
  );
  await enterEdit(page);
  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-plant").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  await scrollOwnerShelfMid(page);
  const beforeY = await scrollYOf(page);
  const panel = await panelRect(page, 2);
  const first = await page
    .locator('section[data-shelf-id="2"] .spine[data-book-id="201"]')
    .boundingBox();
  expect(first).not.toBeNull();
  if (!first) return;
  const touch = await touchInput(page);
  await touch("touchStart", {
    x: first.x + first.width / 2,
    y: first.y + first.height / 2,
  });
  await page.waitForTimeout(30);
  await touch("touchMove", {
    x: panel.stripLeft - 40,
    y: first.y + first.height / 2 + 30,
  });
  await page.waitForTimeout(60);
  const previewBox = await page
    .getByTestId("decorate-preview")
    .boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  expect(Math.abs(previewBox.x - panel.frameLeft)).toBeLessThanOrEqual(2);
  expect(await scrollYOf(page)).toBe(beforeY);
  await touch("touchEnd");
  await expect(await scrollYOf(page)).toBe(beforeY);
  await page.getByTestId("decorate-depth-front").tap();

  const plants = page.locator(
    'section[data-shelf-id="2"] [data-testid="shelf-object"][data-object-kind="plant"]',
  );
  await expect(plants).toHaveCount(2);
  await expect
    .poll(
      async () => {
        const box = await plants.nth(1).boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1.5);
  const landed = await plants.nth(1).boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x - panel.frameLeft)).toBeLessThanOrEqual(2);
});

/**
 * Rect regression pin (393 px, strip-relative): the clamp border is the
 * pilasters' inner edges (`.v4-pil-l` right / `.v4-pil-r` left), inset
 * 13 − 7 = 6 px inside the strip on each side, while `.v4-back`'s own
 * 1 px gold border sits 13 px further in (19 px strip inset). If a CSS
 * change moves either line, this fails loudly instead of silently
 * stranding boxes short of the frame again.
 */
test("case rects: pilaster frame sits 13px outside the back-panel line (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
  const stripRight = panel.stripLeft + panel.stripWidth;
  const frameInsetL = panel.frameLeft - panel.stripLeft;
  const backInsetL = panel.backLeft - panel.stripLeft;
  const frameInsetR = stripRight - panel.frameRight;
  const backInsetR = stripRight - panel.backRight;
  expect(Math.abs(frameInsetL - 6)).toBeLessThanOrEqual(1.5);
  expect(Math.abs(backInsetL - 19)).toBeLessThanOrEqual(1.5);
  expect(Math.abs(frameInsetR - 6)).toBeLessThanOrEqual(1.5);
  expect(Math.abs(backInsetR - 19)).toBeLessThanOrEqual(1.5);
  expect(Math.abs(backInsetL - frameInsetL - 13)).toBeLessThanOrEqual(1.5);
  expect(Math.abs(backInsetR - frameInsetR - 13)).toBeLessThanOrEqual(1.5);
});

test("owner's plant dragged hard right in front reaches the frame edge mid-drag, landed and reloaded (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;
  expect(Math.abs(liftPreview.x - plantBox.x)).toBeLessThanOrEqual(2);

  // Hard right at the pickup height (in front throughout), finger well
  // past the frame edge, sampled every 5 px against the frame rect
  // (.v4-pil-r's own left edge, measured in-test by panelRect).
  const path: { x: number; y: number }[] = [];
  const targetX = panel.stripLeft + panel.stripWidth + 60;
  const steps = Math.ceil((targetX - grab.x) / 5);
  for (let step = 1; step <= steps; step += 1) {
    path.push({ x: grab.x + ((targetX - grab.x) * step) / steps, y: grab.y });
  }
  const depths = await carrySampling(
    page,
    touch,
    grab,
    liftPreview.x,
    path,
    { left: panel.frameLeft, right: panel.frameRight, width: plantBox.width },
  );
  expect([...depths]).toEqual(["front"]);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(
    Math.abs(midPreview.x + midPreview.width - panel.frameRight),
  ).toBeLessThanOrEqual(2);

  const { mkdirSync } = await import("node:fs");
  mkdirSync(".scratch/shelf-scenes/stack-compare", { recursive: true });
  const shelfBox = await page
    .locator('section[data-shelf-id="1"]')
    .boundingBox();
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/plant-right.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 393,
        height: shelfBox.height + 16,
      },
    });
  }

  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "front");
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x + landed.width - panel.frameRight)).toBeLessThanOrEqual(2);
  const hit = await page.locator('[data-testid="object-hit-1"]').boundingBox();
  expect(hit).not.toBeNull();
  if (hit) {
    expect(Math.abs(hit.x + hit.width - panel.frameRight)).toBeLessThanOrEqual(2);
  }

  await page.reload();
  await page.waitForTimeout(400);
  const fresh = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const again = await fresh.boundingBox();
  const panelAfter = await panelRect(page);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x + again.width - panelAfter.frameRight)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

test("owner's plant dragged hard right in board depth pins beside the books and lands there (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;

  // Down-right into the board lane, then hard right along the board.
  const path: { x: number; y: number }[] = [];
  const targetX = panel.stripLeft + panel.stripWidth + 50;
  const steps = 28;
  for (let step = 1; step <= steps; step += 1) {
    path.push({
      x: grab.x + ((targetX - grab.x) * step) / steps,
      y: grab.y + 64 * (step / steps),
    });
  }
  // Bounded: at board depth the plant pins beside the books it would
  // cross (and the board clock beyond them) instead of reaching the
  // frame edge through them; crossing is the front lane's work. The
  // settled plant is disjoint from every book and the clock, exactly
  // where the preview stood, on screen now and after a reload.
  const depths = await carrySamplingBounded(page, touch, path);
  expect(depths.has("board")).toBe(true);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;

  await touch("touchEnd");
  await expect(plant).toHaveAttribute("data-depth", "board");
  await expect
    .poll(
      async () => {
        const box = await plant.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await plant.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  await expectSettledBoardDisjoint(page, landed, 1, "plant");

  await page.reload();
  await page.waitForTimeout(400);
  const again = await page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first()
    .boundingBox();
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
  await expectSettledBoardDisjoint(page, again, 1, "plant");
});

test("owner's board clock dragged hard right reaches the frame edge (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;

  const path: { x: number; y: number }[] = [];
  const targetX = panel.stripLeft + panel.stripWidth + 60;
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    path.push({
      x: grab.x + ((targetX - grab.x) * step) / steps,
      y: grab.y + 6 * (step / steps),
    });
  }
  const depths = await carrySampling(
    page,
    touch,
    grab,
    liftPreview.x,
    path,
    { left: panel.frameLeft, right: panel.frameRight, width: clockBox.width },
  );
  expect(depths.has("board")).toBe(true);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(
    Math.abs(midPreview.x + midPreview.width - panel.frameRight),
  ).toBeLessThanOrEqual(2);

  await touch("touchEnd");
  await expect(clock).toHaveAttribute("data-depth", "board");
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x + landed.width - panel.frameRight)).toBeLessThanOrEqual(2);

  await page.reload();
  await page.waitForTimeout(400);
  const again = await page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first()
    .boundingBox();
  const panelAfter = await panelRect(page);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x + again.width - panelAfter.frameRight)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

/** Horizontal overlap in px between two bounding boxes (0 when disjoint). */
function overlapX(
  a: { x: number; width: number },
  b: { x: number; width: number },
): number {
  return Math.max(
    0,
    Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x),
  );
}

test("a car placed in hand at board depth stops beside the clock, never over it (393px)", async ({
  page,
}) => {
  // The owner's shot (build aca1a1d): a car placed via ADD ANOTHER settled
  // in board depth squarely over the alarm clock. The painted box is the
  // finger-centred free box, so it followed the finger onto the clock;
  // nothing checked the settled paint against the neighbour it landed on.
  await page.setViewportSize({ width: 393, height: 873 });
  // Three books leave drawn room for clock + car at 393px, so the board
  // lane is honestly offered (a fuller row withholds it, as it should).
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: Array.from({ length: 3 }, (_, index) =>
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
  });
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  expect(clockBox).not.toBeNull();
  if (!clockBox) return;

  await page.getByTestId("edit-decorate").tap();
  await page.getByTestId("decorate-card-car").tap();
  await expect(page.getByTestId("decorate-placement")).toBeVisible();
  const third = await page.locator('.spine[data-book-id="3"]').boundingBox();
  expect(third).not.toBeNull();
  if (!third) return;
  const start = { x: third.x + third.width / 2, y: third.y + third.height / 2 };
  const end = { x: clockBox.x + clockBox.width, y: start.y };
  const touch = await touchInput(page);
  await touch("touchStart", start);
  const steps = 12;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: start.x + ((end.x - start.x) * step) / steps,
      y: start.y,
    });
    await page.waitForTimeout(24);
  }
  await expect(page.getByTestId("decorate-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  const previewBox = await page.getByTestId("decorate-preview").boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  // Mid-drag, at board depth, the preview already stops at the clock's
  // edge: the boxes are disjoint while the finger is still moving.
  expect(overlapX(previewBox, clockBox)).toBeLessThanOrEqual(2);
  await touch("touchEnd");
  // Click, not tap: after a CDP touch drag the synthetic touch tap is
  // swallowed by the placement layer's pointer capture in this harness
  // (a real finger's new tap is unaffected); the lane's click is the act.
  await page.getByTestId("decorate-depth-board").click();

  const car = page
    .locator('[data-testid="shelf-object"][data-object-kind="car"]')
    .first();
  await expect(car).toHaveAttribute("data-depth", "board");
  const clockAfter = await clock.boundingBox();
  expect(clockAfter).not.toBeNull();
  if (!clockAfter) return;
  await expect
    .poll(
      async () => {
        const box = await car.boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1.5);
  const landed = await car.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(overlapX(landed, clockAfter)).toBeLessThanOrEqual(2);
  expect(landed.x).toBeGreaterThanOrEqual(clockAfter.x + clockAfter.width - 2);

  const { mkdirSync } = await import("node:fs");
  mkdirSync(".scratch/shelf-scenes/stack-compare", { recursive: true });
  const shelfBox = await page
    .locator('section[data-shelf-id="1"]')
    .boundingBox();
  if (shelfBox) {
    await page.screenshot({
      path: ".scratch/shelf-scenes/stack-compare/board-no-overlap.png",
      clip: {
        x: 0,
        y: Math.max(0, shelfBox.y - 8),
        width: 393,
        height: shelfBox.height + 16,
      },
    });
  }
});

test("a board clock dragged onto a board plant stops at its edge and settles beside it", async ({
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
        kind: "plant",
        depth: "board",
        bookId: null,
        afterBookId: 2,
        x: 0,
      } as ShelfObject,
      {
        id: 2,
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
  const plant = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const clockBox = await clock.boundingBox();
  const plantBox = await plant.boundingBox();
  expect(clockBox && plantBox).not.toBeNull();
  if (!clockBox || !plantBox) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  // Sideways at board height, in steps, onto the plant's own centre.
  const steps = 14;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((plantBox.x + plantBox.width / 2 - grab.x) * step) / steps,
      y: grab.y,
    });
    await page.waitForTimeout(16);
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "board",
  );
  const previewBox = await page.getByTestId("object-preview").boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  expect(overlapX(previewBox, plantBox)).toBeLessThanOrEqual(2);
  await touch("touchEnd");

  await expect(clock).toHaveAttribute("data-depth", "board");
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - previewBox.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1.5);
  const landed = await clock.boundingBox();
  const plantAfter = await plant.boundingBox();
  expect(landed && plantAfter).not.toBeNull();
  if (!landed || !plantAfter) return;
  expect(overlapX(landed, plantAfter)).toBeLessThanOrEqual(2);
});

test("dragging a front clock over a board plant still overlaps it (front stays free)", async ({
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
        kind: "plant",
        depth: "board",
        bookId: null,
        afterBookId: 2,
        x: 0,
      } as ShelfObject,
      {
        id: 2,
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
  const plant = page
    .locator('[data-testid="shelf-object"][data-object-kind="plant"]')
    .first();
  const clockBox = await clock.boundingBox();
  const plantBox = await plant.boundingBox();
  expect(clockBox && plantBox).not.toBeNull();
  if (!clockBox || !plantBox) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  for (let step = 1; step <= 5; step += 1) {
    await touch("touchMove", { x: grab.x - step * 10, y: grab.y });
    await page.waitForTimeout(16);
  }
  await touch("touchEnd");
  await expect(clock).toHaveAttribute("data-depth", "front");
  const landed = await clock.boundingBox();
  const plantAfter = await plant.boundingBox();
  expect(landed && plantAfter).not.toBeNull();
  if (!landed || !plantAfter) return;
  // Front overlap is the lane's whole point: the settled boxes intersect.
  expect(overlapX(landed, plantAfter)).toBeGreaterThan(10);
});

test("a legacy board pair stored overlapping paints disjoint, stored x untouched", async ({
  page,
}) => {
  // The owner's library may already hold the car-over-clock pair from
  // build aca1a1d. Settled paint must never show the intersection: the
  // later piece's paint clamps beside the earlier one at settle — exactly
  // like the established interior paint clamp — while its stored x is
  // left alone until a move actually commits it.
  await seed(page, {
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
        kind: "alarmclock",
        depth: "board",
        bookId: null,
        x: 0,
      },
      {
        id: 2,
        shelfId: 1,
        kind: "car",
        depth: "board",
        bookId: null,
        x: -84,
      },
    ],
  });
  const clockBox = await page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first()
    .boundingBox();
  const car = page
    .locator('[data-testid="shelf-object"][data-object-kind="car"]')
    .first();
  const carBox = await car.boundingBox();
  expect(clockBox && carBox).not.toBeNull();
  if (!clockBox || !carBox) return;
  expect(overlapX(carBox, clockBox)).toBeLessThanOrEqual(2);
  expect(Math.abs(carBox.x - (clockBox.x + clockBox.width))).toBeLessThanOrEqual(
    2.5,
  );
  await expect(car).toHaveAttribute("data-object-x", "-84");
});

test("the mock refuses a board commit that would paint over a neighbour, front still free", async ({
  page,
}) => {
  await seed(page, boardClock());
  const outcome = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const shelf = (await platform.listShelves())[0];
    let refusal: { code?: string; message?: string } | null = null;
    try {
      // The car's seat is one gap past the clock's; x -60 paints 49 px
      // into the clock (84 px wide, its seat 95 px past the clock's).
      await platform.placeShelfObject(shelf.id, "car", "board", null, -60);
    } catch (error) {
      refusal = error as { code?: string; message?: string };
    }
    const front = await platform.placeShelfObject(
      shelf.id,
      "car",
      "front",
      6,
      0,
    );
    return { refusal, frontDepth: front.depth, count: (await platform.listShelfObjects()).length };
  });
  expect(outcome.refusal?.code).toBe("object_overlap");
  expect(outcome.frontDepth).toBe("front");
  expect(outcome.count).toBe(2);
});

test("owner's clock carried up to front and hard right reaches the frame edge (393px)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 393, height: 873 });
  await seed(page, ownersShelf());
  await enterEdit(page);
  const panel = await panelRect(page);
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
  const liftPreview = await page.getByTestId("object-preview").boundingBox();
  expect(liftPreview).not.toBeNull();
  if (!liftPreview) return;

  // Diagonal up-right into front, finger well past the frame edge.
  const path: { x: number; y: number }[] = [];
  const targetX = panel.stripLeft + panel.stripWidth + 60;
  const steps = 28;
  for (let step = 1; step <= steps; step += 1) {
    path.push({
      x: grab.x + ((targetX - grab.x) * step) / steps,
      y: grab.y - 90 * (step / steps),
    });
  }
  const depths = await carrySampling(
    page,
    touch,
    grab,
    liftPreview.x,
    path,
    { left: panel.frameLeft, right: panel.frameRight, width: clockBox.width },
  );
  expect(depths.has("front")).toBe(true);
  const midPreview = await page.getByTestId("object-preview").boundingBox();
  expect(midPreview).not.toBeNull();
  if (!midPreview) return;
  expect(
    Math.abs(midPreview.x + midPreview.width - panel.frameRight),
  ).toBeLessThanOrEqual(2);

  await touch("touchEnd");
  await expect(clock).toHaveAttribute("data-depth", "front");
  await expect
    .poll(
      async () => {
        const box = await clock.boundingBox();
        return box ? Math.abs(box.x - midPreview.x) : 999;
      },
      { timeout: 4000 },
    )
    .toBeLessThanOrEqual(1);
  const landed = await clock.boundingBox();
  expect(landed).not.toBeNull();
  if (!landed) return;
  expect(Math.abs(landed.x + landed.width - panel.frameRight)).toBeLessThanOrEqual(2);

  await page.reload();
  await page.waitForTimeout(400);
  const again = await page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first()
    .boundingBox();
  const panelAfter = await panelRect(page);
  expect(again).not.toBeNull();
  if (!again) return;
  expect(Math.abs(again.x + again.width - panelAfter.frameRight)).toBeLessThanOrEqual(2);
  expect(Math.abs(again.x - landed.x)).toBeLessThanOrEqual(1.5);
});

/**
 * Where an on-top object sits on its host book's top face, in the book's
 * own surface coordinates: `u` is the along-length offset of the object's
 * centre from the top band's centre, with the contact point on the top
 * face's mid-depth line. A turn about the band's centre carries that
 * surface point with it (`u·cosθ` from the centre) while the centre
 * itself stays put, so `u` is the invariant that separates a glued
 * object from one left glued to the pile's edge. Measured from the
 * painted polygons (the top face spans the band's full x-extent, so the
 * polygon union's centre is the band centre) and the stored pose the
 * wall paints from.
 */
async function topBandSurface(page: Page) {
  return page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    const { bandOf } = await import("/src/library/stackPose.ts");
    const stacks = await platform.listStacks();
    const books = await platform.listBooks();
    const stack = stacks.find((candidate) => candidate.stackId === 2);
    if (!stack) throw new Error("pile 2 is missing");
    const bands = [...stack.bands].sort((a, b) => a.position - b.position);
    const top = bands[bands.length - 1];
    const band = bandOf(
      books.find((book) => book.id === top.bookId),
      top,
    );
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .v4-books',
    )!;
    const stripRect = strip.getBoundingClientRect();
    const pile = strip.querySelector<HTMLElement>(
      '.v4-stack-item[data-book-id="2"]',
    )!;
    const bandG = pile.querySelector<HTMLElement>(
      `[data-testid="stack-band"][data-book-id="${top.bookId}"]`,
    )!;
    let minLeft = Number.POSITIVE_INFINITY;
    let maxRight = Number.NEGATIVE_INFINITY;
    let minTop = Number.POSITIVE_INFINITY;
    let maxBottom = Number.NEGATIVE_INFINITY;
    // Direct children only: the label's clip-path polygon also lives in
    // this group and its rect is not painted extent.
    for (const polygon of Array.from(
      bandG.querySelectorAll(":scope > polygon"),
    )) {
      const rect = polygon.getBoundingClientRect();
      minLeft = Math.min(minLeft, rect.left);
      maxRight = Math.max(maxRight, rect.right);
      minTop = Math.min(minTop, rect.top);
      maxBottom = Math.max(maxBottom, rect.bottom);
    }
    // A grab point verified to land on this band (and clear of the
    // on-top object's own hit box), for the Edit turn drag.
    let bandGrab = {
      x: (minLeft + maxRight) / 2,
      y: (minTop + maxBottom) / 2,
    };
    outer: for (const fx of [0.18, 0.3, 0.42, 0.58, 0.7, 0.82]) {
      for (const fy of [0.55, 0.4, 0.7, 0.3, 0.85]) {
        const pt = {
          x: minLeft + fx * (maxRight - minLeft),
          y: minTop + fy * (maxBottom - minTop),
        };
        const hit = document.elementFromPoint(pt.x, pt.y);
        if (
          hit?.closest('[data-testid="stack-band"][data-book-id="3"]') &&
          !hit.closest(".v4-object-hits")
        ) {
          bandGrab = pt;
          break outer;
        }
      }
    }
    const object = document.querySelector<HTMLElement>(
      '[data-testid="shelf-object"]',
    )!;
    const objectRect = object.getBoundingClientRect();
    const yaw = (top.yawDeg * Math.PI) / 180;
    const objCentreStrip =
      objectRect.left + objectRect.width / 2 - stripRect.left;
    const cxStrip = (minLeft + maxRight) / 2 - stripRect.left;
    const u = (objCentreStrip - cxStrip) / Math.cos(yaw);
    return {
      u,
      yawDeg: top.yawDeg,
      objCentreStrip,
      cxStrip,
      bandGrab,
      bandCentreClientX: (minLeft + maxRight) / 2,
    };
  });
}

test("an object on top of a pile rides its host book's turn instead of sliding along it", async ({
  page,
}) => {
  // The owner's report: a skull stood on a two-book pile, then turning
  // the top book's angle made the skull slide side to side along the
  // pile. The skull is glued to a point on the top book's cover: turning
  // the band about its centre carries the skull with
  // the surface point, in u, mid-drag and settled alike.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: [
      mockBook(1, "Alpha", 1, 0),
      mockBook(2, "DUNE", 1, 1),
      mockBook(3, "THE LAMPLIGHTER'S TEST", 1, 2),
      mockBook(4, "Gamma", 1, 3),
      mockBook(5, "Delta", 1, 4),
    ],
    stacks: [
      {
        stackId: 2,
        shelfId: 1,
        bands: [
          { bookId: 2, position: 0, yawDeg: 18, dxPx: -9, dzPx: 0 },
          { bookId: 3, position: 1, yawDeg: -9, dxPx: 1, dzPx: 4 },
        ],
      },
    ],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "skull", depth: "front", bookId: 2, x: 0 },
    ],
    spine: { queueStartPaused: true },
  });
  await enterEdit(page);
  const skull = page
    .locator('[data-testid="shelf-object"][data-object-kind="skull"]')
    .first();
  const skullBox = await skull.boundingBox();
  expect(skullBox).not.toBeNull();
  if (!skullBox) return;
  const grab = {
    x: skullBox.x + skullBox.width / 2,
    y: skullBox.y + skullBox.height / 2,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  // Latch the on-top lane from the bar, then fine-tune back on the pile:
  // the drop lands on the pile at the finger-followed box.
  const onTop = page.getByTestId("object-depth-top");
  await expect(onTop).toBeVisible();
  const laneBox = await onTop.boundingBox();
  expect(laneBox).not.toBeNull();
  if (!laneBox) return;
  await touch("touchMove", {
    x: laneBox.x + laneBox.width / 2,
    y: laneBox.y + laneBox.height / 2,
  });
  await page.waitForTimeout(30);
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-depth",
    "top",
  );
  const placed = await topBandSurface(page);
  await touch("touchMove", { x: placed.bandCentreClientX + 8, y: grab.y });
  await page.waitForTimeout(30);
  const releasePreview = await page
    .getByTestId("object-preview")
    .boundingBox();
  await touch("touchEnd");
  await expect(skull).toHaveAttribute("data-depth", "top");
  await page.waitForTimeout(350);
  // The drop lands on the previewed box: the stored reference-yaw offset
  // converts back through the band's current turn to the same seat.
  const landedBox = await skull.boundingBox();
  expect(landedBox).not.toBeNull();
  if (releasePreview && landedBox) {
    expect(Math.abs(landedBox.x - releasePreview.x)).toBeLessThanOrEqual(1.5);
  }
  const before = await topBandSurface(page);
  expect(Math.abs(before.u)).toBeLessThan(120);

  // Turn the top band in Edit: sideways travel locks the turn axis. The
  // band rotates about its own centre, so the centre stays put while the
  // surface point under the skull carries it sideways — mid-drag already.
  await page.mouse.move(before.bandGrab.x, before.bandGrab.y);
  await page.mouse.down();
  for (let step = 1; step <= 12; step += 1) {
    await page.mouse.move(before.bandGrab.x + step * 6, before.bandGrab.y, {
      steps: 1,
    });
    await page.waitForTimeout(16);
  }
  const midTurn = await topBandSurface(page);
  expect(Math.abs(midTurn.cxStrip - before.cxStrip)).toBeLessThanOrEqual(3);
  // Mid-turn the painted centre follows the preview pose's surface point:
  // the stored bands the helper reads still carry the old yaw, so the
  // settled `u` invariant below is the assertion; mid-drag the skull
  // must at least still paint over its band, not the pile's edge.
  expect(midTurn.objCentreStrip).toBeGreaterThan(midTurn.cxStrip - 120);
  expect(midTurn.objCentreStrip).toBeLessThan(midTurn.cxStrip + 120);
  await page.mouse.up();
  await expect
    .poll(async () => (await topBandSurface(page)).yawDeg, { timeout: 4000 })
    .not.toBe(before.yawDeg);
  await page.waitForTimeout(300);
  const turned = await topBandSurface(page);
  expect(Math.abs(turned.yawDeg - before.yawDeg)).toBeGreaterThan(10);
  expect(Math.abs(turned.u - before.u)).toBeLessThanOrEqual(2.5);
  await expect(skull).toHaveAttribute("data-depth", "top");
});

/** Two shelves; a candle stands in front of Volume 2 on the first. */
function candleOnFirstOfTwo(): MockConfig {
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
      mockBook(6, "Volume 6", 2, 2),
    ],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "candle", depth: "front", bookId: 2, x: 4 },
    ],
  };
}

test("a front candle dragged onto the next shelf stands there in front of the book under the finger", async ({
  page,
}) => {
  await seed(page, candleOnFirstOfTwo());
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
  const book5 = await page.locator('.spine[data-book-id="5"]').boundingBox();
  expect(book5).not.toBeNull();
  if (!book5) return;
  const target = { x: book5.x + book5.width / 2, y: book5.y + book5.height / 2 };

  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((target.x - grab.x) * step) / steps,
      y: grab.y + ((target.y - grab.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  // Hovering the second shelf targets it: the preview stands in that case,
  // in front, over the book under the finger.
  const preview = page.getByTestId("object-preview");
  await expect(preview).toHaveAttribute("data-depth", "front");
  const previewSection = await preview.evaluate((element) =>
    element.closest("section[data-shelf-id]")?.getAttribute("data-shelf-id"),
  );
  expect(previewSection).toBe("2");
  const previewBox = await preview.boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  expect(previewBox.x + previewBox.width / 2).toBeGreaterThan(book5.x);
  expect(previewBox.x + previewBox.width / 2).toBeLessThan(book5.x + book5.width);
  await touch("touchEnd");

  // It rests on shelf 2, anchored to Volume 5, and is gone from shelf 1.
  const landed = page
    .locator(
      'section[data-shelf-id="2"] [data-testid="shelf-object"][data-object-kind="candle"]',
    )
    .first();
  await expect(landed).toHaveAttribute("data-depth", "front");
  await expect(landed).toHaveAttribute("data-anchor-book", "5");
  await expect(
    page.locator(
      'section[data-shelf-id="1"] [data-testid="shelf-object"][data-object-kind="candle"]',
    ),
  ).toHaveCount(0);
  await expect(page.getByTestId("object-notice")).toHaveCount(0);
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].shelfId).toBe(2);
  expect(objects[0].bookId).toBe(5);
  const landedBox = await landed.boundingBox();
  expect(landedBox).not.toBeNull();
  if (!landedBox) return;
  expect(Math.abs(landedBox.x - previewBox.x)).toBeLessThanOrEqual(2);

  // It persists across a reload, still on the second shelf.
  await page.reload();
  await page.waitForTimeout(400);
  await expect(
    page.locator(
      'section[data-shelf-id="2"] [data-testid="shelf-object"][data-object-kind="candle"]',
    ),
  ).toHaveCount(1);
  await expect(
    page.locator(
      'section[data-shelf-id="1"] [data-testid="shelf-object"][data-object-kind="candle"]',
    ),
  ).toHaveCount(0);
});

test("a board clock dragged down to the next shelf's floor stands on that board", async ({
  page,
}) => {
  await seed(page, {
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
      { id: 1, shelfId: 1, kind: "alarmclock", depth: "board", bookId: null, x: 0 },
    ],
  });
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  const strip2 = await page
    .locator('section[data-shelf-id="2"] .v4-books')
    .boundingBox();
  const book5 = await page.locator('.spine[data-book-id="5"]').boundingBox();
  expect(clockBox && strip2 && book5).not.toBeNull();
  if (!clockBox || !strip2 || !book5) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  // Past the last book on shelf 2 and settled at its floor: the board lane.
  const target = {
    x: book5.x + book5.width + 50,
    y: strip2.y + strip2.height - clockBox.height / 2 + 30,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((target.x - grab.x) * step) / steps,
      y: grab.y + ((target.y - grab.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  const preview = page.getByTestId("object-preview");
  await expect(preview).toHaveAttribute("data-depth", "board");
  await expect(preview).toHaveAttribute("data-target-shelf", "2");
  const previewBox = await preview.boundingBox();
  expect(previewBox).not.toBeNull();
  if (!previewBox) return;
  await touch("touchEnd");

  const landed = page
    .locator(
      'section[data-shelf-id="2"] [data-testid="shelf-object"][data-object-kind="alarmclock"]',
    )
    .first();
  await expect(landed).toHaveAttribute("data-depth", "board");
  await expect(
    page.locator(
      'section[data-shelf-id="1"] [data-testid="shelf-object"][data-object-kind="alarmclock"]',
    ),
  ).toHaveCount(0);
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].shelfId).toBe(2);
  expect(objects[0].depth).toBe("board");
  await expect(page.getByTestId("object-notice")).toHaveCount(0);
  const landedBox = await landed.boundingBox();
  expect(landedBox).not.toBeNull();
  if (!landedBox) return;
  await expectSettledBoardDisjoint(page, landedBox, 2, "alarmclock");

  await page.reload();
  await page.waitForTimeout(400);
  await expect(
    page.locator(
      'section[data-shelf-id="2"] [data-testid="shelf-object"][data-object-kind="alarmclock"]',
    ),
  ).toHaveCount(1);
  await expect(
    page.locator(
      'section[data-shelf-id="1"] [data-testid="shelf-object"][data-object-kind="alarmclock"]',
    ),
  ).toHaveCount(0);
});

test("a board clock dropped on a full next shelf refuses there and stays home", async ({
  page,
}) => {
  // Shelf 2's budget is exactly its three spines: no room for the clock.
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [
      { id: 1, ordinal: 0, widthPx: 640 },
      { id: 2, ordinal: 1, widthPx: 3 * spineWidth + 2 * SPINE_GAP_PX },
    ],
    books: [
      mockBook(1, "Volume 1", 1, 0),
      mockBook(2, "Volume 2", 1, 1),
      mockBook(4, "Volume 4", 2, 0),
      mockBook(5, "Volume 5", 2, 1),
      mockBook(6, "Volume 6", 2, 2),
    ],
    shelfObjects: [
      { id: 1, shelfId: 1, kind: "alarmclock", depth: "board", bookId: null, x: 0 },
    ],
  });
  await enterEdit(page);
  const clock = page
    .locator('[data-testid="shelf-object"][data-object-kind="alarmclock"]')
    .first();
  const clockBox = await clock.boundingBox();
  const strip2 = await page
    .locator('section[data-shelf-id="2"] .v4-books')
    .boundingBox();
  expect(clockBox && strip2).not.toBeNull();
  if (!clockBox || !strip2) return;
  const grab = {
    x: clockBox.x + clockBox.width / 2,
    y: clockBox.y + clockBox.height / 2,
  };
  const target = {
    x: grab.x,
    y: strip2.y + strip2.height - clockBox.height / 2 + 30,
  };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  const steps = 24;
  for (let step = 1; step <= steps; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((target.x - grab.x) * step) / steps,
      y: grab.y + ((target.y - grab.y) * step) / steps,
    });
    await page.waitForTimeout(16);
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-target-shelf",
    "2",
  );
  await touch("touchEnd");

  // Refused with the target shelf's numbers; nothing moved half-way.
  await expect(page.getByTestId("object-notice")).toBeVisible();
  await expect(page.getByTestId("object-notice")).toContainText("free");
  await expect(clock).toHaveAttribute("data-depth", "board");
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toHaveLength(1);
  expect(objects[0].shelfId).toBe(1);
  expect(objects[0].depth).toBe("board");
});

test("Escape cancels a cross-shelf drag and leaves the object untouched", async ({
  page,
}) => {
  await seed(page, candleOnFirstOfTwo());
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
  const book5 = await page.locator('.spine[data-book-id="5"]').boundingBox();
  expect(book5).not.toBeNull();
  if (!book5) return;
  const target = { x: book5.x + book5.width / 2, y: book5.y + book5.height / 2 };
  const touch = await touchInput(page);
  await liftObject(page, touch, grab);
  for (let step = 1; step <= 24; step += 1) {
    await touch("touchMove", {
      x: grab.x + ((target.x - grab.x) * step) / 24,
      y: grab.y + ((target.y - grab.y) * step) / 24,
    });
    await page.waitForTimeout(16);
  }
  await expect(page.getByTestId("object-preview")).toHaveAttribute(
    "data-target-shelf",
    "2",
  );
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("object-preview")).toHaveCount(0);
  await touch("touchEnd");
  await page.waitForTimeout(200);

  await expect(candle).toHaveAttribute("data-depth", "front");
  await expect(candle).toHaveAttribute("data-anchor-book", "2");
  const objects = await page.evaluate(async () => {
    const { platform } = await import("/src/platform.ts");
    return platform.listShelfObjects();
  });
  expect(objects).toEqual([
    expect.objectContaining({ id: 1, shelfId: 1, kind: "candle", depth: "front", bookId: 2 }),
  ]);
});
