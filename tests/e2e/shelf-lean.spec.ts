import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";
import { SPINE_GAP_PX } from "../../src/library/shelfRoom.ts";
import { installLayoutHelpers } from "./layout-helpers";

function mockBook(
  id: number,
  title: string,
  contentHash: string,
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

/**
 * A row whose heights alternate enough to scatter leans. The widths sum to
 * 225px and the strip is ~352px at the standard viewport, so every spine can
 * keep its declared width and one can also hold a lean.
 */
const ROW: Array<[number, string, string]> = [
  [1, "The Collector", "shelf-lean-824"],
  [2, "Ready Player One", "shelf-lean-1007"],
  [3, "Rock Paper Scissors", "shelf-lean-556"],
  [4, "Killing Kate", "shelf-lean-466"],
  [5, "The Lamplighter's Test", "shelf-lean-820"],
  [6, "Needful Things", "shelf-lean-1186"],
  [7, "The Picture of Dorian Gray", "shelf-lean-1194"],
];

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

async function seedRow(page: Page) {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: ROW.map(([id, title, hash]) => mockBook(id, title, hash)),
  });
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(150);
}

type Point = { x: number; y: number };

interface SpineMeasurement {
  id: number;
  width: number;
  height: number;
  declaredWidth: number;
  offsetWidth: number;
  lean: number;
  marginLeft: number;
  marginRight: number;
  originX: number;
  quad: Point[];
}

interface RowMeasurement {
  stripWidth: number;
  stripBottom: number;
  spines: SpineMeasurement[];
}

/** The horizontal span of a convex polygon at one height, or null. */
function spanAt(polygon: Point[], y: number): [number, number] | null {
  const xs: number[] = [];
  for (let index = 0; index < polygon.length; index += 1) {
    const a = polygon[index];
    const b = polygon[(index + 1) % polygon.length];
    if (a.y === b.y) continue;
    if ((a.y <= y && b.y >= y) || (b.y <= y && a.y >= y)) {
      xs.push(a.x + ((y - a.y) / (b.y - a.y)) * (b.x - a.x));
    }
  }
  return xs.length < 2 ? null : [Math.min(...xs), Math.max(...xs)];
}

/** Smallest horizontal gap between two quads where they share vertical space. */
function minGap(left: Point[], right: Point[]): number {
  const top = Math.max(
    Math.min(...left.map((p) => p.y)),
    Math.min(...right.map((p) => p.y)),
  );
  const bottom = Math.min(
    Math.max(...left.map((p) => p.y)),
    Math.max(...right.map((p) => p.y)),
  );
  let gap = Number.POSITIVE_INFINITY;
  for (let y = top + 0.25; y < bottom; y += 0.25) {
    const a = spanAt(left, y);
    const b = spanAt(right, y);
    if (!a || !b) continue;
    gap = Math.min(gap, b[0] - a[1]);
  }
  return gap;
}

/** Read the row's layout boxes, its leans and the rotated quads, in one pass. */
async function measureRow(page: Page): Promise<RowMeasurement> {
  return page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .spines',
    );
    if (!strip) throw new Error("shelf strip is missing");
    const stripBox = strip.getBoundingClientRect();
    const spines = [
      ...strip.querySelectorAll<HTMLElement>(":scope > .spine"),
    ].map((element) => {
      const style = getComputedStyle(element);
      // Read the live transform before overriding it: a computed style
      // declaration can stay on the overridden value until the next recalc.
      const raw = style.transform.trim();
      const [ox, oy] = style.transformOrigin.split(/\s+/).map(parseFloat);
      // Measure the untransformed layout box; a leaning spine's rect is
      // rotated.
      const box = window.__pocketLibraryLayout!.untransformed(
        element,
        (rect) => rect,
      );

      const nums =
        raw === "none" || !raw.includes("(")
          ? [1, 0, 0, 1, 0, 0]
          : raw.slice(raw.indexOf("(") + 1, -1).split(",").map(Number);
      const [a, b, c, d] = nums;
      const quad = [
        [0, 0],
        [box.width, 0],
        [box.width, box.height],
        [0, box.height],
      ].map(([x, y]) => ({
        x: box.left + ox + a * (x - ox) + c * (y - oy),
        y: box.top + oy + b * (x - ox) + d * (y - oy),
      }));
      return {
        id: Number(element.dataset.bookId),
        width: box.width,
        height: box.height,
        declaredWidth: Number.parseFloat(
          style.getPropertyValue("--w").trim(),
        ),
        offsetWidth: element.offsetWidth,
        lean:
          raw === "none" || !raw.includes("(")
            ? 0
            : (Math.atan2(b, a) * 180) / Math.PI,
        marginLeft: Number.parseFloat(style.marginLeft) || 0,
        marginRight: Number.parseFloat(style.marginRight) || 0,
        originX: ox,
        quad,
      };
    });
    return {
      stripWidth: strip.clientWidth,
      stripBottom: stripBox.bottom,
      spines,
    };
  });
}

