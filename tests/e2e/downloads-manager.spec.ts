import { expect, test, type Page } from "@playwright/test";

import type { Book, Download } from "../../src/platform";

const TORRENT_KEY = "torrent:0123456789abcdef0123456789abcdef01234567";

function mockBook(id: number, title: string): Book {
  return {
    id,
    contentHash: `downloads-manager-${id}`,
    format: "epub",
    title,
    authors: ["Ada Lovelace"],
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: "1843",
    identifier: null,
    pageCount: null,
    addedAt: 1,
    shelfId: 1,
    slotIndex: 0,
    readingStatus: "unread",
    labels: [],
  };
}

function download(overrides: Partial<Download> = {}): Download {
  return {
    id: 1,
    md5: "libgen:quiet-book",
    title: "The Quiet Book",
    authors: ["Ada Lovelace"],
    year: 1843,
    format: "epub",
    source: "libgen",
    mirrorUrls: ["https://example.test/book.epub"],
    state: "running",
    mirror: "example.test",
    phase: "downloading",
    bytes: 1_000_000,
    totalBytes: 2_000_000,
    partNumber: null,
    partCount: null,
    error: null,
    errorCode: null,
    bookId: null,
    filename: null,
    createdAt: 100,
    finishedAt: null,
    ...overrides,
  };
}

/** A stable running torrent, a queued web row, a failure and a landed book. */
function seededDownloads(): Download[] {
  return [
    download({
      id: 10,
      md5: TORRENT_KEY,
      title: "Ready Player One",
      format: "audio",
      source: "torrent",
      state: "running",
      phase: "downloading",
      bytes: 550_000_000,
      totalBytes: 1_100_000_000,
      createdAt: 400,
    }),
    download({
      id: 11,
      md5: "libgen:the-whisper-man",
      title: "The Whisper Man",
      state: "queued",
      phase: "queued",
      bytes: 0,
      totalBytes: null,
      createdAt: 300,
    }),
    download({
      id: 12,
      md5: "libgen:failed-book",
      title: "A Failed Errand",
      state: "failed",
      phase: null,
      error: "The download mirror refused or timed out. Try again.",
      errorCode: "mirror_failed",
      createdAt: 200,
      finishedAt: 201,
    }),
    download({
      id: 13,
      md5: "libgen:landed-book",
      title: "The Difference Engine",
      state: "completed",
      phase: null,
      bytes: 4_000_000,
      totalBytes: 4_000_000,
      bookId: 1,
      filename: "Ada Lovelace - The Difference Engine (1843).epub",
      createdAt: 100,
      finishedAt: 101,
    }),
  ];
}

const MOCK_CONFIG = {
  state: "ready",
  folderName: "PocketLibrary",
  books: [mockBook(1, "The Difference Engine")],
  shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
  downloads: seededDownloads(),
  downloadStepMs: 600,
  downloadPhaseMs: 600,
};

async function boot(
  page: Page,
  config: Record<string, unknown> = MOCK_CONFIG,
  width = 390,
) {
  await page.setViewportSize({ width, height: 844 });
  await page.addInitScript((mock) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = mock;
  }, config);
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
}

function drawer(page: Page) {
  return page.getByRole("dialog", { name: "Navigation" });
}

async function openManager(page: Page) {
  await page.getByRole("button", { name: "Open navigation" }).click();
  await expect(drawer(page)).toBeVisible();
  await drawer(page)
    .getByRole("button", { name: /^Downloads/ })
    .click();
  await expect(drawer(page)).toBeHidden();
  await expect(page.getByTestId("downloads-view")).toBeVisible();
}

function row(page: Page, key: string) {
  return page.locator(`[data-testid="downloads-row"][data-key="${key}"]`);
}

test("the shelf shows a delivery chip and the drawer counts active rows", async ({
  page,
}) => {
  await boot(page);

  const chip = page.getByTestId("downloads-chip");
  await expect(chip).toBeVisible();
  await expect(chip).toContainText("Delivery");
  await expect(chip).toContainText(/downloading|queued/);

  await page.getByRole("button", { name: "Open navigation" }).click();
  await expect(page.getByTestId("downloads-nav-badge")).toHaveText("2");
  await expect(
    drawer(page).getByRole("button", { name: /^Downloads/ }),
  ).toHaveAttribute("aria-label", "Downloads, 2 active");
});

