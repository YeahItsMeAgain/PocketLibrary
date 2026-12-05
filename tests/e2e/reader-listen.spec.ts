import { expect, test, type Page } from "@playwright/test";

import { mockAlignmentArtifact } from "../../src/platform/mock/align";
import type {
  AlignQueueState,
  AlignmentArtifact,
  Book,
  Narration,
} from "../../src/platform";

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
          confidence: 0.92,
        },
        {
          text: "It stood at the corner of the desk, throwing a small yellow circle over the papers, and beyond that circle the room kept its own counsel.",
          startMs: 4_000,
          endMs: 12_000,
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

function queue(overrides: Partial<AlignQueueState> = {}): AlignQueueState {
  return {
    running: false,
    paused: false,
    stopped: false,
    pending: 0,
    priority: 0,
    completed: 0,
    failed: 0,
    owed: [],
    currentBookId: null,
    currentChapter: null,
    stage: null,
    window: null,
    error: null,
    ...overrides,
  };
}

async function boot(
  page: Page,
  options: {
    narration?: boolean;
    alignment?: AlignmentArtifact | null;
    alignQueue?: Partial<AlignQueueState>;
    mode?: "paginated" | "scrolled";
  } = {},
) {
  // Follow is gated in 0.2.0; these tests exist to check the code that is
  // gated, so they opt back in through the one documented hook.
  await page.addInitScript(() => {
    (window as unknown as { __POCKETLIBRARY_FOLLOW__?: boolean })
      .__POCKETLIBRARY_FOLLOW__ = true;
  });
  await page.addInitScript(
    ({ book, alignment, alignQueue, mode, narration }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        bookFiles: { [book.id]: "/test-assets/sample.epub" },
        narrations: narration ? [narration] : [],
        align: {
          artifacts: alignment ? { [book.id]: alignment } : {},
          queue: alignQueue,
        },
      };
      window.localStorage.setItem(
        "pocketlibrary.readerSettings",
        JSON.stringify({
          mode,
          theme: "paper",
          font: "garamond",
          size: 4,
          spacing: 1,
          margin: 1,
        }),
      );
    },
    {
      book: BOOK,
      alignment: options.alignment ?? null,
      alignQueue: options.alignQueue ?? {},
      mode: options.mode ?? "paginated",
      narration: options.narration === false ? null : NARRATION,
    },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
}

async function openFlip(page: Page) {
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

async function startListening(page: Page, advanceMs = 0) {
  await openFlip(page);
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  if (advanceMs > 0) {
    await page.evaluate((amount) => {
      (
        window as unknown as {
          __POCKETLIBRARY_PLAYBACK__?: { advance: (ms: number) => unknown };
        }
      ).__POCKETLIBRARY_PLAYBACK__?.advance(amount);
    }, advanceMs);
  }
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("listen-view")).toHaveCount(0);
}

async function openReader(page: Page) {
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 20_000,
  });
}

test("a narrated Book gets the bar, the voice's chapter and a Follow pill", async ({
  page,
}) => {
  await boot(page, { alignment: ALIGNMENT });
  // The voice is in chapter two while the page still opens at chapter one.
  await startListening(page, 25_000);
  await openReader(page);

  const bar = page.getByTestId("reader-listen-bar");
  await expect(bar).toBeVisible();
  const barBox = await bar.boundingBox();
  const stageBox = await page.getByTestId("reader-stage").boundingBox();
  expect(barBox).not.toBeNull();
  expect(stageBox).not.toBeNull();
  expect(barBox!.height).toBeCloseTo(44, 0);
  expect(stageBox!.y).toBeGreaterThanOrEqual(barBox!.y + barBox!.height - 0.5);
  // The bar costs height, never reading width.
  expect(stageBox!.x).toBe(0);
  expect(stageBox!.width).toBe(390);

  await expect(page.getByTestId("reader-listen-chapter")).toHaveText(
    "Chapter Two",
  );

  const pill = page.getByTestId("reader-follow-toggle");
  await expect(pill).toBeVisible();
  await expect(pill).toHaveAttribute("data-ready", "true");
  await expect(pill).toHaveAttribute("data-on", "on");
  // Ready and on is quiet: no notice at all.
  await expect(page.getByTestId("reader-follow")).toHaveCount(0);

  await pill.click();
  await expect(pill).toHaveAttribute("data-on", "off");
  expect(
    await page.evaluate(() => window.localStorage.getItem("pocketlibrary.follow.1")),
  ).toBe("off");

  // The room reads the same preference the pill wrote.
  await page.getByTestId("reader-listen-back").click();
  await expect(page.getByTestId("reader")).toHaveCount(0);
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await openFlip(page);
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("off");

  // And a change made in the room comes back to the pill.
  await page.getByTestId("listen-follow").click();
  await expect(page.getByTestId("listen-follow-value")).toHaveText("on");
  await page.getByTestId("listen-back").click();
  await openReader(page);
  await expect(page.getByTestId("reader-follow-toggle")).toHaveAttribute(
    "data-on",
    "on",
  );
});