/** A spine's own layout box, measured without its lean. */
async function layoutBox(page: Page, bookId: number) {
  return page.evaluate((id) => {
    const spine = document.querySelector<HTMLElement>(
      `[data-testid="spine"][data-book-id="${id}"]`,
    );
    if (!spine) throw new Error(`book ${id} is missing`);
    const box = window.__pocketLibraryLayout!.untransformed(
      spine,
      (rect) => rect,
    );
    return {
      left: box.left,
      top: box.top,
      width: box.width,
      height: box.height,
      x: box.left + box.width / 2,
      y: box.top + box.height / 2,
    };
  }, bookId);
}

/** The animations the shelf's spines are currently running. */
async function spineAnimations(page: Page) {
  return page.evaluate(() => {
    return document
      .getAnimations()
      .map((animation) => {
        const effect = animation.effect as KeyframeEffect | null;
        const target = effect?.target;
        if (!(target instanceof HTMLElement)) return null;
        if (!target.classList.contains("spine")) return null;
        if (target.classList.contains("drag-ghost")) return null;
        if (!target.closest("section[data-shelf-id]")) return null;
        return {
          kind: animation.constructor.name,
          transitionProperty:
            (animation as Animation & { transitionProperty?: string })
              .transitionProperty ?? null,
          bookId: Number(target.dataset.bookId),
          keyframes:
            effect?.getKeyframes().map((frame) => frame.transform ?? "") ?? [],
        };
      })
      .filter((entry) => entry !== null);
  });
}

/** Sample every spine's painted transform over consecutive frames. */
async function sampleFrames(page: Page, count = 6) {
  return page.evaluate(async (frames) => {
    const read = () =>
      [
        ...document.querySelectorAll<HTMLElement>(
          'section[data-shelf-id="1"] .spines > .spine',
        ),
      ].map((element) => ({
        id: Number(element.dataset.bookId),
        transform: getComputedStyle(element).transform,
      }));
    const samples: Array<ReturnType<typeof read>> = [];
    for (let index = 0; index < frames; index += 1) {
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => resolve());
      });
      samples.push(read());
    }
    return samples;
  }, count);
}

