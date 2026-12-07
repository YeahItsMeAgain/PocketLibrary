/**
 * The ambient player on a Book with a narration.
 *
 * Reading is one half of the Book, so opening a narrated Book in the reader
 * opens its transport even before anything plays: one tap resumes from that
 * Book's own listening position. Putting it away is a decision, and a decision
 * has to outlive the app: the bar stays away for that Book across a relaunch and
 * the Book keeps no reading ribbon.
 */
import { expect, test, type Page } from "@playwright/test";

import type { Book, Narration } from "../../src/platform";

function book(
  id: number,
  format: Book["format"],
  title: string,
  readingStatus: Book["readingStatus"] = "unread",
): Book {
  return {
    id,
    contentHash: `hash-${id}`,
    format,
    title,
    authors: ["Ursula K. Le Guin"],
    series: null,
    language: "en",
    description: null,
    publisher: null,
    publishedDate: "1974-05-01",
    identifier: null,
    pageCount: null,
    addedAt: 1_700_000_000 + id,
    shelfId: 1,
    slotIndex: id - 1,
    readingStatus,
    labels: [],
  };
}

function narration(bookId: number): Narration {
  return {
    bookId,
    shape: "m4b",
    durationMs: 5_400_000,
    missing: false,
    missingFiles: [],
    chapters: [
      { title: "Chapter One", startMs: 0, durationMs: 1_800_000 },
      { title: "Chapter Two", startMs: 1_800_000, durationMs: 1_800_000 },
      { title: "Chapter Three", startMs: 3_600_000, durationMs: 1_800_000 },
    ],
  };
}

async function boot(
  page: Page,
  books: Book[],
  narrations: Narration[],
): Promise<void> {
  await page.addInitScript(
    ({ nextBooks, nextNarrations }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: nextBooks,
        shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
        narrations: nextNarrations,
        bookFiles: Object.fromEntries(
          nextBooks
            .filter((entry) => entry.format === "epub")
            .map((entry) => [entry.id, "/test-assets/sample.epub"]),
        ),
        enrichment: { mode: "off" },
      };
    },
    { nextBooks: books, nextNarrations: narrations },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(books.length);
}

/** Open one Book's reader from the shelf, through its Flip. */
async function read(page: Page, index = 0) {
  await page.getByTestId("spine").nth(index).click();
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 15_000,
  });
}

async function closeReader(page: Page) {
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("reader")).toHaveCount(0);
}

test("reading a narrated Book opens its transport, and a tap starts it", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)]);
  await read(page);

  const bar = page.getByTestId("mini-bar");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("data-mode", "ready");
  await expect(page.getByTestId("mini-bar-title")).toHaveText(
    "The Dispossessed",
  );
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Not playing");
  // A waiting transport has nothing to skip yet.
  await expect(page.getByTestId("mini-back30")).toHaveCount(0);

  await page.getByTestId("mini-toggle").click();
  await expect(bar).toHaveAttribute("data-mode", "service");
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Playing");
  await expect(page.getByTestId("mini-back30")).toBeVisible();
});

test("a Book without a narration keeps the reader to itself", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Quiet Book")], []);
  await read(page);
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);
});

test("putting the player away is remembered, and clears the reading mark", async ({
  page,
}) => {
  // The gold ribbon is the status this Book carried into the reader.
  await boot(
    page,
    [book(1, "epub", "The Dispossessed", "finished")],
    [narration(1)],
  );
  await expect(page.getByTestId("spine-gold-ribbon")).toHaveCount(1);

  await read(page);
  await page.getByTestId("mini-toggle").click();
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Playing");

  await page.getByTestId("mini-bar-dismiss").click();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);
  await closeReader(page);

  // The Book is no longer marked: the ribbon went with the player, and so did
  // the brass frame that says "this is what is playing".
  await expect(page.getByTestId("spine-gold-ribbon")).toHaveCount(0);
  await expect(page.getByTestId("spine-reading-ribbon")).toHaveCount(0);
  await expect(page.getByTestId("spine-current")).toHaveCount(0);

  // Reopening the app does not undo the decision.
  await page.reload();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await read(page);
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);
});

test("another narrated Book still opens its own bar", async ({ page }) => {
  await boot(
    page,
    [
      book(1, "epub", "The Dispossessed"),
      book(2, "epub", "The Left Hand of Darkness"),
    ],
    [narration(1), narration(2)],
  );
  await read(page, 0);
  await page.getByTestId("mini-bar-dismiss").click();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);
  await closeReader(page);

  await read(page, 1);
  await expect(page.getByTestId("mini-bar")).toBeVisible();
  await expect(page.getByTestId("mini-bar-title")).toHaveText(
    "The Left Hand of Darkness",
  );
});

test("a playing Book keeps the bar over another Book's reader", async ({
  page,
}) => {
  await boot(
    page,
    [
      book(1, "epub", "The Dispossessed"),
      book(2, "epub", "The Left Hand of Darkness"),
    ],
    [narration(1), narration(2)],
  );
  // Start listening to the first Book from its Flip, then read the second.
  await page.getByTestId("spine").first().click();
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  // The room starts the clock itself; closing it before the Book loads would
  // leave nothing playing, which is the case the next test covers instead.
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("listen-view")).toHaveCount(0);
  await page.getByTestId("detail-back").click();

  await read(page, 1);
  await expect(page.getByTestId("mini-bar-title")).toHaveText(
    "The Dispossessed",
  );
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Playing");
});