test("a text-only Book shows neither the bar nor a Follow notice", async ({
  page,
}) => {
  await boot(page, { narration: false });
  await openFlip(page);
  await openReader(page);

  await expect(page.getByTestId("reader-listen-bar")).toHaveCount(0);
  await expect(page.getByTestId("reader-follow")).toHaveCount(0);
  await expect(page.getByTestId("reader-follow-note")).toHaveCount(0);
});

test("the notice is honest while a map is pending", async ({ page }) => {
  await boot(page, {
    alignQueue: queue({
      running: true,
      currentBookId: 1,
      currentChapter: 2,
      stage: "transcribing",
      pending: 4,
    }),
  });
  await openFlip(page);
  await openReader(page);

  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-align",
    "pending",
  );
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "Follow is off while this narration aligns",
  );
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "transcribing · chapter 3",
  );
  const pill = page.getByTestId("reader-follow-toggle");
  await expect(pill).toBeDisabled();
  await expect(pill).toHaveAttribute("data-ready", "false");
  await expect(pill).toHaveAttribute(
    "title",
    /Follow is off while this narration aligns/,
  );
});

test("the notice turns honest once the voice passes the aligned text", async ({
  page,
}) => {
  const partial = mockAlignmentArtifact(1, {
    complete: false,
    bookConfidence: 0.9,
    pairing: "matched",
    pairingConfidence: 0.94,
    chapters: [
      {
        index: 0,
        title: "Part 1",
        startMs: 0,
        durationMs: 20_000,
        confidence: 0.9,
        sentences: [
          {
            text: "The lamp was lit before the rain began.",
            startMs: 0,
            endMs: 12_000,
            confidence: 0.9,
          },
        ],
      },
    ],
  });
  await boot(page, { alignment: partial });
  await startListening(page, 24_000);
  await openReader(page);

  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-align",
    "ahead",
  );
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "Follow has reached the end of the aligned text",
  );
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "still aligning ahead",
  );
});

test("the last line can be scrolled clear of the mini-bar", async ({ page }) => {
  await boot(page, { mode: "scrolled" });
  await startListening(page);
  await openReader(page);

  await expect(page.getByTestId("mini-bar")).toBeVisible();
  await page.evaluate(() => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & {
          renderer?: { scrollBy(dx: number, dy: number): void };
        })
      | null;
    view?.renderer?.scrollBy(10_000, 10_000);
  });
  await page.waitForTimeout(400);

  const layout = await page.evaluate(() => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & {
          renderer?: { getContents(): Array<{ doc: Document }> };
        })
      | null;
    const doc = view?.renderer?.getContents()[0]?.doc;
    const frame = doc?.defaultView?.frameElement as HTMLElement | null;
    const frameRect = frame?.getBoundingClientRect();
    const blocks = doc
      ? Array.from(doc.body.querySelectorAll("p, li, blockquote")).filter(
          (element) => (element.textContent ?? "").trim().length > 0,
        )
      : [];
    const last = blocks[blocks.length - 1]?.getBoundingClientRect();
    const bar =
      document.querySelector('[data-testid="mini-bar"]')?.getBoundingClientRect();
    const stage =
      document.querySelector('[data-testid="reader-stage"]')?.getBoundingClientRect();
    return {
      lastBottom: last && frameRect ? frameRect.top + last.bottom : null,
      barTop: bar?.top ?? null,
      stageBottom: stage?.bottom ?? null,
      viewport: window.innerHeight,
    };
  });

  expect(layout.lastBottom).not.toBeNull();
  expect(layout.barTop).not.toBeNull();
  expect(layout.stageBottom).not.toBeNull();
  // The stage reserves the dock and a breathe under the mini-bar.
  expect(layout.stageBottom!).toBeLessThanOrEqual(layout.barTop! - 8);
  expect(layout.lastBottom!).toBeLessThanOrEqual(layout.barTop! - 8);
  expect(layout.viewport - layout.stageBottom!).toBeGreaterThanOrEqual(104);
});