test("the manager lists every state and names a torrent as a torrent", async ({
  page,
}) => {
  await boot(page);
  await openManager(page);

  await expect(page.getByTestId("downloads-row")).toHaveCount(4);
  await expect(page.getByTestId("downloads-summary")).toContainText(
    /downloading|queued/,
  );

  const torrent = row(page, TORRENT_KEY);
  await expect(torrent).toHaveAttribute("data-source", "torrent");
  await expect(torrent).toContainText("Ready Player One");
  await expect(torrent.getByTestId("download-format")).toHaveText("Audiobook");
  await expect(torrent.getByTestId("download-source")).toHaveText("Torrent");
  await expect(torrent.getByTestId("download-source")).toHaveClass(/is-torrent/);

  const bar = torrent.getByRole("progressbar");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("aria-valuenow", "50");
  await expect(torrent.getByTestId("downloads-meta")).toContainText(
    /of .+ · 50%/,
  );

  const failed = row(page, "libgen:failed-book");
  await expect(failed.getByTestId("downloads-state")).toHaveText("Failed");
  await expect(failed).toContainText("mirror refused or timed out");
  await expect(failed.getByTestId("downloads-retry")).toBeVisible();

  const landed = row(page, "libgen:landed-book");
  await expect(landed.getByTestId("downloads-state")).toHaveText("Landed");
  await expect(landed.getByTestId("downloads-meta")).toContainText(
    "The Difference Engine (1843).epub",
  );
  await expect(landed.getByRole("progressbar")).toHaveAttribute(
    "aria-valuenow",
    "100",
  );
});

test("a queued row grows a rate, can be cancelled, and retried", async ({
  page,
}) => {
  await boot(page);
  await openManager(page);

  const queued = row(page, "libgen:the-whisper-man");
  await expect(queued.getByTestId("downloads-meta")).toHaveText(/\/s/, {
    timeout: 10_000,
  });
  await expect(queued.getByRole("progressbar")).toHaveAttribute(
    "aria-valuenow",
    /^(?:[1-9]|[1-9][0-9])$/,
  );

  await queued.getByTestId("downloads-cancel").click();
  await expect(queued.getByTestId("downloads-state")).toHaveText("Cancelled");
  await expect(queued.getByTestId("downloads-retry")).toBeVisible();

  await queued.getByTestId("downloads-retry").click();
  await expect(queued.getByTestId("downloads-state")).toHaveText(
    /Queued|Downloading/,
    { timeout: 5000 },
  );
});

test("a landed row reaches the book on the shelf", async ({ page }) => {
  await boot(page);
  await openManager(page);

  await row(page, "libgen:landed-book")
    .getByTestId("downloads-show-book")
    .click();
  await expect(page.getByTestId("downloads-view")).toHaveCount(0);
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.locator('[data-book-id="1"]')).toBeVisible();
});

test("the empty state explains a download and points at the catalogues", async ({
  page,
}) => {
  await boot(page, {
    ...MOCK_CONFIG,
    downloads: [],
  });
  await openManager(page);

  const empty = page.getByTestId("downloads-empty");
  await expect(empty).toBeVisible();
  await expect(empty).toContainText(
    "A download is a book or narration on its way",
  );
  await empty.getByRole("button", { name: "Search the catalogues" }).click();
  await expect(page.getByTestId("search-view")).toBeVisible();
});

for (const width of [320, 390] as const) {
  test(`the manager fits a ${width}px shelf without sideways scroll`, async ({
    page,
  }) => {
    await boot(page, MOCK_CONFIG, width);
    await page.getByRole("button", { name: "Open navigation" }).click();
    await expect(drawer(page)).toBeVisible();
    const drawerOverflow = await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    );
    expect(drawerOverflow).toBeLessThanOrEqual(1);
    await drawer(page)
      .getByRole("button", { name: /^Downloads/ })
      .click();
    await expect(page.getByTestId("downloads-view")).toBeVisible();

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    );
    expect(overflow).toBeLessThanOrEqual(1);
    await expect(page.getByTestId("downloads-row")).toHaveCount(4);
  });
}
