import { expect, test, type Page } from "@playwright/test";

import { mockAlignmentArtifact, type AlignmentArtifact } from "../../src/platform/mock/align";
import type { Book, Narration } from "../../src/platform";

/**
 * Follow must be current, never early.
 *
 * Two rules, and they pull in opposite directions:
 *
 * 1. The page must turn promptly. The service reports once a second, so a
 *    reader that only listens to reports is up to a tick late — 1 000 ms, or
 *    1 500 ms of narration at 1.5x.
 * 2. The page must never turn *early*. Guessing the position between reports
 *    makes a late report run the page ahead of the voice, so a sentence is lit
 *    before it is spoken, which is a worse error than being late.
 *
 * The hook resolves both by asking the player for its real position rather than
 * inventing one, so the value is always something the player said. This test
 * drives a player whose reports are rare and whose real clock moves, which is
 * exactly the case a guess gets wrong.
 */
const BOOK: Book = {
  id: 1,
  contentHash: "latency",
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
  durationMs: 60_000,
  missing: false,
  missingFiles: [],
  chapters: [{ title: "One", startMs: 0, durationMs: 60_000 }],
};

/** Sentences on a five-second grid, so a sentence boundary is unmistakable. */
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
      durationMs: 60_000,
      confidence: 0.9,
      sentences: [
        "The lamp was lit before the rain began.",
        "It stood at the corner of the desk.",
        "Beyond it the room kept its own counsel.",
        "By morning the rain had gone.",
        "The street kept the pale colour of a page.",
        "Nothing moved along the empty pavement.",
      ].map((text, index) => ({
        text,
        startMs: index * 5_000,
        endMs: (index + 1) * 5_000 - 100,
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

async function seek(page: Page, ms: number) {
  await page.evaluate((position) => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { seek: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.seek(position);
  }, ms);
}

async function spoken(page: Page): Promise<string> {
  return (await page.getByTestId("reader").getAttribute("data-spoken")) ?? "";
}

async function openReader(page: Page) {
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
}

test("the page moves when the player moves silently, with no report at all", async ({
  page,
}) => {
  // `advance(ms, true)` is the mock's "the WebView was suspended": the player's
  // clock moves and nothing is announced. A reader that only listens to reports
  // cannot know. This is the mechanism that makes Follow current without
  // guessing: the player is asked, not imagined.
  test.setTimeout(120_000);
  await boot(page);
  await openReader(page);
  await seek(page, 4_700);
  await expect.poll(() => spoken(page)).toContain("The lamp was lit");

  await page.evaluate(() => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: {
          advance: (ms: number, silent?: boolean) => unknown;
        };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.advance(900, true);
  });
  await expect
    .poll(() => spoken(page), { timeout: 3_000 })
    .toContain("It stood at the corner");
});

test("the page follows the player's own clock, not the last report", async ({
  page,
}) => {
  test.setTimeout(120_000);
  await boot(page);
  await openReader(page);
  // Put the voice just before a boundary, then move it across with no report
  // taking part: the reader has to ask the player where it is.
  await seek(page, 4_700);
  await expect.poll(() => spoken(page)).toContain("The lamp was lit");

  await seek(page, 5_300);
  await expect
    .poll(() => spoken(page), { timeout: 3_000 })
    .toContain("It stood at the corner");
});

test("the page never names a sentence the player has not reached", async ({
  page,
}) => {
  test.setTimeout(120_000);
  await boot(page);
  await openReader(page);
  // Walk the whole grid. After each move the painted sentence's own start must
  // not be after the player's position: early is the error this guards.
  for (let position = 0; position < 30_000; position += 2_500) {
    await seek(page, position + 50);
    await page.waitForTimeout(400);
    const reported = await page.evaluate(() => {
      const state = (
        window as unknown as {
          __POCKETLIBRARY_PLAYBACK__?: { state: () => { positionMs: number } };
        }
      ).__POCKETLIBRARY_PLAYBACK__?.state();
      return state?.positionMs ?? 0;
    });
    const painted = await spoken(page);
    const match = GRID.chapters[0].sentences.find((sentence) =>
      painted.startsWith(sentence.text.slice(0, 20)),
    );
    if (!match) continue;
    expect(match.startMs).toBeLessThanOrEqual(reported);
  }
});
