import { expect, test } from "@playwright/test";

import type { LibgenResult } from "../../src/platform";

/**
 * Acquisition cover previews: the row thumbnail, the single sheet cover, the
 * honest empty/unavailable/loading states and the 390/320 DPR-2 evidence.
 */

test.use({
  viewport: { width: 390, height: 844 },
  deviceScaleFactor: 2,
  isMobile: true,
  hasTouch: true,
});

const EVIDENCE = ".scratch/acq-cover/evidence";

function result(index: number, overrides: Partial<LibgenResult> = {}): LibgenResult {
  return {
    md5: `md5${String(index).padStart(29, "0")}`,
    title: `A Victorian Book ${index}`,
    authors: ["Ada Author"],
    publisher: "Brass & Co.",
    year: 2021,
    language: "English",
    pages: 200,
    sizeText: "3 MB",
    sizeBytes: 3_000_000,
    extension: "epub",
    fileId: 1000 + index,
    coverUrl: `https://libgen.li/covers/1000/md5${String(index).padStart(29, "0")}.jpg`,
    source: "libgen.li",
    mirrors: [{ label: "libgen.li", url: `https://libgen.li/ads.php?md5=${index}` }],
    ...overrides,
  };
}

async function boot(
  page: import("@playwright/test").Page,
  config: Record<string, unknown> = {},
) {
  await page.addInitScript((mock) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = {
      state: "ready",
      folderName: "PocketLibrary",
      books: [],
      // The covers spec supplies its own catalogue and counts exact rows, so
      // it asks for Libgen alone; the second catalogue is covered by its own
      // tests.
      includeMotw: false,
      ...mock,
    };
  }, config);
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Search" })
    .click();
  await expect(page.getByTestId("search-view")).toBeVisible();
  await page.getByTestId("search-title").fill("Rock Paper Scissors");
  await page.getByTestId("search-submit").click();
  await expect(page.getByTestId("search-result").first()).toBeVisible();
}

async function openFirst(page: import("@playwright/test").Page) {
  await page.getByTestId("search-result").first().click();
  await expect(page.getByTestId("result-detail")).toBeVisible();
}

async function expectNoHorizontalScroll(page: import("@playwright/test").Page) {
  const overflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth -
      document.documentElement.clientWidth,
  );
  expect(overflow).toBeLessThanOrEqual(0);
}

test("rows show covers lazily, some present and some honestly missing", async ({
  page,
}) => {
  const clean = Array.from({ length: 8 }, (_, index) => {
    const missing = index === 1 || index === 5;
    return result(index, {
      title: missing
        ? `A Book Without A Cover ${index}`
        : `A Victorian Book ${index}`,
      coverUrl: missing
        ? null
        : `https://libgen.li/covers/1000/md5${String(index).padStart(29, "0")}.jpg`,
    });
  });
  await boot(page, { searchResults: clean, searchTotal: clean.length });

  await expect(page.getByTestId("search-result-cover").first()).toHaveAttribute(
    "data-state",
    "found",
  );
  await expect(page.getByTestId("search-result-cover").nth(1)).toHaveAttribute(
    "data-state",
    "none",
  );
  // The fifth row is below the fold: no image is requested until it is near.
  await expect(page.getByTestId("search-result-cover").nth(5)).toHaveAttribute(
    "data-state",
    "loading",
  );
  await page.getByTestId("search-result").nth(5).scrollIntoViewIfNeeded();
  await expect(page.getByTestId("search-result-cover").nth(5)).toHaveAttribute(
    "data-state",
    "none",
  );

  // The thumbnail is decorative: the title is adjacent and is the only name.
  await expect(page.getByTestId("search-result-cover").first()).toHaveAttribute(
    "aria-hidden",
    "true",
  );
  await expect(page.getByTestId("search-result").first()).toContainText(
    "A Victorian Book 0",
  );

  await page.getByTestId("search-result").nth(1).scrollIntoViewIfNeeded();
  await page.screenshot({ path: `${EVIDENCE}/results-390.png` });
  await page.setViewportSize({ width: 320, height: 720 });
  await expectNoHorizontalScroll(page);
  await page.screenshot({ path: `${EVIDENCE}/results-320.png` });
});

test("only visible rows ask for a thumbnail", async ({ page }) => {
  const rows = Array.from({ length: 25 }, (_, index) => result(index));
  await boot(page, { searchResults: rows, searchTotal: 25 });

  const calls = () =>
    page.evaluate(
      () =>
        (
          window as unknown as { __POCKETLIBRARY_COVER_CALLS__?: string[] }
        ).__POCKETLIBRARY_COVER_CALLS__?.length ?? 0,
    );

  await expect.poll(calls).toBeGreaterThan(0);
  const before = await calls();
  expect(before).toBeLessThan(25);

  await page.evaluate(() =>
    window.scrollTo(0, document.documentElement.scrollHeight),
  );
  await expect.poll(calls).toBeGreaterThan(before);
});

