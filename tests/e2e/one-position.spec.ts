import { expect, test, type Page } from "@playwright/test";

import type { Book, Narration } from "../../src/platform";

function book(
  id: number,
  format: Book["format"],
  title: string,
  slotIndex = id - 1,
): Book {
  return {
    id,
    contentHash: `hash-${id}`,
    format,
    title,
    authors: ["Ursula K. Le Guin"],
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: "1974-05-01",
    identifier: null,
    pageCount: null,
    addedAt: 1_700_000_000 + id,
    shelfId: 1,
    slotIndex,
    readingStatus: "unread",
    labels: [],
  };
}

function narration(bookId: number): Narration {
  return {
    bookId,
    shape: "m4b",
    durationMs: 5_400_000,
    missing: false,
    chapters: [
      { title: "Chapter One", startMs: 0, durationMs: 2_700_000 },
      { title: "Chapter Two", startMs: 2_700_000, durationMs: 2_700_000 },
    ],
  };
}

async function boot(
  page: Page,
  books: Book[],
  narrations: Narration[],
  reading?: Record<number, unknown>,
): Promise<void> {
  await page.addInitScript(
    ({ nextBooks, nextNarrations, nextReading }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: nextBooks,
        shelves: [{ id: 1, ordinal: 0, capacity: 12 }],
        narrations: nextNarrations,
        enrichment: { mode: "off" },
      };
      if (nextReading) {
        window.localStorage.setItem(
          "pocketlibrary.mock.reading",
          JSON.stringify(nextReading),
        );
      }
    },
    { nextBooks: books, nextNarrations: narrations, nextReading: reading },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(books.length);
}

async function openFlip(page: Page, title: string): Promise<void> {
  await page.getByRole("button", { name: new RegExp(title) }).first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

async function advance(page: Page, ms: number): Promise<void> {
  await page.evaluate((amount) => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__: { advance: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__.advance(amount);
  }, ms);
}

test("a paired Book offers a filled Continue reading and an outlined Listen", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await boot(
    page,
    [book(1, "epub", "The Dispossessed")],
    [narration(1)],
  );
  await openFlip(page, "The Dispossessed");

  const read = page.getByTestId("detail-read");
  const listen = page.getByTestId("detail-listen");
  await expect(read).toBeVisible();
  await expect(read).toContainText("Read");
  await expect(listen).toBeVisible();
  await expect(listen).toHaveClass(/is-secondary/);
  // One filled primary, one outlined secondary.
  await expect(page.locator(".btn-read:not(.is-secondary)")).toHaveCount(1);

  // Both actions sit above the fold on a 390 x 844 phone.
  const box = await page.getByTestId("detail-actions").boundingBox();
  expect(box).not.toBeNull();
  expect(box!.y + box!.height).toBeLessThan(844);
  await page.screenshot({
    path: "/tmp/opencode/pocketlibrary-flip-390x844.png",
    fullPage: false,
  });
});

test("an audio-only Book still offers Listen as its one action", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");

  await expect(page.getByTestId("detail-listen")).toBeVisible();
  await expect(page.getByTestId("detail-listen")).toContainText("Listen");
  await expect(page.getByTestId("detail-read")).toHaveCount(0);
});

test("listening writes the Book's one Position and the shelf reads it", async ({
  page,
}) => {
  await boot(
    page,
    [book(1, "epub", "The Dispossessed")],
    [narration(1)],
  );
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await advance(page, 30_000);
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-back").click();

  // The spine wears the reading ribbon the service's Position earned.
  const spine = page.locator('[data-testid="spine"][data-status="reading"]');
  await expect(spine).toHaveCount(1);
  await expect(spine.getByTestId("spine-reading-ribbon")).toBeVisible();

  const stored = await page.evaluate(() => {
    const raw = window.localStorage.getItem("pocketlibrary.mock.reading");
    return raw ? (JSON.parse(raw) as Record<string, {
      status: string;
      progress: number;
      locator: string | null;
    }>) : {};
  });
  expect(stored[1]?.status).toBe("reading");
  expect(stored[1]?.progress).toBeGreaterThan(0);
  expect(stored[1]?.locator).toBe("audio:30000");

  // The Flip follows the same row: Continue reading is still the primary.
  await openFlip(page, "The Dispossessed");
  await expect(page.getByTestId("detail-read")).toContainText(
    "Continue reading",
  );
  await expect(page.getByTestId("detail-listen")).toHaveClass(/is-secondary/);

  // A reload is the browser's kill; the stored millisecond still restores.
  await page.reload();
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-elapsed")).toHaveText("0:30");
});

test("one brass frame marks the playing Book, else the last opened one", async ({
  page,
}) => {
  await boot(
    page,
    [book(1, "audio", "The Dispossessed"), book(2, "epub", "The Left Hand")],
    [narration(1)],
    {
      2: {
        status: "reading",
        statusSource: "auto",
        progress: 0.2,
        locator: null,
        lastOpenedAt: 1_700_000_000,
      },
    },
  );

  // No player yet: the last opened reading_state row is current.
  await expect(page.getByTestId("spine-current")).toHaveCount(1);
  const current = page.locator(
    '[data-testid="spine"][aria-current="page"]',
  );
  await expect(current).toHaveCount(1);
  await expect(current).toHaveAttribute("data-book-id", "2");

  // The player wins, and there is still exactly one frame.
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-back").click();

  await expect(page.getByTestId("spine-current")).toHaveCount(1);
  await expect(
    page.locator('[data-testid="spine"][data-book-id="1"]'),
  ).toHaveAttribute("aria-current", "page");
  await expect(
    page.locator('[data-testid="spine"][data-book-id="2"]'),
  ).not.toHaveAttribute("aria-current", "page");
});
