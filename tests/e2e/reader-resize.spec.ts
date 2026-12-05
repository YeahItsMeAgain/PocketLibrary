/**
 * The reader must leave the WebView with quiet frames.
 *
 * A phone log from the failing build carried 15,519 identical
 * "ResizeObserver loop completed with undelivered notifications" errors. The
 * paginator observed its own layout and laid out again from inside the
 * callback. This spec opens a narrated reader, takes a Follow step, opens the
 * desk and the mini-bar, and insists the loop is gone (or, if a Chromium build
 * still reports the benign warning once, that it never reaches the log as an
 * error).
 */
import { expect, test, type Page } from "@playwright/test";

import { mockAlignmentArtifact } from "../../src/platform/mock/align";
import { MOCK_DIAGNOSTICS_KEY } from "../../src/platform/mock/fixtures";
import type { AlignmentArtifact, Book, Narration } from "../../src/platform";

const BOOK: Book = {
  id: 1,
  contentHash: "sample-hash",
  format: "epub",
  title: "The Lamplighter's Test",
  authors: ["Pocket Library"],
  series: null,
  language: "en",
  description: null,
  publisher: null,
  publishedDate: null,
  identifier: null,
  pageCount: null,
  addedAt: 1_700_000_000,
  shelfId: 1,
  slotIndex: 0,
  readingStatus: "unread",
  labels: [],
};

const NARRATION: Narration = {
  bookId: 1,
  shape: "m4b",
  durationMs: 40_000,
  missing: false,
  missingFiles: [],
  chapters: [
    { title: "Chapter One", startMs: 0, durationMs: 20_000 },
    { title: "Chapter Two", startMs: 20_000, durationMs: 20_000 },
  ],
};

const ALIGNMENT: AlignmentArtifact = mockAlignmentArtifact(1, {
  complete: true,
  bookConfidence: 0.9,
  pairing: "matched",
  pairingConfidence: 0.94,
  chapters: [
    {
      index: 0,
      title: "Chapter One",
      startMs: 0,
      durationMs: 20_000,
      confidence: 0.9,
      sentences: [
        {
          text: "The lamp was lit before the rain began.",
          startMs: 0,
          endMs: 4_000,
          confidence: 0.9,
        },
        {
          text: "It stood at the corner of the desk,",
          startMs: 4_000,
          endMs: 8_000,
          confidence: 0.9,
        },
      ],
    },
    {
      index: 1,
      title: "Chapter Two",
      startMs: 20_000,
      durationMs: 20_000,
      confidence: 0.9,
      sentences: [
        {
          text: "By morning the rain had gone and the lamps were out.",
          startMs: 20_000,
          endMs: 28_000,
          confidence: 0.9,
        },
      ],
    },
  ],
});

interface LogEntry {
  level: string;
  event: string;
  message: string;
}

async function boot(page: Page) {
  await page.addInitScript(
    ({ book, alignment, narration }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        bookFiles: { [book.id]: "/test-assets/sample.epub" },
        narrations: [narration],
        align: { artifacts: { [book.id]: alignment }, queue: {} },
      };
      window.localStorage.setItem(
        "pocketlibrary.readerSettings",
        JSON.stringify({
          mode: "paginated",
          theme: "paper",
          font: "garamond",
          size: 4,
          spacing: 1,
          margin: 1,
        }),
      );
      // Installed before the app so nothing is missed. The app's own logger
      // is the subject below; this only counts what the engine reports.
      const errors: string[] = [];
      (
        window as unknown as { __RESIZE_ERRORS__: string[] }
      ).__RESIZE_ERRORS__ = errors;
      window.addEventListener("error", (event) => {
        if (/ResizeObserver loop/.test(String(event.message))) {
          errors.push(String(event.message));
        }
      });
    },
    { book: BOOK, alignment: ALIGNMENT, narration: NARRATION },
  );
  await page.goto("/");
}

async function logEntries(page: Page): Promise<LogEntry[]> {
  return page.evaluate((key) => {
    try {
      return JSON.parse(window.localStorage.getItem(key) ?? "[]") as LogEntry[];
    } catch {
      return [];
    }
  }, MOCK_DIAGNOSTICS_KEY);
}

test("the reader settles without a ResizeObserver loop", async ({ page }) => {
  await boot(page);
  await page.getByTestId("spine").first().click();
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 20_000,
  });

  // One Follow step.
  await page.evaluate(() => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { advance: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.advance(5_000);
  });
  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-spoken",
    /It stood at the corner/,
  );

  // The desk re-columnises the paginated reader.
  await page.getByTestId("reader-pull").click();
  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-desk",
    "open",
  );
  await page.getByTestId("reader-size-down").click();
  await page.getByTestId("reader-size-up").click();
  await page.getByTestId("reader-desk-close").click();
  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-desk",
    "closed",
  );

  // The mini-bar over the reader, and the room behind it.
  await expect(page.getByTestId("mini-bar")).toBeVisible();
  await page.getByTestId("mini-toggle").click();
  await page.getByTestId("mini-toggle").click();
  await page.getByTestId("mini-bar-open").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await page.waitForTimeout(500);

  const engineErrors = await page.evaluate(
    () =>
      (window as unknown as { __RESIZE_ERRORS__?: string[] })
        .__RESIZE_ERRORS__ ?? [],
  );
  // Chromium may report the benign warning once while the layout settles, but
  // a real loop produces hundreds per second: a phone log showed 12 925 in one
  // sitting, which starves the main thread Follow needs. Pin it low enough to
  // fail on a loop, not just on the volume the logger happens to keep.
  expect(engineErrors.length).toBeLessThanOrEqual(1);

  const resizeLines = (await logEntries(page)).filter((entry) =>
    entry.message.includes("ResizeObserver loop"),
  );
  expect(resizeLines.filter((entry) => entry.level === "error")).toEqual([]);
  // One line for the first warning and, at most, one counted summary.
  expect(resizeLines.length).toBeLessThanOrEqual(2);
});

test("identical JS errors are counted, not logged line by line", async ({
  page,
}) => {
  await boot(page);
  await expect(page.getByTestId("library-wall")).toBeVisible();

  await page.evaluate(() => {
    for (let index = 0; index < 5; index += 1) {
      window.dispatchEvent(
        new ErrorEvent("error", {
          message:
            "ResizeObserver loop completed with undelivered notifications.",
          filename: "",
          lineno: 0,
          colno: 0,
        }),
      );
    }
  });
  await expect
    .poll(async () =>
      (await logEntries(page)).filter((entry) =>
        entry.message.includes("ResizeObserver loop"),
      ).length,
    )
    .toBe(1);

  const first = (await logEntries(page)).filter((entry) =>
    entry.message.includes("ResizeObserver loop"),
  )[0];
  expect(first.level).toBe("warn");
  expect(first.message).not.toContain("repeated");

  // The burst's count arrives once its window closes, not as four more lines.
  await page.waitForTimeout(10_500);
  const lines = (await logEntries(page)).filter((entry) =>
    entry.message.includes("ResizeObserver loop"),
  );
  expect(lines.length).toBe(2);
  expect(lines[1].message).toContain("4 more times");
});
