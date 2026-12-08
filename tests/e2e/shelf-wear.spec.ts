import { expect, test, type Page } from "@playwright/test";

import type { Book, MockConfig } from "../../src/platform";

function spineStrip(colour: string): string {
  return (
    "data:image/svg+xml;utf8," +
    encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" width="52" height="236">` +
        `<rect width="52" height="236" fill="${colour}"/>` +
        `</svg>`,
    )
  );
}

function mockBook(
  id: number,
  title: string,
  contentHash: string,
  overrides: Partial<Book> = {},
): Book {
  return {
    id,
    contentHash,
    format: "epub",
    title,
    authors: ["A. Author"],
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
    ...overrides,
  };
}

/**
 * The three binding styles, with three known ages. Alpha is the most worn,
 * Gamma the most faded; Beta sits between them.
 */
function books(): Book[] {
  return [
    mockBook(1, "Alpha", "wear-alpha", {
      spineStyle: "art",
      spineDataUrl: spineStrip("#5a201c"),
      readingStatus: "finished",
    }),
    mockBook(2, "Beta", "wear-beta", { spineStyle: "cloth" }),
    mockBook(3, "Gamma", "wear-gamma", { spineStyle: "typography" }),
  ];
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

async function seedBooks(page: Page) {
  await seed(page, {
    state: "ready",
    folderName: "PocketLibrary",
    shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
    books: books(),
  });
  await page.getByTestId("spine").first().waitFor();
  await page.waitForTimeout(150);
}

function spine(page: Page, title: string) {
  return page.locator(`[data-testid="spine"]`, { hasText: title }).first();
}

async function age(page: Page, title: string) {
  return spine(page, title).evaluate((element) => {
    const style = getComputedStyle(element as HTMLElement);
    return {
      wear: Number.parseFloat(style.getPropertyValue("--wear")),
      fade: Number.parseFloat(style.getPropertyValue("--fade")),
    };
  });
}

async function longPress(page: Page, target: ReturnType<typeof spine>) {
  const box = await target.boundingBox();
  expect(box).not.toBeNull();
  if (!box) throw new Error("spine has no box");
  const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  // The lift is the direct drag now: a short sideways move, not a hold.
  await page.mouse.move(start.x + 10, start.y, { steps: 2 });
  await page.waitForTimeout(20);
  await expect(page.locator(".spine.is-dragging-source")).toHaveCount(1);
  return start;
}

test("every spine wears a hidden decorative dust layer", async ({ page }) => {
  await seedBooks(page);

  const spines = page.getByTestId("spine");
  await expect(spines).toHaveCount(3);
  for (const title of ["Alpha", "Beta", "Gamma"]) {
    const dust = spine(page, title).getByTestId("spine-dust");
    await expect(dust, `${title} has a dust layer`).toHaveCount(1);
    await expect(dust).toHaveAttribute("aria-hidden", "true");
    await expect(dust).toHaveCSS("pointer-events", "none");
    await expect(dust.locator("i"), `${title} has head and foot grit`).toHaveCount(
      2,
    );
    await expect(dust.locator(".dust-head")).toHaveCount(1);
    await expect(dust.locator(".dust-foot")).toHaveCount(1);
    // The title still reads through the dust.
    await expect(spine(page, title).locator(".st")).toBeVisible();
  }
});

test("dust sits above art and scrim, below type, foot and ribbons", async ({
  page,
}) => {
  await seedBooks(page);

  const layers = await spine(page, "Alpha").evaluate((element) => {
    const z = (selector: string) => {
      const node = element.querySelector<HTMLElement>(selector);
      return node ? Number(getComputedStyle(node).zIndex) : null;
    };
    return {
      art: z(".spine-generated"),
      scrim: z(".spine-smoke"),
      dust: z('[data-testid="spine-dust"]'),
      title: z(".spine-text"),
      foot: z(".spine-foot"),
      ribbon: z(".gold-ribbon"),
    };
  });
  expect(layers).toEqual({
    art: 0,
    scrim: 1,
    dust: 3,
    title: 4,
    foot: 5,
    ribbon: 6,
  });
});

test("each book's grit sits at its own offset", async ({ page }) => {
  await seedBooks(page);

  const grains = await Promise.all(
    ["Alpha", "Beta", "Gamma"].map(async (title) => {
      const dust = spine(page, title).getByTestId("spine-dust");
      return dust.evaluate((element) => {
        const head = element.querySelector<HTMLElement>(".dust-head");
        const foot = element.querySelector<HTMLElement>(".dust-foot");
        return {
          head: head ? getComputedStyle(head).backgroundPosition : null,
          foot: foot ? getComputedStyle(foot).backgroundPosition : null,
        };
      });
    }),
  );
  expect(new Set(grains.map((grain) => grain.head)).size).toBeGreaterThan(1);
  expect(new Set(grains.map((grain) => grain.foot)).size).toBeGreaterThan(1);
});

test("the head chip fades away before it can look printed on", async ({
  page,
}) => {
  await seedBooks(page);

  for (const title of ["Alpha", "Beta", "Gamma"]) {
    const value = await spine(page, title).evaluate((element) => {
      const dust = element.querySelector<HTMLElement>('[data-testid="spine-dust"]');
      if (!dust) throw new Error(`${title} has no dust layer`);
      return {
        fade: Number.parseFloat(getComputedStyle(element).getPropertyValue("--fade")),
        chip: Number.parseFloat(getComputedStyle(dust, "::after").opacity),
      };
    });
    expect(value.chip).toBeCloseTo(value.fade === 0 ? 0 : value.fade * 0.85, 2);
  }
});

test("each book carries its own age, and the styles all age", async ({
  page,
}) => {
  await seedBooks(page);

  const ages = await Promise.all(
    ["Alpha", "Beta", "Gamma"].map((title) => age(page, title)),
  );
  for (const value of ages) {
    expect(value.wear).toBeGreaterThanOrEqual(0.4);
    expect(value.wear).toBeLessThanOrEqual(1);
    expect([0, 0.5, 1]).toContain(value.fade);
  }
  expect(new Set(ages.map((value) => value.wear)).size).toBeGreaterThan(1);
  expect(new Set(ages.map((value) => value.fade)).size).toBeGreaterThan(1);
});

test("a moved book keeps its age, and the ghost carries it", async ({
  page,
}) => {
  await seedBooks(page);

  const before = await age(page, "Alpha");
  const start = await longPress(page, spine(page, "Alpha"));

  const ghost = page.getByTestId("spine-drag-ghost");
  await expect(ghost).toBeVisible();
  const ghostAge = await ghost.evaluate((element) => {
    const style = getComputedStyle(element as HTMLElement);
    return {
      wear: Number.parseFloat(style.getPropertyValue("--wear")),
      fade: Number.parseFloat(style.getPropertyValue("--fade")),
      filter: style.filter,
    };
  });
  expect({ wear: ghostAge.wear, fade: ghostAge.fade }).toEqual(before);
  // The lift shadow is folded into the binding's wear filter, not replacing it.
  expect(ghostAge.filter).toContain("drop-shadow");
  expect(ghostAge.filter).toContain("saturate");
  await expect(ghost.getByTestId("spine-dust")).toHaveCount(1);

  const gammaBox = await spine(page, "Gamma").boundingBox();
  expect(gammaBox).not.toBeNull();
  if (!gammaBox) return;
  await page.mouse.move(start.x, gammaBox.y + gammaBox.height / 2, {
    steps: 6,
  });
  await page.mouse.move(
    gammaBox.x + gammaBox.width + 4,
    gammaBox.y + gammaBox.height / 2,
    { steps: 4 },
  );
  await page.mouse.up();

  await expect(page.getByTestId("spine").nth(2)).toHaveAttribute(
    "data-book-id",
    "1",
  );
  expect(await age(page, "Alpha")).toEqual(before);
});

test("wear changes no spine's box or hit area", async ({ page }) => {
  await seedBooks(page);

  const boxes = await page.getByTestId("spine").evaluateAll((elements) =>
    elements.map((element) => {
      const spine = element as HTMLElement;
      const style = getComputedStyle(spine);
      return {
        id: spine.dataset.bookId,
        slot: spine.dataset.slot,
        width: spine.offsetWidth,
        height: spine.offsetHeight,
        declaredWidth: Number.parseFloat(
          style.getPropertyValue("--w").trim(),
        ),
        declaredHeight: Number.parseFloat(
          style.getPropertyValue("--h").trim(),
        ),
      };
    }),
  );
  for (const box of boxes) {
    expect(box.width, `book ${box.id} keeps its width`).toBe(
      box.declaredWidth,
    );
    expect(box.height, `book ${box.id} keeps its height`).toBe(
      box.declaredHeight,
    );
  }

  // The decorative layer contributes nothing to layout.
  await page.evaluate(() => {
    for (const dust of document.querySelectorAll('[data-testid="spine-dust"]')) {
      dust.remove();
    }
  });
  const withoutDust = await page.getByTestId("spine").evaluateAll((elements) =>
    elements.map((element) => {
      const spine = element as HTMLElement;
      return {
        id: spine.dataset.bookId,
        slot: spine.dataset.slot,
        width: spine.offsetWidth,
        height: spine.offsetHeight,
      };
    }),
  );
  expect(withoutDust).toEqual(
    boxes.map(({ id, slot, width, height }) => ({ id, slot, width, height })),
  );
});
