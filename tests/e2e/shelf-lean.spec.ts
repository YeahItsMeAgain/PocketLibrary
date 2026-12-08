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

type PaintedSpine = { id: number; left: number; top: number; lean: number };

/** Every spine's painted position, including a FLIP that is still running. */
async function paintedSpines(page: Page): Promise<PaintedSpine[]> {
  return page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .spines',
    );
    if (!strip) throw new Error("shelf strip is missing");
    return [...strip.querySelectorAll<HTMLElement>(":scope > .spine")].map(
      (element) => {
        const parent = element.offsetParent as HTMLElement;
        const parentBox = parent.getBoundingClientRect();
        const raw = getComputedStyle(element).transform;
        const matrix = new DOMMatrixReadOnly(raw === "none" ? undefined : raw);
        return {
          id: Number(element.dataset.bookId),
          left: parentBox.left + element.offsetLeft + matrix.e,
          top: parentBox.top + element.offsetTop + matrix.f,
          lean: (Math.atan2(matrix.b, matrix.a) * 180) / Math.PI,
        };
      },
    );
  });
}

/**
 * The painted position each new FLIP animation starts from. The keyframe is a
 * translate from the spine's new layout offset, so adding the slide's first
 * keyframe to that offset recovers where the animation begins on screen.
 */