test("the sheet shows exactly one cover, named for the book", async ({ page }) => {
  await boot(page);
  await openFirst(page);

  const preview = page.getByTestId("result-cover-preview");
  await expect(preview).toHaveAttribute("data-state", "found");
  await expect(preview.locator("img")).toHaveCount(1);
  await expect(preview.locator("img")).toHaveAttribute(
    "alt",
    "Cover of Rock Paper Scissors by Alice Feeney",
  );
  await expect(preview).toContainText("Cover from libgen.li");
  // The sheet repeats no second image.
  await expect(page.getByTestId("result-detail").locator("img")).toHaveCount(1);
  // Download is in the sticky action above the metadata, not below the fold.
  await expect(page.getByTestId("result-download")).toBeInViewport();

  await page.screenshot({ path: `${EVIDENCE}/detail-390.png` });
  await page.setViewportSize({ width: 320, height: 720 });
  await expectNoHorizontalScroll(page);
  await expect(page.getByTestId("result-download")).toBeInViewport();
  await page.screenshot({ path: `${EVIDENCE}/detail-320.png` });
});

test("the frame keeps its size when the full cover replaces the thumbnail", async ({
  page,
}) => {
  // The cached row thumbnail (66×100) stands in while the slow full cover
  // (324×500) loads. Both must fill the same frame, or the sheet visibly
  // jumps when the full image lands.
  await boot(page, { resultCoverFullDelayMs: 5_000 });
  await expect(page.getByTestId("search-result-cover").first()).toHaveAttribute(
    "data-state",
    "found",
  );
  await openFirst(page);

  const preview = page.getByTestId("result-cover-preview");
  const image = preview.locator("img");
  await expect(image).toHaveAttribute("width", "66");
  const thumbnail = await image.boundingBox();

  await expect(image).toHaveAttribute("width", "324", { timeout: 10_000 });
  const full = await image.boundingBox();

  const frame = await preview
    .locator(".search-detail-cover-frame")
    .boundingBox();
  expect(thumbnail).not.toBeNull();
  expect(full).not.toBeNull();
  expect(frame).not.toBeNull();
  // The frame paints a 1px border and 4px padding on each side: the cover
  // occupies the space left inside in both states.
  const innerWidth = (frame?.width ?? 0) - 10;
  const innerHeight = (frame?.height ?? 0) - 10;
  expect(thumbnail?.width ?? 0).toBeCloseTo(innerWidth, 0);
  expect(thumbnail?.height ?? 0).toBeCloseTo(innerHeight, 0);
  expect(full?.width ?? 0).toBeCloseTo(innerWidth, 0);
  expect(full?.height ?? 0).toBeCloseTo(innerHeight, 0);
  // Containment keeps the cover's ratio; the box fills, the art does not
  // stretch.
  expect(
    await image.evaluate((node) => getComputedStyle(node).objectFit),
  ).toBe("contain");
});

test("the action stays visible while the sheet scrolls to the diagnostics", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 620 });
  await boot(page);
  await openFirst(page);
  // Collapsed mirrors keep the diagnostic block short; scrolling the sheet
  // must not carry the Download action out of view.
  await page.locator(".search-sheet").evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect(page.getByTestId("result-action")).toBeInViewport();
  await expect(page.getByTestId("result-download")).toBeInViewport();
  await expect(page.getByTestId("result-mirrors")).toBeInViewport();
  await page.screenshot({ path: `${EVIDENCE}/scrolled-320.png` });
});

test("a running download replaces the button with its progress", async ({
  page,
}) => {
  await boot(page, { downloadStepMs: 5000 });
  await openFirst(page);
  await page.getByTestId("result-download").click();

  const state = page.getByTestId("result-download-state");
  await expect(state).toContainText(/Queued|Downloading/);
  await expect(page.getByTestId("result-download-cancel")).toBeVisible();
  await expect(page.getByTestId("result-download")).toHaveCount(0);
  await page.locator(".search-sheet").evaluate((element) => {
    element.scrollTop = 0;
  });
  await expect(state).toBeInViewport();
  await page.screenshot({ path: `${EVIDENCE}/downloading-390.png` });
});

