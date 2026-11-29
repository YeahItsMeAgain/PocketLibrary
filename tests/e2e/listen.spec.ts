import { expect, test, type Page } from "@playwright/test";

import type { Book, Narration } from "../../src/platform";

function book(
  id: number,
  format: Book["format"],
  title: string,
  shelfId = 1,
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
    shelfId,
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
        shelves: [{ id: 1, ordinal: 0, capacity: 12 }],
        narrations: nextNarrations,
        enrichment: { mode: "off" },
      };
    },
    { nextBooks: books, nextNarrations: narrations },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(books.length);
}

async function openFlip(page: Page, title: string): Promise<void> {
  await page.getByRole("button", { name: new RegExp(title) }).first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

async function advance(
  page: Page,
  ms: number,
  silent = false,
): Promise<void> {
  await page.evaluate(
    ({ amount, quiet }) => {
      (
        window as unknown as {
          __POCKETLIBRARY_PLAYBACK__: {
            advance: (ms: number, silent?: boolean) => unknown;
          };
        }
      ).__POCKETLIBRARY_PLAYBACK__.advance(amount, quiet);
    },
    { amount: ms, quiet: silent },
  );
}

async function finish(page: Page): Promise<void> {
  await page.evaluate(() => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__: { finish: () => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__.finish();
  });
}

async function scrubTo(page: Page, positionMs: number): Promise<void> {
  await page.getByTestId("listen-scrubber").evaluate((element, value) => {
    const input = element as HTMLInputElement;
    // React's value tracker ignores a plain `input.value = ...`; go through
    // the prototype setter so the input event is seen as a real change.
    const setter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )?.set;
    setter?.call(input, String(value));
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }, positionMs);
}

test("Listen opens the room with jacket, title, authors and a scrubber", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();

  const room = page.getByTestId("listen-view");
  await expect(room).toBeVisible();
  await expect(page.getByTestId("listen-title")).toHaveText("The Dispossessed");
  await expect(page.getByTestId("listen-authors")).toContainText(
    "Ursula K. Le Guin",
  );
  await expect(page.getByTestId("listen-art")).toBeVisible();
  await expect(page.getByTestId("listen-chapter")).toHaveText("Chapter One");
  await expect(page.getByTestId("listen-elapsed")).toHaveText("0:00");
  await expect(page.getByTestId("listen-remaining")).toHaveText("-1:30:00");
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");

  // The mini-bar never sits inside the room.
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);

  await advance(page, 30_000);
  await expect(page.getByTestId("listen-elapsed")).toHaveText("0:30");
  await expect(page.getByTestId("listen-remaining")).toHaveText("-1:29:30");

  await page.getByTestId("listen-toggle").click();
  await expect(page.getByTestId("listen-status")).toHaveText("Paused");
  await page.getByTestId("listen-toggle").click();
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");

  await page.getByTestId("listen-back").click();
  await expect(room).toHaveCount(0);
  await expect(page.getByTestId("mini-bar")).toBeVisible();
  await expect(page.getByTestId("mini-bar-title")).toHaveText(
    "The Dispossessed",
  );
  await expect(page.getByTestId("mini-bar-chapter")).toHaveText("Chapter One");
  await expect(page.getByTestId("mini-bar-time")).toHaveText("0:30");
});

test("the mini-bar follows play and pause from the shelf", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();

  const bar = page.getByTestId("mini-bar");
  await expect(bar).toBeVisible();
  await expect(page.getByTestId("mini-toggle")).toHaveAttribute(
    "aria-label",
    "Pause",
  );

  await page.getByTestId("mini-toggle").click();
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Paused");
  await expect(page.getByTestId("mini-toggle")).toHaveAttribute(
    "aria-label",
    "Play",
  );

  await page.getByTestId("mini-toggle").click();
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Playing");

  // The bar opens the same room the Flip does, and steps out of it.
  await page.getByTestId("mini-bar-open").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("mini-bar")).toBeVisible();
});

test("a seek survives the kill and the room resumes there", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await scrubTo(page, 420_000);
  await expect(page.getByTestId("listen-elapsed")).toHaveText("7:00");

  // Reload is the browser's kill: the service is gone, its Position is not.
  await page.reload();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("mini-bar")).toBeVisible();
  await expect(page.getByTestId("mini-bar-time")).toHaveText("7:00");
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Paused");

  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await expect(page.getByTestId("listen-elapsed")).toHaveText("7:00");
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");
});

test("the end marks the Book finished and wears the gold ribbon", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await finish(page);
  await expect(page.getByTestId("listen-status")).toHaveText("Finished");
  await expect(page.getByTestId("listen-elapsed")).toHaveText("1:30:00");
  await expect(page.getByTestId("listen-remaining")).toHaveText("-0:00");
  await expect(page.getByTestId("listen-toggle")).toHaveAttribute(
    "aria-label",
    "Play again",
  );

  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("mini-bar-status")).toContainText("Finished");
  await page.getByTestId("detail-back").click();
  await expect(page.getByTestId("spine-gold-ribbon")).toHaveCount(1);

  // The finish is a Position like any other: it survives the reopen. Let the
  // layer guard's sentinel pop settle first; a reload during it is aborted.
  await page.waitForTimeout(150);
  await page.reload();
  await expect(page.getByTestId("spine-gold-ribbon")).toHaveCount(1);
});

test("each Book keeps its own Position; the last mover is remembered", async ({
  page,
}) => {
  await boot(
    page,
    [book(1, "audio", "The Dispossessed"), book(2, "audio", "The Left Hand")],
    [narration(1), narration(2)],
  );

  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await advance(page, 60_000);
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-back").click();

  await openFlip(page, "The Left Hand");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-elapsed")).toHaveText("0:00");
  await advance(page, 30_000);
  await expect(page.getByTestId("listen-elapsed")).toHaveText("0:30");
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-back").click();

  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-elapsed")).toHaveText("1:00");
});

test("the reader keeps its text clear of the mini-bar", async ({ page }) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-read").click();

  await expect(page.getByTestId("reader")).toBeVisible();
  const bar = page.getByTestId("mini-bar");
  await expect(bar).toBeVisible();

  const stage = await page.getByTestId("reader-stage").boundingBox();
  const barBox = await bar.boundingBox();
  expect(stage).not.toBeNull();
  expect(barBox).not.toBeNull();
  expect(stage!.y + stage!.height).toBeLessThanOrEqual(barBox!.y + 1);

  // The bar is still the transport over the text.
  await page.getByTestId("mini-toggle").click();
  await expect(page.getByTestId("mini-bar-status")).toHaveText("Paused");
});

test("a suspended page catches up with the service on return", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await advance(page, 10_000);
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("mini-bar-time")).toHaveText("0:10");

  // The service kept playing while the WebView was suspended; no event
  // reached the page. Returning asks the service rather than the last event.
  await advance(page, 20_000, true);
  await expect(page.getByTestId("mini-bar-time")).toHaveText("0:10");
  await page.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect(page.getByTestId("mini-bar-time")).toHaveText("0:30");
});