/** Direct-drag a spine's layout centre until the lift fires (no hold). */
async function liftAt(page: Page, point: { x: number; y: number }) {
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  await page.mouse.move(point.x + 10, point.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(page.getByTestId("spine-drag-ghost")).toBeVisible();
}

/** Every rule the reader can observe about the posed row. */
function expectPosedRow(row: RowMeasurement) {
  expect(row.spines.length).toBeGreaterThan(0);
  let footOutTotal = 0;
  for (const [index, spine] of row.spines.entries()) {
    // No spine is squeezed to make room for a lean.
    expect(spine.offsetWidth, `book ${spine.id} keeps its width`).toBe(
      spine.declaredWidth,
    );

    const leaning = Math.abs(spine.lean) > 0.01;
    if (!leaning) {
      expect(spine.marginLeft, `book ${spine.id} left margin`).toBe(0);
      expect(spine.marginRight, `book ${spine.id} right margin`).toBe(0);
      continue;
    }

    const direction = spine.lean > 0 ? 1 : -1;
    const degrees = Math.abs(spine.lean);
    expect(degrees).toBeGreaterThanOrEqual(4 - 0.01);
    expect(degrees).toBeLessThanOrEqual(8 + 0.01);
    // The angle is stable per book: 4 + (id * 7) % 5.
    expect(Math.abs(degrees - (4 + ((spine.id * 7) % 5)))).toBeLessThan(0.05);

    const support = row.spines[index + direction];
    expect(support, `book ${spine.id} has a support`).toBeTruthy();
    expect(
      support.height,
      `book ${spine.id} rests on a neighbour at least 8px taller`,
    ).toBeGreaterThanOrEqual(spine.height + 8);

    // Foot-out is ceil(height * sin(angle)). The reserve margin is
    // written only at a row end, where the lean runs into the frame and
    // nothing exists for the head to rest on; mid-row the head rests
    // toward its neighbour with bottoms at the plain column gap
    // (lean rest), so no margin separates the feet.
    const footOut = Math.ceil(
      Math.sin((degrees * Math.PI) / 180) * spine.height,
    );
    if (direction > 0) {
      const expectedReserve =
        index === row.spines.length - 1 ? footOut : 0;
      expect(spine.marginRight, `book ${spine.id} right reserve`).toBe(
        expectedReserve,
      );
      expect(spine.marginLeft, `book ${spine.id} left margin`).toBe(0);
      footOutTotal += expectedReserve;
      // A right lean pivots on the bottom-right corner.
      expect(spine.originX).toBeCloseTo(spine.width, 0);
    } else {
      const expectedReserve = index === 0 ? footOut : 0;
      expect(spine.marginLeft, `book ${spine.id} left reserve`).toBe(
        expectedReserve,
      );
      expect(spine.marginRight, `book ${spine.id} right margin`).toBe(0);
      footOutTotal += expectedReserve;
      // A left lean pivots on the bottom-left corner.
      expect(spine.originX).toBeCloseTo(0, 0);
    }

    // The pivot foot stays on the board; the other foot may lift, but no
    // corner may dip below the shelf floor.
    const lowest = Math.max(...spine.quad.map((point) => point.y));
    expect(
      Math.abs(lowest - row.stripBottom),
      `book ${spine.id} foot on the board`,
    ).toBeLessThanOrEqual(1.5);
    expect(lowest).toBeLessThanOrEqual(row.stripBottom + 0.5);
  }

  // The planned row, including every lean's reserve, fits the strip. The
  // seams count the hand-placed gap the stylesheet draws (SPINE_GAP_PX = 11),
  // not a fixed one.
  const widths = row.spines.reduce(
    (sum, spine) => sum + spine.declaredWidth,
    0,
  );
  expect(
    widths + (row.spines.length - 1) * SPINE_GAP_PX + footOutTotal,
  ).toBeLessThanOrEqual(row.stripWidth);

  // No spine paints across its neighbour — except a lean-rest pair: a
  // book leaning toward its neighbour rests its head over the seam, so
  // the painted quads may meet there. Pairs with no lean into the seam
  // keep a clear gap.
  for (let index = 1; index < row.spines.length; index += 1) {
    const leftBook = row.spines[index - 1];
    const rightBook = row.spines[index];
    const resting = leftBook.lean > 0.01 || rightBook.lean < -0.01;
    if (resting) continue;
    const gap = minGap(leftBook.quad, rightBook.quad);
    expect(gap, `gap between ${index - 1} and ${index}`).toBeGreaterThanOrEqual(
      0.9,
    );
  }
}

test("leans scatter onto taller neighbours without crossing", async ({
  page,
}) => {
  await seedRow(page);

  const wide = await measureRow(page);
  expect(wide.spines).toHaveLength(ROW.length);
  expectPosedRow(wide);

  const leaning = wide.spines.filter((spine) => Math.abs(spine.lean) > 0.01);
  expect(leaning.length).toBeGreaterThan(0);
  expect(new Set(leaning.map((spine) => Math.sign(spine.lean)))).toEqual(
    new Set([1, -1]),
  );
});

test("a narrower shelf keeps every width and drops leans", async ({ page }) => {
  await seedRow(page);
  const wide = await measureRow(page);
  const wideLeans = wide.spines.filter(
    (spine) => Math.abs(spine.lean) > 0.01,
  ).length;
  expect(wideLeans).toBeGreaterThan(0);

  // The 320 viewport's strip (~282px) is too narrow for the full seven-book
  // row with the hand-placed seam (291px upright), so the narrow row is
  // seeded with the last six books: 247px upright still affords a lean.
  // addInitScript runs before the reload re-mounts the wall.
  await page.addInitScript(() => {
    const raw = window.__POCKETLIBRARY_MOCK__;
    if (raw && Array.isArray(raw.books)) {
      raw.books = raw.books.slice(1);
    }
  });
  await page.setViewportSize({ width: 320, height: 844 });
  await page.reload();
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(100);

  const narrow = await measureRow(page);
  expectPosedRow(narrow);
  const narrowLeans = narrow.spines.filter(
    (spine) => Math.abs(spine.lean) > 0.01,
  ).length;
  expect(narrowLeans).toBeLessThan(wideLeans);
});

test("the row still holds its rules after a real move", async ({ page }) => {
  await seedRow(page);

  // Press the layout box's centre, not a leaning spine's axis-aligned box.
  const start = await page.evaluate(() => {
    const spine = document.querySelector<HTMLElement>(
      '[data-testid="spine"][data-book-id="1"]',
    );
    if (!spine) throw new Error("source spine is missing");
    const box = window.__pocketLibraryLayout!.untransformed(
      spine,
      (rect) => rect,
    );
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  });
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  await page.mouse.move(start.x + 10, start.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(page.getByTestId("spine-drag-ghost")).toBeVisible();

  const last = page.getByTestId("spine").nth(ROW.length - 1);
  const lastBox = await last.boundingBox();
  expect(lastBox).not.toBeNull();
  if (!lastBox) return;
  // Stay in the target's lower half: a direct drag that ends on an upper half
  // now means "lay it on", which is a pile, not a reorder.
  await page.mouse.move(
    lastBox.x + lastBox.width + 6,
    lastBox.y + lastBox.height * 0.8,
    { steps: 8 },
  );
  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await expect(page.getByTestId("spine").nth(ROW.length - 1)).toHaveText(
    "The Collector",
  );
  await page.waitForTimeout(250);

  const moved = await measureRow(page);
  expectPosedRow(moved);
});

test("a lifted leaning book keeps an upright ghost from its own box", async ({
  page,
}) => {
  await seedRow(page);
  const row = await measureRow(page);
  const leaning = row.spines.find((spine) => Math.abs(spine.lean) > 0.01);
  expect(leaning, "a leaning source to lift").toBeTruthy();
  if (!leaning) return;

  const box = await layoutBox(page, leaning.id);
  await liftAt(page, { x: box.x, y: box.y });

  const ghost = await page.getByTestId("spine-drag-ghost").evaluate((element) => {
    const rect = element.getBoundingClientRect();
    const raw = getComputedStyle(element).transform;
    const matrix = new DOMMatrixReadOnly(raw === "none" ? undefined : raw);
    return {
      // The live drag offset is a transform; left/top are the box the ghost
      // lifted from.
      left: parseFloat((element as HTMLElement).style.left),
      top: parseFloat((element as HTMLElement).style.top),
      width: rect.width,
      height: rect.height,
      rotation: (Math.atan2(matrix.b, matrix.a) * 180) / Math.PI,
      lean: getComputedStyle(element).getPropertyValue("--lean").trim(),
    };
  });

  // The ghost is the source's own unrotated box, not its rotated bounding box.
  expect(ghost.rotation).toBeCloseTo(0, 1);
  expect(ghost.lean).toBe("0deg");
  expect(ghost.width).toBeCloseTo(box.width, 0);
  expect(ghost.height).toBeCloseTo(box.height, 0);
  expect(ghost.left).toBeCloseTo(box.left, 0);
  expect(ghost.top).toBeCloseTo(box.top, 0);
});

test("neighbours hold still during a drag preview, and the drop settles the row", async ({
  page,
}) => {
  await seedRow(page);
  const before = await measureRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });
  // One slot right: mid-drag the row must not re-plan or slide at all —
  // neighbours keep their exact order, layout and leans until the drop.
  const second = await layoutBox(page, 2);
  await page.mouse.move(second.x + 10, second.top + second.height * 0.8);
  await page.waitForTimeout(30);

  const during = await spineAnimations(page);
  expect(
    during.filter((entry) => entry.kind === "Animation"),
    "no FLIP slide runs mid-drag",
  ).toHaveLength(0);

  // Holding the pointer still moves no frame.
  const frames = await sampleFrames(page, 6);
  for (const frame of frames) expect(frame).toEqual(frames[0]);

  const held = await measureRow(page);
  expect(held.spines.map((spine) => spine.id)).toEqual(
    before.spines.map((spine) => spine.id),
  );
  // The source's own transform is suppressed while lifted (its ghost
  // carries the book); every neighbour's measured row is byte-identical.
  const neighboursOf = (row: typeof before) =>
    row.spines.filter((spine) => spine.id !== 1);
  expect(neighboursOf(held)).toEqual(neighboursOf(before));

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await expect(page.getByTestId("spine").nth(1)).toContainText("The Collector");
  await page.waitForTimeout(260);

  // The commit reorders and the row settles into a valid posed row.
  const after = await measureRow(page);
  expectPosedRow(after);
  expect(after.spines.map((spine) => spine.id)).toEqual([2, 1, 3, 4, 5, 6, 7]);
});