test("a failed download shows Retry in the same action area", async ({ page }) => {
  await boot(page, { downloadFail: true, downloadFailCode: "mirror_failed" });
  await openFirst(page);
  await page.getByTestId("result-download").click();

  const state = page.getByTestId("result-download-state");
  await expect(state).toContainText("mirror refused", { timeout: 5000 });
  const retry = page.getByTestId("result-download-retry");
  await expect(retry).toBeVisible();
  await expect(retry).toBeInViewport();
  await expect(page.getByTestId("result-download")).toHaveCount(0);
  await page.locator(".search-sheet").evaluate((element) => {
    element.scrollTop = 0;
  });
  await expect(retry).toBeInViewport();
  await page.screenshot({ path: `${EVIDENCE}/failed-390.png` });
});

test("a row without a cover reads as empty, not broken", async ({ page }) => {
  await boot(page);

  await page.getByTestId("search-result").last().click();
  const preview = page.getByTestId("result-cover-preview");
  await expect(preview).toHaveAttribute("data-state", "none");
  await expect(preview).toContainText("No cover for this edition");
  await expect(preview.locator("img")).toHaveCount(0);
  await expect(page.getByTestId("result-cover-retry")).toHaveCount(0);

  await page.locator(".search-sheet").scrollIntoViewIfNeeded();
  await page.screenshot({ path: `${EVIDENCE}/no-cover-390.png` });
  await page.setViewportSize({ width: 320, height: 720 });
  await expectNoHorizontalScroll(page);
  await page.screenshot({ path: `${EVIDENCE}/no-cover-320.png` });
});

test("the sheet opens on a skeleton while the cover loads", async ({ page }) => {
  await boot(page, { resultCoverMode: "loading" });
  await openFirst(page);

  const preview = page.getByTestId("result-cover-preview");
  await expect(preview).toHaveAttribute("data-state", "loading");
  await expect(preview).toContainText("Looking for a cover…");
  await expect(preview.locator("img")).toHaveCount(0);

  await page.screenshot({ path: `${EVIDENCE}/loading-390.png` });
  await page.setViewportSize({ width: 320, height: 720 });
  await expectNoHorizontalScroll(page);
  await page.screenshot({ path: `${EVIDENCE}/loading-320.png` });
});

test("an unreachable mirror offers a 44px retry, not an error banner", async ({
  page,
}) => {
  await boot(page, { resultCoverMode: "unavailable" });
  await openFirst(page);

  const preview = page.getByTestId("result-cover-preview");
  await expect(preview).toHaveAttribute("data-state", "unavailable");
  await expect(preview).toContainText("Cover unavailable");
  await expect(page.getByTestId("search-error")).toHaveCount(0);

  const retry = page.getByTestId("result-cover-retry");
  await expect(retry).toBeVisible();
  const box = await retry.boundingBox();
  expect(box).not.toBeNull();
  expect(box?.height ?? 0).toBeGreaterThanOrEqual(44);

  await page.screenshot({ path: `${EVIDENCE}/unavailable-390.png` });
});

test("the row and the sheet stay inside 360px without sideways scroll", async ({
  page,
}) => {
  await page.setViewportSize({ width: 360, height: 780 });
  await boot(page);
  await expectNoHorizontalScroll(page);
  await openFirst(page);
  await expectNoHorizontalScroll(page);
});

test("audiobook rows show the provider image, or the plate when there is none", async ({
  page,
}) => {
  const rows = [
    result(0),
    result(1, {
      md5: "ia:ready-player-one",
      title: "Ready Player One",
      extension: "audio",
      media: "file",
      durationSeconds: 8 * 3600,
      sizeBytes: 500_000_000,
      coverUrl: "https://archive.org/services/img/ready-player-one",
      source: "archive.org",
    }),
    result(2, {
      md5: "ipaudio:goldenaudiobooks.com:1947",
      title: "The Whisper Man",
      extension: "mp3",
      media: "set",
      durationSeconds: 9 * 3600,
      sizeBytes: 500_000_000,
      coverUrl: null,
      source: "goldenaudiobooks.com",
    }),
  ];
  await boot(page, { searchResults: rows, searchTotal: rows.length });
  await page.getByTestId("search-advanced-toggle").click();
  await page.getByTestId("search-media").selectOption("audio");
  await page.getByTestId("search-submit").click();

  const covers = page.getByTestId("search-result-cover");
  await expect(covers).toHaveCount(2);
  // The provider's own image is used when the row has one.
  await expect(covers.nth(0)).toHaveAttribute("data-state", "found");
  await expect(covers.nth(0).locator("img")).toHaveCount(1);
  // A row without one falls back to the same plate a book without a cover
  // uses; no broken image is ever shown. The thumbnail is lazy, so bring the
  // second row on screen before waiting for its honest `none`.
  await page.getByTestId("search-result").nth(1).scrollIntoViewIfNeeded();
  await expect(covers.nth(1)).toHaveAttribute("data-state", "none");
  await expect(covers.nth(1).locator("img")).toHaveCount(0);
  await expect(covers.nth(1).locator(".cover-plate")).toBeVisible();
});