async function flipStarts(page: Page): Promise<PaintedSpine[]> {
  return page.evaluate(() => {
    const strip = document.querySelector<HTMLElement>(
      'section[data-shelf-id="1"] .spines',
    );
    if (!strip) throw new Error("shelf strip is missing");
    return [...strip.querySelectorAll<HTMLElement>(":scope > .spine")]
      .map((element) => {
        const animation = document
          .getAnimations()
          .find(
            (entry) =>
              entry.constructor.name === "Animation" &&
              (entry.effect as KeyframeEffect | null)?.target === element,
          );
        if (!animation) return null;
        const first =
          (animation.effect as KeyframeEffect)
            .getKeyframes()[0]
            ?.transform?.toString() ?? "";
        const translate =
          /translate\(\s*(-?[\d.]+)px,\s*(-?[\d.]+)px\)/.exec(first);
        if (!translate) return null;
        const parent = element.offsetParent as HTMLElement;
        const parentBox = parent.getBoundingClientRect();
        return {
          id: Number(element.dataset.bookId),
          left:
            parentBox.left +
            element.offsetLeft +
            Number.parseFloat(translate[1]),
          top:
            parentBox.top + element.offsetTop + Number.parseFloat(translate[2]),
          lean: 0,
        };
      })
      .filter((entry): entry is PaintedSpine => entry !== null);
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

    // Foot-out is ceil(height * sin(angle)), reserved on the lean side.
    const footOut = Math.ceil(
      Math.sin((degrees * Math.PI) / 180) * spine.height,
    );
    footOutTotal += footOut;
    if (direction > 0) {
      expect(spine.marginRight, `book ${spine.id} right reserve`).toBe(footOut);
      expect(spine.marginLeft, `book ${spine.id} left margin`).toBe(0);
      // A right lean pivots on the bottom-right corner.
      expect(spine.originX).toBeCloseTo(spine.width, 0);
    } else {
      expect(spine.marginLeft, `book ${spine.id} left reserve`).toBe(footOut);
      expect(spine.marginRight, `book ${spine.id} right margin`).toBe(0);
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

  // No spine paints across its neighbour.
  for (let index = 1; index < row.spines.length; index += 1) {
    const gap = minGap(row.spines[index - 1].quad, row.spines[index].quad);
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

test("a preview slides and re-leans in one motion, and holds still", async ({
  page,
}) => {
  await seedRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });
  // One slot right: the row around the source re-plans, so several visible
  // neighbours change lean while they slide.
  const second = await layoutBox(page, 2);
  await page.mouse.move(second.x + 10, second.top + second.height * 0.8);
  // Let React commit the preview before inspecting the animations.
  await page.waitForTimeout(30);

  const during = await spineAnimations(page);
  const flips = during.filter((entry) => entry.kind === "Animation");
  expect(flips.length, "the preview uses Web Animations").toBeGreaterThan(0);
  expect(
    during.filter(
      (entry) =>
        entry.kind === "CSSTransition" && entry.transitionProperty === "transform",
    ),
    "the stylesheet transition never animates the preview",
  ).toHaveLength(0);

  // The slide starts from the old lean, not from an upright or already-turned
  // spine: at least one keyframe pair turns a leaning book toward a new angle.
  const reLeaning = flips.some((entry) => {
    const [first, last] = entry.keyframes;
    if (!first || !last) return false;
    const from = /rotate\((-?[\d.]+)deg\)/.exec(first);
    const to = /rotate\((-?[\d.]+)deg\)/.exec(last);
    return Boolean(from && to && from[1] !== to[1]);
  });
  expect(reLeaning, "a leaning book keeps its old lean at the start").toBe(true);

  // Holding the pointer still at one preview position settles, and no frame
  // moves again.
  await page.waitForTimeout(260);
  const frames = await sampleFrames(page, 6);
  for (const frame of frames) expect(frame).toEqual(frames[0]);

  const held = await measureRow(page);
  const heldOrder = held.spines.map((spine) => spine.id);
  const heldLeans = new Map(held.spines.map((spine) => [spine.id, spine.lean]));
  expect(heldOrder).toEqual([2, 1, 3, 4, 5, 6, 7]);

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await expect(page.getByTestId("spine").nth(1)).toHaveText("The Collector");
  await page.waitForTimeout(260);

  const after = await measureRow(page);
  expectPosedRow(after);
  expect(after.spines.map((spine) => spine.id)).toEqual(heldOrder);
  // The row settles into the leans the reader saw, with no second plan.
  expect(
    after.spines
      .filter((spine) => spine.id !== 1)
      .map((spine) => [spine.id, spine.lean]),
  ).toEqual(
    [...heldLeans.entries()].filter(([id]) => id !== 1),
  );
});

test("a second preview inside the slide starts from the painted row", async ({
  page,
}) => {
  await seedRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });

  // First preview: across several slots. The row starts sliding.
  const fourth = await layoutBox(page, 4);
  await page.mouse.move(fourth.x + 10, fourth.y);
  // 80ms into the 200ms slide, hold the frame so the next assertion reads the
  // exact painted position the reader is looking at when the second preview
  // lands; the app still captures that position, not the slide's destination.
  await page.waitForTimeout(80);
  await page.evaluate(() => {
    for (const animation of document.getAnimations()) {
      const target = (animation.effect as KeyframeEffect | null)?.target;
      if (
        animation.constructor.name === "Animation" &&
        target instanceof HTMLElement &&
        target.classList.contains("spine")
      ) {
        animation.currentTime = 80;
        animation.pause();
      }
    }
  });
  const painted = new Map(
    (await paintedSpines(page)).map((spine) => [spine.id, spine]),
  );
  // A second, clearly different insertion: the end of the row.
  const last = await layoutBox(page, 7);
  await page.mouse.move(last.x + last.width + 6, last.y);
  await page.waitForTimeout(30);

  const starts = await flipStarts(page);
  expect(starts.length, "the second preview slides the row").toBeGreaterThan(0);
  // A destination capture would restart every slide at the first slide's end,
  // jumping the painted row. At least one spine must start where it was seen.
  const continuous = starts.filter((start) => {
    const seen = painted.get(start.id);
    return seen && Math.hypot(start.left - seen.left, start.top - seen.top) < 1;
  });
  expect(
    continuous.length,
    "the new slide begins at the painted position, not the old destination",
  ).toBeGreaterThan(0);

  // Let any animation the second preview left alone finish before the drop;
  // the hold above was only to read one exact painted frame.
  await page.evaluate(() => {
    for (const animation of document.getAnimations()) animation.play();
  });
  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  // The drop's own FLIP runs for 200ms after the second preview's slide.
  await page.waitForTimeout(500);

  // The end state settles with no frame still moving.
  const frames = await sampleFrames(page, 4);
  for (const frame of frames) expect(frame).toEqual(frames[0]);
  const after = await measureRow(page);
  expect(after.spines.map((spine) => spine.id)).toEqual([2, 3, 4, 5, 6, 7, 1]);
  expectPosedRow(after);
});

test("a cancelled drag slides the row home instead of snapping", async ({
  page,
}) => {
  await seedRow(page);
  const before = await measureRow(page);

  const source = await layoutBox(page, 1);
  await liftAt(page, { x: source.x, y: source.y });
  const second = await layoutBox(page, 2);
  await page.mouse.move(second.x + 10, second.y);
  await page.waitForTimeout(260);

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
    "the return home slides with Web Animations",
  ).toBeGreaterThan(0);

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  // The returning ghost and the source's own settle take up to ~510ms after
  // the release; wait past both before reading the settled row.
  await page.waitForTimeout(620);

  // The row has settled: no frame moves any spine again.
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

test("reduced motion applies the new leans without sliding", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await seedRow(page);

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

  // The preview still planned: book 3 is upright between its neighbours and
  // book 4 has turned onto the taller book 5.
  const held = await measureRow(page);
  const heldById = new Map(held.spines.map((spine) => [spine.id, spine]));
  expect(Math.abs(heldById.get(3)!.lean)).toBeLessThan(0.5);
  expect(heldById.get(4)!.lean).toBeLessThan(-4);

  await page.mouse.up();
  await expect(page.getByTestId("spine-drag-ghost")).toHaveCount(0);
  await page.waitForTimeout(60);

  const after = await measureRow(page);
  expect(after.spines.map((spine) => spine.id)).toEqual([2, 1, 3, 4, 5, 6, 7]);
  expectPosedRow(after);
});