test("a second preview position keeps neighbours still until the drop", async ({
  page,
}) => {
  await seedRow(page);
  const before = await measureRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });

  // First preview: across several slots. Nothing moves. The pointer
  // stays at the source's own height: following each target centre would
  // rise to a taller book's centre and read as a stack lift.
  const fourth = await layoutBox(page, 4);
  await page.mouse.move(fourth.x + 10, source.y);
  await page.waitForTimeout(80);
  expect((await measureRow(page)).spines.map((s) => s.id)).toEqual(
    before.spines.map((s) => s.id),
  );
  expect(
    (await measureRow(page)).spines.filter((s) => s.id !== 1),
  ).toEqual(before.spines.filter((s) => s.id !== 1));

  // A second, clearly different insertion: the end of the row. The strip
  // carries only the insertion marker (index 6); the row is still unmoved.
  // Aim past the last book into the strip's empty tail rather than at its
  // centre: the centre is inside that book's stack zone, so a dwell there
  // (the assertions below take longer than the dwell on a loaded machine)
  // would turn this reorder into a pile candidate and the drop would
  // stack — or refuse for room — instead of moving to the end. Past the
  // zone's 20px expansion no pile candidate exists at any dwell.
  const last = await layoutBox(page, 7);
  await page.mouse.move(last.x + last.width / 2 + 32, source.y);
  await page.waitForTimeout(30);
  await expect(
    page.locator('section[data-shelf-id="1"] .spines'),
  ).toHaveAttribute("data-insertion-index", "6");
  expect(
    (await measureRow(page)).spines.filter((s) => s.id !== 1),
  ).toEqual(before.spines.filter((s) => s.id !== 1));

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await page.waitForTimeout(500);

  const frames = await sampleFrames(page, 4);
  for (const frame of frames) expect(frame).toEqual(frames[0]);
  const after = await measureRow(page);
  expect(after.spines.map((spine) => spine.id)).toEqual([2, 3, 4, 5, 6, 7, 1]);
  expectPosedRow(after);
});

