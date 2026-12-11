import { expect, test, type Page } from "@playwright/test";

import {
  mockAlignmentArtifact,
  type Book,
  type MockAlignConfig,
  type Narration,
} from "../../src/platform";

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
    missingFiles: [],
    chapters: [
      { title: "Chapter One", startMs: 0, durationMs: 1_800_000 },
      { title: "Chapter Two", startMs: 1_800_000, durationMs: 1_800_000 },
      { title: "Chapter Three", startMs: 3_600_000, durationMs: 1_800_000 },
    ],
  };
}

function narrated(bookId: number, titles: string[]): Narration {
  const span = 1_800_000;
  return {
    ...narration(bookId),
    durationMs: span * titles.length,
    chapters: titles.map((title, index) => ({
      title,
      startMs: index * span,
      durationMs: span,
    })),
  };
}

async function boot(
  page: Page,
  books: Book[],
  narrations: Narration[],
  align?: MockAlignConfig,
): Promise<void> {
  await page.addInitScript(
    ({ nextBooks, nextNarrations, nextAlign }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: nextBooks,
        shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
        narrations: nextNarrations,
        align: nextAlign,
        enrichment: { mode: "off" },
      };
    },
    { nextBooks: books, nextNarrations: narrations, nextAlign: align },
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

test("Listen opens the room with cover, title, authors and a scrubber", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();

  const room = page.getByTestId("listen-view");
  await expect(room).toBeVisible();
  // The room is a shell destination, so it keeps the app's normal frame.
  await expect(room.locator(".v4-mast")).toBeVisible();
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

test("the bar steps aside for another book's Flip", async ({ page }) => {
  await boot(
    page,
    [book(1, "audio", "The Dispossessed"), book(2, "epub", "The Left Hand")],
    [narration(1)],
  );
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("mini-bar")).toBeVisible();

  // Another book's page: the Dune-style bar has no business on top of it.
  await page.getByTestId("detail-back").click();
  await openFlip(page, "The Left Hand");
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);
  await page.getByTestId("detail-back").click();
  await expect(page.getByTestId("mini-bar")).toBeVisible();

  // Its own page keeps it: the transport is about the book in front.
  await openFlip(page, "The Dispossessed");
  await expect(page.getByTestId("mini-bar")).toBeVisible();
});

test("the mini-bar can be put away and comes back on the next play", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("mini-bar")).toBeVisible();

  // It otherwise followed every surface, with no way out.
  await page.getByTestId("mini-bar-dismiss").click();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);

  // Every surface stays clean after it steps aside.
  await page.getByTestId("detail-back").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("mini-bar")).toHaveCount(0);

  // A fresh play is a fresh request for it.
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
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

test("chapters are listed with durations and a tap jumps without changing play state", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await expect(page.getByTestId("listen-chapter-item-0")).toContainText(
    "Chapter One",
  );
  await expect(page.getByTestId("listen-chapter-item-0")).toContainText(
    "30:00",
  );
  await expect(page.getByTestId("listen-chapter-item-2")).toContainText(
    "Chapter Three",
  );
  await expect(page.getByTestId("listen-tick")).toHaveCount(3);

  // A paused room stays paused when a chapter is chosen.
  await page.getByTestId("listen-toggle").click();
  await expect(page.getByTestId("listen-status")).toHaveText("Paused");
  await page.getByTestId("listen-chapter-item-1").click();
  await expect(page.getByTestId("listen-elapsed")).toHaveText("30:00");
  await expect(page.getByTestId("listen-status")).toHaveText("Paused");
  await expect(page.getByTestId("listen-chapter")).toHaveText("Chapter Two");
  await expect(page.getByTestId("listen-chapter-item-1")).toHaveAttribute(
    "aria-current",
    "true",
  );

  // And a playing room keeps playing.
  await page.getByTestId("listen-toggle").click();
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");
  await page.getByTestId("listen-chapter-item-2").click();
  await expect(page.getByTestId("listen-elapsed")).toHaveText("1:00:00");
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");
});

