/**
 * The filter and sort bar over the merged search page. It narrows the page
 * that already arrived: the source strip counts the page's own rows, the
 * format radios split books from narrations, and sorting is stable with
 * missing years, sizes and seeder counts last.
 */
import { expect, test } from "@playwright/test";

import type { LibgenResult } from "../../src/platform";

type Seeded = LibgenResult & { seeders?: number | null };

function row(title: string, overrides: Partial<LibgenResult> = {}): Seeded {
  return {
    md5: `md5:${title.toLowerCase().replace(/\s+/g, "-")}`,
    title,
    authors: ["Ada Author"],
    publisher: "Brass & Co.",
    year: 2010,
    language: "English",
    pages: 200,
    sizeText: "1 MB",
    sizeBytes: 1_000_000,
    extension: "epub",
    fileId: null,
    coverUrl: null,
    source: "libgen.li",
    mirrors: [],
    media: "book",
    ...overrides,
  };
}

/** Two reading files, one Archive narration, one torrent and one MOTW book. */
function shelfRows(seeders?: number): Seeded[] {
  const torrent = row("Shelf Torrent Delta", {
    md5: "torrent:delta",
    source: "audiobookbay.lu",
    media: "torrent",
    extension: "m4b",
    year: null,
    sizeText: "1.1 GB",
    sizeBytes: 1_100_000_000,
    infohash: "0123456789abcdef0123456789abcdef01234567",
  });
  if (seeders !== undefined) torrent.seeders = seeders;
  return [
    row("Shelf Book Alpha", {
      md5: "md5:alpha",
      year: 2010,
      sizeBytes: 1_000_000,
      sizeText: "1 MB",
    }),
    row("Shelf Book Beta", {
      md5: "md5:beta",
      source: "libgen.bz",
      extension: "pdf",
      year: 2020,
      sizeBytes: 5_000_000,
      sizeText: "5 MB",
    }),
    row("Shelf Audio Gamma", {
      md5: "ia:gamma",
      source: "archive.org",
      media: "file",
      extension: "audio",
      year: 2015,
      sizeText: "900 MB",
      sizeBytes: 900_000_000,
      durationSeconds: 8 * 3600,
    }),
    torrent,
    row("Shelf Motw Epsilon", {
      md5: "motw:epsilon:epub",
      source: "library.memoryoftheworld.org",
      year: null,
      sizeBytes: 3_000_000,
      sizeText: "3 MB",
    }),
  ];
}

async function boot(
  page: import("@playwright/test").Page,
  rows: Seeded[],
) {
  await page.addInitScript(
    (config) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [],
        includeMotw: false,
        searchResults: config.rows,
        searchTotal: config.rows.length,
      };
    },
    { rows },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Search" })
    .click();
  await expect(page.getByTestId("search-view")).toBeVisible();
}

/** Search every supplied row: the media switch is what admits audio rows. */
async function searchAll(page: import("@playwright/test").Page) {
  await page.getByTestId("search-title").fill("Shelf");
  await page.getByTestId("search-advanced-toggle").click();
  await page.getByTestId("search-media").selectOption("both");
  await page.getByTestId("search-submit").click();
  await expect(page.getByTestId("search-result")).toHaveCount(5);
}

async function titles(page: import("@playwright/test").Page) {
  return page.locator(".search-result-title").allTextContents();
}

test("the source strip counts the page and filters it without a new search", async ({
  page,
}) => {
  await boot(page, shelfRows());
  await searchAll(page);

  await expect(page.getByTestId("search-filters")).toBeVisible();
  await expect(page.getByTestId("search-showing")).toHaveText(
    "Showing 5 of 5 results on this page",
  );
  // Labels come from the page's reports where there is one, and from the
  // provider (or host) otherwise.
  await expect(
    page.getByTestId("search-filter-source-libgen").locator(".."),
  ).toContainText("Libgen");
  await expect(
    page.getByTestId("search-filter-source-libgen").locator(".."),
  ).toContainText("2");
  await expect(
    page.getByTestId("search-filter-source-archive").locator(".."),
  ).toContainText("Internet Archive");
  await expect(
    page.getByTestId("search-filter-source-audiobookbay").locator(".."),
  ).toContainText("AudiobookBay");
  await expect(
    page.getByTestId("search-filter-source-motw").locator(".."),
  ).toContainText("Memory of the World");

  await page.getByTestId("search-filter-source-libgen").check();
  await expect(page.getByTestId("search-result")).toHaveCount(2);
  await expect(page.getByTestId("search-showing")).toHaveText(
    "Showing 2 of 5 results on this page",
  );
  await expect(
    page.getByTestId("search-clear-result-filters"),
  ).toBeVisible();

  await page.getByTestId("search-clear-result-filters").click();
  await expect(page.getByTestId("search-result")).toHaveCount(5);
  await expect(
    page.getByTestId("search-clear-result-filters"),
  ).toHaveCount(0);
});

