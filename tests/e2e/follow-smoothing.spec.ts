import { expect, test, type Page } from "@playwright/test";

import { mockAlignmentArtifact, type AlignmentArtifact } from "../../src/platform/mock/align";
import type { Book, Narration } from "../../src/platform";

/**
 * The page must turn on the sentence boundary, not on the player's tick.
 *
 * The service reports its position once a second. A sentence that begins
 * between two reports is being spoken from that moment, so a reader that only
 * reads the reports stays on the previous sentence until the next tick — the
 * words are already being said while the old sentence is still lit.
 *
 * The setup puts a boundary 200 ms after a report, so the difference is
 * unambiguous: without an estimate the page cannot move until the following
 * tick, and it moves on its own with one.
 */
const BOOK: Book = {
  id: 1,
  contentHash: "boundary",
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
  chapters: [{ title: "One", startMs: 0, durationMs: 40_000 }],
};

/** The second sentence starts 200 ms after the first report, at 5 000 ms. */
const GRID: AlignmentArtifact = mockAlignmentArtifact(1, {
  complete: true,
  bookConfidence: 0.9,
  pairing: "matched",
  pairingConfidence: 0.94,
  chapters: [
    {
      index: 0,
      title: "One",
      startMs: 0,
      durationMs: 40_000,
      confidence: 0.9,
      sentences: [
        "The lamp was lit before the rain began.",
        "It stood at the corner of the desk.",
        "Beyond it the room kept its own counsel.",
        "By morning the rain had gone.",
      ].map((text, index) => ({
        text,
        // Second sentence begins at 5 000 ms; the first report lands at 4 800.
        startMs: index === 0 ? 0 : 5_000 + (index - 1) * 8_000,
        endMs:
          index === 0 ? 4_800 : 13_000 + (index - 1) * 8_000,
        confidence: 0.9,
      })),
    },
  ],
});

async function boot(page: Page) {
  await page.addInitScript(
    ({ book, alignment, narration }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        narrations: [narration],
        align: { artifacts: { [book.id]: alignment } },
      };
    },
    { book: BOOK, alignment: GRID, narration: NARRATION },
  );
  await page.goto("/");
}

async function advance(page: Page, ms: number) {
  await page.evaluate((step) => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { advance: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.advance(step);
  }, ms);
}

async function spoken(page: Page): Promise<string> {
  return (await page.getByTestId("reader").getAttribute("data-spoken")) ?? "";
}

test("the page turns between reports, not only on them", async ({ page }) => {
  test.setTimeout(120_000);
  await boot(page);
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 30_000,
  });

  // The first report lands at 4 800 ms: still the first sentence, and the very
  // end of it.
  await advance(page, 4_800);
  await expect.poll(() => spoken(page)).toContain("The lamp was lit");

  // The voice now crosses into the second sentence 200 ms later, with no new
  // report. A reader that only reads reports cannot move here.
  await expect
    .poll(() => spoken(page), { timeout: 3_000 })
    .toContain("It stood at the corner");
});