test("speed changes while playing and survives the kill", async ({ page }) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");

  // The row carries the current value; its choices open in place.
  await expect(page.getByTestId("listen-speed-value")).toHaveText("1×");
  await page.getByTestId("listen-speed").click();
  await page.getByTestId("listen-speed-1.25").click();
  await expect(page.getByTestId("listen-speed-1.25")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.getByTestId("listen-speed-value")).toHaveText("1.25×");

  // One real minute at 1.25× is 1.25 minutes of narration.
  await advance(page, 60_000);
  await expect(page.getByTestId("listen-elapsed")).toHaveText("1:15");

  await page.reload();
  await expect(page.getByTestId("mini-bar-time")).toHaveText("1:15");
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await page.getByTestId("listen-speed").click();
  await expect(page.getByTestId("listen-speed-1.25")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

test("the sleep timer persists and fires with the page suspended", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await page.getByTestId("listen-sleep").click();
  await page.getByTestId("listen-sleep-30").click();
  await expect(page.getByTestId("listen-sleep-30")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.getByTestId("listen-sleep-value")).toContainText("30m");
  await expect(page.getByTestId("listen-sleep-remaining")).toHaveText("30:00");

  // The choice is durable: a reload reopens with the service's countdown.
  await page.reload();
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await page.getByTestId("listen-sleep").click();
  await expect(page.getByTestId("listen-sleep-30")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.getByTestId("listen-sleep-remaining")).toHaveText("30:00");

  // The service keeps playing while the page is suspended; when the timer
  // expires it pauses and stores the position. The page learns on return.
  await advance(page, 29 * 60_000, true);
  await advance(page, 60_000, true);
  await page.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });

  await expect(page.getByTestId("listen-status")).toHaveText("Paused");
  await expect(page.getByTestId("listen-sleep-off")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.getByTestId("listen-sleep-remaining")).toHaveCount(0);
});

test("the mini-bar skips thirty seconds both ways", async ({ page }) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await advance(page, 60_000);
  await page.getByTestId("listen-back").click();

  await expect(page.getByTestId("mini-bar-time")).toHaveText("1:00");
  await page.getByTestId("mini-back30").click();
  await expect(page.getByTestId("mini-bar-time")).toHaveText("0:30");
  await page.getByTestId("mini-forward30").click();
  await expect(page.getByTestId("mini-bar-time")).toHaveText("1:00");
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

test("the scrubber's ring leaves the elapsed clock readable", async ({
  page,
}) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  // The thumb sat on top of the elapsed clock: the range input's box ended
  // below where the times row started, so it painted over "0:00".
  const ring = await page.getByTestId("listen-scrubber").boundingBox();
  const elapsed = await page.getByTestId("listen-elapsed").boundingBox();
  const remaining = await page.getByTestId("listen-remaining").boundingBox();
  expect(ring).not.toBeNull();
  expect(elapsed).not.toBeNull();
  expect(remaining).not.toBeNull();
  if (!ring || !elapsed || !remaining) return;

  expect(ring.y + ring.height).toBeLessThanOrEqual(elapsed.y);
  expect(ring.y + ring.height).toBeLessThanOrEqual(remaining.y);
});

test("the compact rows keep their value and open their choices in place", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)], {
    artifacts: { 1: mockAlignmentArtifact(1) },
  });
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  const speed = page.getByTestId("listen-speed");
  await expect(speed).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByTestId("listen-speed-value")).toHaveText("1×");
  await expect(page.getByTestId("listen-sleep-value")).toHaveText("Off");
  await expect(page.getByTestId("listen-speed-1.25")).toHaveCount(0);

  await speed.click();
  await expect(speed).toHaveAttribute("aria-expanded", "true");
  await page.getByTestId("listen-speed-1.25").click();
  await expect(page.getByTestId("listen-speed-value")).toHaveText("1.25×");

  await page.getByTestId("listen-sleep").click();
  await expect(page.getByTestId("listen-speed-1.25")).toHaveCount(0);
  await expect(page.getByTestId("listen-sleep-90")).toBeVisible();
  await expect(page.getByTestId("listen-sleep-120")).toBeVisible();
  await page.getByTestId("listen-sleep-45").click();
  await expect(page.getByTestId("listen-sleep-value")).toContainText("45m");
});

test("Speed, Sleep and Follow share one bordered row", async ({ page }) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)], {
    artifacts: { 1: mockAlignmentArtifact(1) },
  });
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  const cells = ["listen-speed", "listen-sleep", "listen-follow"].map((id) =>
    page.getByTestId(id),
  );
  const [speed, sleep, follow] = await Promise.all(
    cells.map((cell) => cell.boundingBox()),
  );
  if (!speed || !sleep || !follow) throw new Error("the row cells are missing");

  // A stacked layout would put these at three different y values and make
  // each one the full width of the room.
  expect(Math.abs(speed.y - sleep.y)).toBeLessThanOrEqual(1);
  expect(Math.abs(speed.y - follow.y)).toBeLessThanOrEqual(1);
  expect(Math.abs(speed.width - sleep.width)).toBeLessThanOrEqual(1);
  expect(Math.abs(speed.width - follow.width)).toBeLessThanOrEqual(1);
  expect(speed.width).toBeGreaterThan(80);
  expect(speed.width).toBeLessThan(354);

  for (const cell of cells) {
    const border = await cell.evaluate(
      (element) => getComputedStyle(element).borderTopWidth,
    );
    expect(border).not.toBe("0px");
  }
});