test("format radios split books from narrations and the empty state names the filters", async ({
  page,
}) => {
  await boot(page, shelfRows());
  await searchAll(page);

  const audiobooks = page.getByRole("radio", {
    name: "Audiobooks",
    exact: true,
  });
  await audiobooks.focus();
  await page.keyboard.press(" ");
  await expect(audiobooks).toBeChecked();
  await expect(page.getByTestId("search-result")).toHaveCount(2);
  await expect(page.getByTestId("search-result").first()).toContainText("AUDIO");

  await page.getByRole("radio", { name: "Books", exact: true }).check();
  await expect(page.getByTestId("search-result")).toHaveCount(3);

  // A source with no books plus the Books format hides every row: say so,
  // naming the filters, instead of claiming the search found nothing.
  await page.getByTestId("search-filter-source-audiobookbay").check();
  await expect(page.getByTestId("search-result")).toHaveCount(0);
  await expect(page.getByTestId("search-empty")).toHaveCount(0);
  const empty = page.getByTestId("search-filtered-empty");
  await expect(empty).toBeVisible();
  await expect(empty).toContainText("Books");
  await expect(empty).toContainText("AudiobookBay");
  await expect(empty).toContainText("5 results arrived on this page");

  await page.getByTestId("search-filtered-clear").click();
  await expect(page.getByTestId("search-result")).toHaveCount(5);
  await expect(
    page.getByRole("radio", { name: "All", exact: true }),
  ).toBeChecked();
});

test("sort by title, year, size and seeders with missing fields last", async ({
  page,
}) => {
  await boot(page, shelfRows(12));
  await searchAll(page);

  const sort = page.getByTestId("search-sort");
  await expect(sort.locator("option")).toHaveText([
    "Relevance",
    "Title, A–Z",
    "Year, newest first",
    "Size, smallest first",
    "Seeders, most first",
  ]);

  await sort.selectOption("title");
  expect(await titles(page)).toEqual([
    "Shelf Audio Gamma",
    "Shelf Book Alpha",
    "Shelf Book Beta",
    "Shelf Motw Epsilon",
    "Shelf Torrent Delta",
  ]);

  // 2020, 2015, 2010, then the two unknown years in relevance order.
  await sort.selectOption("year");
  expect(await titles(page)).toEqual([
    "Shelf Book Beta",
    "Shelf Audio Gamma",
    "Shelf Book Alpha",
    "Shelf Torrent Delta",
    "Shelf Motw Epsilon",
  ]);

  await sort.selectOption("size");
  expect(await titles(page)).toEqual([
    "Shelf Book Alpha",
    "Shelf Motw Epsilon",
    "Shelf Book Beta",
    "Shelf Audio Gamma",
    "Shelf Torrent Delta",
  ]);

  // Only the torrent carries a count; the rest trail in relevance order.
  await sort.selectOption("seeders");
  expect(await titles(page)).toEqual([
    "Shelf Torrent Delta",
    "Shelf Book Alpha",
    "Shelf Book Beta",
    "Shelf Audio Gamma",
    "Shelf Motw Epsilon",
  ]);
});

test("Seeders is not offered when no row carries a count", async ({ page }) => {
  await boot(page, shelfRows());
  await searchAll(page);

  const options = page.getByTestId("search-sort").locator("option");
  await expect(options).toHaveCount(4);
  await expect(page.getByTestId("search-sort")).not.toContainText("Seeders");
});

test("the sort survives a new query and a source that vanished stops filtering", async ({
  page,
}) => {
  await boot(page, shelfRows());
  await searchAll(page);

  await page.getByTestId("search-sort").selectOption("title");
  await page.getByTestId("search-filter-source-audiobookbay").check();
  await expect(page.getByTestId("search-result")).toHaveCount(1);
  await expect(page.getByTestId("search-result").first()).toContainText(
    "Shelf Torrent Delta",
  );

  // A new query has no AudiobookBay row; the stale selection is ignored
  // rather than hiding the honest answer, and the chosen sort is kept. The
  // supplied-catalogue mock answers with whatever it is handed, so swap the
  // catalogue the way a real second search would return a narrower page.
  const alphaOnly = shelfRows().filter((entry) => entry.md5 === "md5:alpha");
  await page.evaluate((rows) => {
    const mock = (
      window as unknown as {
        __POCKETLIBRARY_MOCK__?: {
          searchResults?: unknown;
          searchTotal?: number;
        };
      }
    ).__POCKETLIBRARY_MOCK__;
    if (mock) {
      mock.searchResults = rows;
      mock.searchTotal = rows.length;
    }
  }, alphaOnly);
  await page.getByTestId("search-title").fill("Alpha");
  await page.getByTestId("search-submit").click();
  await expect(page.getByTestId("search-result")).toHaveCount(1);
  await expect(page.getByTestId("search-result").first()).toContainText(
    "Shelf Book Alpha",
  );
  await expect(page.getByTestId("search-showing")).toHaveText(
    "Showing 1 of 1 results on this page",
  );
  await expect(page.getByTestId("search-sort")).toHaveValue("title");
  await expect(page.getByTestId("search-filtered-empty")).toHaveCount(0);
});

test("the filter bar fits 390 and 320 without horizontal overflow", async ({
  page,
}) => {
  await boot(page, shelfRows());
  await searchAll(page);

  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await expect(page.getByTestId("search-filters")).toBeVisible();
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    );
    expect(overflow).toBeLessThanOrEqual(1);

    for (const testId of [
      "search-filters",
      "search-filter-format-all",
      "search-filter-format-books",
      "search-filter-format-audiobooks",
      "search-sort",
      "search-filter-source-libgen",
    ]) {
      const box = await page.getByTestId(testId).boundingBox();
      expect(box, testId).not.toBeNull();
      expect(box?.x ?? -1, testId).toBeGreaterThanOrEqual(0);
      expect((box?.x ?? 0) + (box?.width ?? 0), testId).toBeLessThanOrEqual(
        width + 1,
      );
    }
  }
});