test("a cancelled drag returns the book home with neighbours unmoved", async ({
  page,
}) => {
  await seedRow(page);
  const before = await measureRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });
  const second = await layoutBox(page, 2);
  await page.mouse.move(second.x + 10, second.y);
  await page.waitForTimeout(260);
  expect(
    (await measureRow(page)).spines.filter((s) => s.id !== 1),
  ).toEqual(before.spines.filter((s) => s.id !== 1));

  // Leave every shelf horizontally, without tripping the edge auto-scroll.
  const escape = await page.evaluate(() => {
    const section = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"]',
    );
    if (!section) throw new Error("shelf is missing");
    const box = section.getBoundingClientRect();
    return {
      x: Math.min(window.innerWidth - 2, box.right + 12),
      y: box.top + box.height / 2,
    };
  });
  await page.mouse.move(escape.x, escape.y);
  await page.waitForTimeout(30);

  const during = await spineAnimations(page);
  expect(
    during.filter((entry) => entry.kind === "Animation").length,
    "no slide runs on the way out either",
  ).toBe(0);

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await page.waitForTimeout(620);

  const frames = await sampleFrames(page, 4);
  for (const frame of frames) expect(frame).toEqual(frames[0]);

  const after = await measureRow(page);
  expect(after.spines.map((spine) => spine.id)).toEqual(
    before.spines.map((spine) => spine.id),
  );
  after.spines.forEach((spine, index) => {
    expect(spine.lean, `book ${spine.id} returns to its old lean`).toBeCloseTo(
      before.spines[index].lean,
      1,
    );
  });
  expectPosedRow(after);
});

test("reduced motion: neighbours hold still mid-drag and settle on drop", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await seedRow(page);
  const before = await measureRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });
  const second = await layoutBox(page, 2);
  await page.mouse.move(second.x + 10, second.top + second.height * 0.8);
  await page.waitForTimeout(30);

  const during = await spineAnimations(page);
  expect(
    during.filter(
      (entry) =>
        entry.kind === "Animation" ||
        (entry.kind === "CSSTransition" && entry.transitionProperty === "transform"),
    ),
    "reduced motion runs no slide",
  ).toHaveLength(0);

  // Mid-drag nothing has re-planned: order and leans are the committed row.
  expect(
    (await measureRow(page)).spines.filter((s) => s.id !== 1),
  ).toEqual(before.spines.filter((s) => s.id !== 1));

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await page.waitForTimeout(60);

  const after = await measureRow(page);
  expect(after.spines.map((spine) => spine.id)).toEqual([2, 1, 3, 4, 5, 6, 7]);
  expectPosedRow(after);
});