test("the chapter line names the number and the real title", async ({
  page,
}) => {
  await boot(
    page,
    [book(1, "audio", "The Hound of the Baskervilles")],
    [
      narrated(1, [
        "The Curse of the Baskervilles",
        "A Visit to the Doctor",
      ]),
    ],
  );
  await openFlip(page, "The Hound of the Baskervilles");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await expect(page.getByTestId("listen-chapter")).toHaveText(
    "Chapter 1 · The Curse of the Baskervilles",
  );
  await expect(page.getByTestId("listen-chapter")).toHaveCSS(
    "text-transform",
    "uppercase",
  );
  await page.getByTestId("listen-chapter-item-1").click();
  await expect(page.getByTestId("listen-chapter")).toHaveText(
    "Chapter 2 · A Visit to the Doctor",
  );
});

test("Follow toggles the reader's preference once alignment is ready", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)], {
    artifacts: { 1: mockAlignmentArtifact(1) },
  });
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  const follow = page.getByTestId("listen-follow");
  await expect(follow).toBeEnabled();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("on");
  await expect(page.getByTestId("listen-follow-note")).toHaveCount(0);

  await follow.click();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("off");
  const stored = await page.evaluate(() =>
    window.localStorage.getItem("pocketlibrary.follow.1"),
  );
  expect(stored).toBe("off");

  await follow.click();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("on");
});

test("Follow says why it is off when the maps disagree", async ({ page }) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)], {
    artifacts: {
      1: mockAlignmentArtifact(1, {
        pairing: "mismatch",
        pairingConfidence: 0.1,
      }),
    },
  });
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await expect(page.getByTestId("listen-follow")).toBeDisabled();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("off");
  await expect(page.getByTestId("listen-follow-note")).toHaveText(
    "This narration does not match this text.",
  );
});

test("Follow explains the alignment job while it is still running", async ({
  page,
}) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)], {
    queue: {
      running: true,
      pending: 1,
      currentBookId: 1,
      currentChapter: 0,
      stage: "transcribing",
    },
  });
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await expect(page.getByTestId("listen-follow")).toBeDisabled();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("off");
  await expect(page.getByTestId("listen-follow-note")).toContainText(
    "Follow is off while this narration aligns",
  );
  await expect(page.getByTestId("listen-follow-note")).toContainText(
    "transcribing · chapter 1",
  );
});

test("the more control only offers what the room can do", async ({ page }) => {
  await boot(page, [book(1, "audio", "The Dispossessed")], [narration(1)]);
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  await page.getByTestId("listen-more").click();
  await expect(page.getByTestId("listen-more-chapters")).toBeVisible();
  await page.getByTestId("listen-more-back").click();
  await expect(page.getByTestId("listen-view")).toHaveCount(0);
});

test("the rows stay tappable at 320 and 390 pixels", async ({ page }) => {
  await boot(page, [book(1, "epub", "The Dispossessed")], [narration(1)], {
    artifacts: { 1: mockAlignmentArtifact(1) },
  });
  await openFlip(page, "The Dispossessed");
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();

  for (const width of [320, 390]) {
    await page.setViewportSize({ width, height: 760 });
    for (const testId of ["listen-speed", "listen-sleep", "listen-follow"]) {
      const row = page.getByTestId(testId);
      await expect(row).toBeVisible();
      const box = await row.boundingBox();
      expect(box).not.toBeNull();
      if (!box) continue;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(width + 1);
      expect(box.height).toBeGreaterThanOrEqual(30);
    }

    await page.getByTestId("listen-sleep").click();
    for (const testId of ["listen-sleep-off", "listen-sleep-120"]) {
      const option = page.getByTestId(testId);
      await expect(option).toBeVisible();
      const box = await option.boundingBox();
      expect(box).not.toBeNull();
      if (!box) continue;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(width + 1);
    }
    await page.getByTestId("listen-sleep").click();
  }
});
