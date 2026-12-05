import { expect, test, type Page } from "@playwright/test";

import { mockAlignmentArtifact } from "../../src/platform/mock/align";
import { MOCK_DIAGNOSTICS_KEY } from "../../src/platform/mock/fixtures";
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

/**
 * A map whose spoken line appears in two chapters. Only the section the map
 * carries can tell the right page from the wrong one.
 */
const SECTIONED_ALIGNMENT: AlignmentArtifact = mockAlignmentArtifact(1, {
  complete: false,
  bookConfidence: 0.9,
  pairing: "matched",
  pairingConfidence: 0.94,
  chapters: [
    {
      index: 0,
      title: "The Second Chapter",
      startMs: 0,
      durationMs: 20_000,
      confidence: 0.9,
      sentences: [
        {
          text: "Shared line.",
          startMs: 10_000,
          endMs: 12_000,
          confidence: 0.9,
          section: 1,
          textIndex: 2,
        },
        {
          text: "The voice is in the second chapter, so this is the page Follow must find.",
          startMs: 14_000,
          endMs: 20_000,
          confidence: 0.9,
          section: 1,
          textIndex: 3,
        },
      ],
    },
  ],
});

/**
 * One completed window whose last confident sentence ends at 12s while its
 * audio runs to 20s, exactly the shape a real ten-minute window has when its
 * tail did not match.
 */
const FIRST_WINDOW: AlignmentArtifact = mockAlignmentArtifact(1, {
  complete: false,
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
          text: "It stood at the corner of the desk,",
          startMs: 4_000,
          endMs: 8_000,
          confidence: 0.9,
        },
        {
          text: "A book lay open where the reader had left it,",
          startMs: 8_000,
          endMs: 12_000,
          confidence: 0.9,
        },
      ],
    },
  ],
});

/** The map after the next window completes. */
const SECOND_WINDOW: AlignmentArtifact = {
  ...FIRST_WINDOW,
  chapters: [
    ...FIRST_WINDOW.chapters,
    {
      index: 20_000,
      title: "Chapter Two",
      startMs: 20_000,
      durationMs: 20_000,
      confidence: 0.9,
      sentences: [
        {
          text: "By morning the rain had gone and the lamps were out.",
          startMs: 20_000,
          endMs: 24_000,
          confidence: 0.9,
        },
        {
          text: "The street kept the pale colour of a page left too long in the sun,",
          startMs: 24_000,
          endMs: 28_000,
          confidence: 0.9,
        },
      ],
    },
  ],
};

/**
 * Two completed entries whose declared audio ranges overlap. The first
 * entry's text stops at 12s, and the next window begins at 12s with a
 * sentence at 13s, as a real next window can start before the previous
 * entry's declared end.
 */
const OVERLAP: AlignmentArtifact = mockAlignmentArtifact(1, {
  complete: false,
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
          text: "It stood at the corner of the desk,",
          startMs: 4_000,
          endMs: 8_000,
          confidence: 0.9,
        },
        {
          text: "A book lay open where the reader had left it,",
          startMs: 8_000,
          endMs: 12_000,
          confidence: 0.9,
        },
      ],
    },
    {
      index: 12_000,
      title: "Chapter One",
      startMs: 12_000,
      durationMs: 20_000,
      confidence: 0.9,
      sentences: [
        {
          text: "Outside, the street shone and emptied.",
          startMs: 13_000,
          endMs: 16_000,
          confidence: 0.9,
        },
        {
          text: "This file exists only to test PocketLibrary's storage access.",
          startMs: 16_000,
          endMs: 20_000,
          confidence: 0.9,
        },
      ],
    },
  ],
});

/**
 * A repeated phrase: "and the house" is in chapter one and again at the end of
 * chapter two, as short sentences are in a real book.
 */const REPEATED: AlignmentArtifact = mockAlignmentArtifact(1, {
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
          confidence: 0.92,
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
          endMs: 24_000,
          confidence: 0.9,
        },
        {
          text: "and the house",
          startMs: 24_000,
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
    alignment?: AlignmentArtifact | null;
    alignQueue?: Partial<AlignQueueState>;
    mode?: "paginated" | "scrolled";
    narration?: boolean;
    bookFile?: string;
  } = {},
) {
  // Follow is gated in 0.2.0; these tests exist to check the code that is
  // gated, so they opt back in through the one documented hook.
  await page.addInitScript(() => {
    (window as unknown as { __POCKETLIBRARY_FOLLOW__?: boolean })
      .__POCKETLIBRARY_FOLLOW__ = true;
  });
  await page.addInitScript(
    ({ book, alignment, alignQueue, mode, narration, bookFile }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        bookFiles: { [book.id]: bookFile },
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
      bookFile: options.bookFile ?? "/test-assets/sample.epub",
    },
  );
  await page.goto("/");
}

async function openDetail(page: Page) {
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

async function startListening(page: Page) {
  await openDetail(page);
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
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

async function advance(page: Page, ms: number) {
  await page.evaluate((step) => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { advance: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.advance(step);
  }, ms);
}

async function scrollReader(page: Page, dy: number) {
  await page.evaluate((distance) => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & { renderer?: { scrollBy(dx: number, dy: number): void } })
      | null;
    view?.renderer?.scrollBy(distance, distance);
  }, dy);
}

async function playbackPosition(page: Page): Promise<number> {
  return page.evaluate(() => {
    const state = (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { state: () => { positionMs: number } };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.state();
    return state?.positionMs ?? 0;
  });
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

/** Grow the map as the worker reports the next window, like a phone would. */
async function grow(page: Page, artifact: AlignmentArtifact) {
  await page.evaluate((next) => {
    (
      window as unknown as {
        __POCKETLIBRARY_ALIGN__?: {
          grow: (bookId: number, artifact: AlignmentArtifact) => void;
        };
      }
    ).__POCKETLIBRARY_ALIGN__?.grow(1, next);
  }, artifact);
}

/** The spine section the page is showing: 0 for chapter one, 1 for two. */
async function currentSection(page: Page): Promise<number | null> {
  return page.evaluate(() => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & {
          lastLocation?: { section?: { current?: number } };
          renderer?: { getContents(): Array<{ index: number }> };
        })
      | null;
    return (
      view?.lastLocation?.section?.current ??
      view?.renderer?.getContents()[0]?.index ??
      null
    );
  });
}

/** Follow's own decisions, as the diagnostics log records them. */
async function followLog(page: Page): Promise<string[]> {
  return page.evaluate((key) => {
    try {
      const entries = JSON.parse(
        window.localStorage.getItem(key) ?? "[]",
      ) as Array<{ event: string; message: string }>;
      return entries
        .filter((entry) => entry.event === "align.follow")
        .map((entry) => entry.message);
    } catch {
      return [];
    }
  }, MOCK_DIAGNOSTICS_KEY);
}

/** Click the exact sentence text inside foliate's iframe. */
async function clickParagraph(page: Page, needle: string) {
  const point = await page.evaluate((text) => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & {
          renderer?: {
            getContents(): Array<{ doc: Document }>;
          };
        })
      | null;
    const doc = view?.renderer?.getContents()[0]?.doc;
    if (!doc) return null;
    const paragraph = Array.from(doc.querySelectorAll("p")).find((item) =>
      (item.textContent ?? "").includes(text),
    );
    if (!paragraph) return null;
    const walker = doc.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
    const nodes: Array<{ node: Text; start: number }> = [];
    let full = "";
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const value = node as Text;
      nodes.push({ node: value, start: full.length });
      full += value.data;
    }
    const index = full.indexOf(text);
    if (index < 0) return null;
    const locate = (offset: number) => {
      const entry = [...nodes].reverse().find((item) => item.start <= offset);
      return entry ? { node: entry.node, offset: offset - entry.start } : null;
    };
    const from = locate(index);
    const to = locate(index + text.length);
    if (!from || !to) return null;
    const range = doc.createRange();
    range.setStart(from.node, from.offset);
    range.setEnd(to.node, to.offset);
    const rect = range.getBoundingClientRect();
    const frame = doc.defaultView?.frameElement;
    const frameRect =
      frame instanceof Element
        ? frame.getBoundingClientRect()
        : { left: 0, top: 0, width: 390, height: 844 };
    return {
      // Keep the tap in the page's centre zone; the sentence's own line gives
      // the y coordinate so the caret lands on that sentence.
      x: frameRect.left + frameRect.width / 2,
      y: frameRect.top + rect.top + rect.height / 2,
    };
  }, needle);
  if (!point) throw new Error(`No paragraph containing ${needle}`);
  await page.mouse.click(point.x, point.y);
}

test("Follow lights the spoken sentence and keeps the page with it", async ({
  page,
}) => {
  await boot(page, { alignment: ALIGNMENT });
  await startListening(page);
  await openReader(page);

  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on");
  await expect
    .poll(() => page.getByTestId("reader").getAttribute("data-spoken"))
    .toContain("The lamp was lit");

  await advance(page, 5_000);
  await expect
    .poll(() => page.getByTestId("reader").getAttribute("data-spoken"))
    .toContain("It stood at the corner");

  // A later chapter must move the page, not only the highlight.
  await advance(page, 16_000);
  await expect
    .poll(() => page.getByTestId("reader").getAttribute("data-spoken"))
    .toContain("By morning the rain");
  await expect
    .poll(async () =>
      Number(
        await page
          .getByTestId("reader-persistent-progress")
          .getAttribute("aria-valuenow"),
      ),
    )
    .toBeGreaterThan(0);
});

test("a partial window lets Follow start where the listener is", async ({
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
  await startListening(page);
  await openReader(page);

  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on");
  await expect
    .poll(() => page.getByTestId("reader").getAttribute("data-spoken"))
    .toContain("The lamp was lit");

  // Past the end of the aligned window Follow stops honestly instead of
  // holding the last sentence or claiming the whole book is aligned.
  await advance(page, 24_000);
  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-align",
    "ahead",
  );
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "still aligning ahead",
  );
});

test("a window job tells the room how long it has left", async ({ page }) => {
  await boot(page, {
    alignQueue: queue({
      running: true,
      currentBookId: 1,
      currentChapter: 0,
      stage: "transcribing",
      pending: 1,
      priority: 1,
      window: {
        startMs: 0,
        durationMs: 600_000,
        alignedMs: 60_000,
        etaMs: 40_000,
      },
    }),
  });
  await openDetail(page);
  await openReader(page);
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "~40s left",
  );
});

test("scrolling stops Follow without seeking; a sentence tap seeks and resumes", async ({
  page,
}) => {
  await boot(page, { alignment: ALIGNMENT, mode: "scrolled" });
  await startListening(page);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on");

  const before = await playbackPosition(page);
  // A scroll can race the first Follow jump; keep scrolling (alternating, so
  // every attempt really moves the container) until the reader has taken the
  // page back, then prove the voice did not move.
  let direction = 1;
  await expect
    .poll(async () => {
      await scrollReader(page, 700 * direction);
      direction = -direction;
      return page.getByTestId("reader").getAttribute("data-follow");
    })
    .toBe("off");
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "Tap a sentence",
  );
  expect(await playbackPosition(page)).toBe(before);

  // The voice moved on while Follow was off; return to the top and tap the
  // first sentence, which must pull the audio back to its start.
  await advance(page, 5_000);
  await expect.poll(() => playbackPosition(page)).toBe(5_000);
  await scrollReader(page, -10_000);
  await page.waitForTimeout(80);
  await clickParagraph(page, "The lamp was lit");
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on");
  await expect.poll(() => playbackPosition(page)).toBe(0);
});

test("before an alignment, Follow is off and the job state is shown", async ({
  page,
}) => {
  await boot(page, {
    alignQueue: queue({
      running: true,
      currentBookId: 1,
      currentChapter: 2,
      stage: "transcribing",
      pending: 4,
    }),
  });
  await openDetail(page);
  await expect(page.getByTestId("align-activity")).toContainText(
    "Transcribing the chapter",
  );
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-follow",
    "off",
  );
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
});

test("a mismatch is a verdict in the Flip and the reader, with Unpair offered", async ({
  page,
}) => {
  const mismatch = mockAlignmentArtifact(1, {
    complete: true,
    bookConfidence: 0.12,
    pairing: "mismatch",
    pairingConfidence: 0.04,
  });
  await boot(page, { alignment: mismatch });
  await openDetail(page);
  await expect(page.getByTestId("detail-pairing")).toHaveAttribute(
    "data-align-verdict",
    "mismatch",
  );
  await expect(page.getByTestId("detail-align-mismatch")).toContainText(
    "does not match this text",
  );
  await expect(page.getByTestId("detail-unpair")).toBeVisible();

  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute(
    "data-follow",
    "off",
  );
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "does not match this text",
  );
  await page.getByTestId("reader-follow-unpair").click();
  await expect(page.getByTestId("reader-follow-notice")).toContainText(
    "Unpaired",
  );
});

test("the Flip says how far the alignment reaches", async ({ page }) => {
  await boot(page, { alignment: ALIGNMENT });
  await openDetail(page);

  const line = page.getByTestId("detail-align-status");
  await expect(line).toHaveAttribute("data-state", "ready");
  await expect(line).toContainText(
    "Aligned through the whole recording, to 0:28",
  );
});

test("the Flip does not claim a place is aligned when only the map ahead is", async ({
  page,
}) => {
  // The window's audio starts at 0, but its first confident sentence is at 10 s.
  // At 0 s the reader's Follow is off; the Flip's far edge (0:14) must not be
  // read as "this place is aligned".
  const lead = mockAlignmentArtifact(1, {
    complete: false,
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
            startMs: 10_000,
            endMs: 14_000,
            confidence: 0.92,
          },
        ],
      },
    ],
  });
  await boot(page, { alignment: lead });
  await startListening(page);

  const line = page.getByTestId("detail-align-status");
  await expect(line).toHaveAttribute("data-state", "queued");
  await expect(line).toContainText(
    "Aligned up to 0:14. This place is not matched to the text.",
  );

  // Move into the kept sentence: the same line becomes ready again.
  await page.evaluate(() => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { seek: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.seek(11_000);
  });
  await expect(line).toHaveAttribute("data-state", "ready");
  await expect(line).toContainText("Aligned up to 0:14. More follows your place.");
});

test("a window that finished while the page was away reaches the Flip", async ({
  page,
}) => {
  // The WebView can miss the "current Book" tick while suspended; only the
  // completed counter moves. The map must still reach a page that is open.
  await boot(page, { alignment: null });
  await openDetail(page);

  const line = page.getByTestId("detail-align-status");
  await expect(line).toContainText("Not aligned yet");

  await page.evaluate((artifact) => {
    (
      window as unknown as {
        __POCKETLIBRARY_ALIGN__?: {
          growQuiet: (bookId: number, artifact: unknown) => void;
        };
      }
    ).__POCKETLIBRARY_ALIGN__?.growQuiet(1, artifact);
  }, ALIGNMENT);

  await expect(line).toContainText("Aligned through the whole recording");
});

test("a playing Book with no map asks for one instead of waiting forever", async ({
  page,
}) => {
  await boot(page, { alignment: null });
  await startListening(page);
  await openReader(page);

  // Nothing is queued and there is no map. The reader queues the playhead
  // itself; the bar then says it is aligning instead of "until ... aligns".
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "while this narration aligns",
  );
});

async function percent(page: Page): Promise<number> {
  const value = await page
    .getByTestId("reader-persistent-progress")
    .getAttribute("aria-valuenow");
  return Number(value ?? 0);
}

test("a listen-only Book opens the reader at the voice's own section", async ({
  page,
}) => {
  // "Shared line." occurs in chapters one and two. A whole-book search picks
  // the first one; the map's section is what finds the page being spoken.
  await boot(page, {
    alignment: SECTIONED_ALIGNMENT,
    bookFile: "/test-assets/follow-sections.epub",
  });
  await openDetail(page);
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await advance(page, 11_000);
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("listen-view")).toHaveCount(0);

  await openReader(page);
  await expect.poll(() => percent(page)).toBeGreaterThan(30);
});

test("listening keeps the page the reader left", async ({ page }) => {
  await boot(page, { alignment: null });
  await openDetail(page);
  await openReader(page);

  await page.mouse.click(350, 500);
  await page.waitForTimeout(900);
  const before = await page.evaluate(() => {
    const stored = JSON.parse(
      window.localStorage.getItem("pocketlibrary.mock.reading") ?? "{}",
    ) as Record<string, { locator: string | null; progress: number }>;
    return stored["1"];
  });
  expect(before?.locator).toContain("epubcfi");
  const savedPercent = Math.round((before?.progress ?? 0) * 100);

  // Leave the reader and listen for a tick. The voice's millisecond must not
  // overwrite the reader's document.
  await page.getByTestId("reader-pull").click();
  await page.getByTestId("reader-shelf").click();
  await expect(page.getByTestId("reader")).toHaveCount(0);
  await openDetail(page);
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await advance(page, 11_000);
  await page.getByTestId("listen-back").click();

  const after = await page.evaluate(() => {
    const stored = JSON.parse(
      window.localStorage.getItem("pocketlibrary.mock.reading") ?? "{}",
    ) as Record<
      string,
      { locator: string | null; audioPositionMs?: number | null }
    >;
    return stored["1"];
  });
  expect(after?.locator).toBe(before?.locator);
  expect(after?.audioPositionMs).toBeGreaterThanOrEqual(11_000);

  await openReader(page);
  await expect.poll(() => percent(page)).toBe(savedPercent);
});

test("a paused queue says so instead of claiming it is waiting", async ({
  page,
}) => {
  await boot(page, {
    alignQueue: { paused: true, pending: 2 },
  });
  await openDetail(page);

  const line = page.getByTestId("detail-align-status");
  await expect(line).toHaveAttribute("data-state", "paused");
  await expect(line).toContainText("Alignment is paused");
  await expect(page.getByTestId("detail-align-resume")).toBeVisible();
});

test("the Flip shows the window in flight with its honest countdown", async ({
  page,
}) => {
  await boot(page, {
    alignQueue: {
      running: true,
      currentBookId: 1,
      currentChapter: null,
      stage: "transcribing",
      window: {
        startMs: 0,
        durationMs: 600_000,
        alignedMs: 40_000,
        etaMs: 30_000,
      },
    },
  });
  await openDetail(page);

  const line = page.getByTestId("detail-align-status");
  await expect(line).toHaveAttribute("data-state", "running");
  await expect(line).toContainText("Aligning your place · 0:40 of 10:00");
  await expect(line).toContainText("about 30s left");
});

test("a failed alignment says why, where the reader is looking", async ({
  page,
}) => {
  await boot(page, {
    alignQueue: {
      running: true,
      currentBookId: 1,
      stage: "preparing",
    },
  });
  await openDetail(page);
  await expect(page.getByTestId("detail-align-status")).toHaveAttribute(
    "data-state",
    "running",
  );

  // The worker reports the failure the way the shell does: the item stops and
  // an error lands in the queue. It used to be a log line only.
  await page.evaluate(() => {
    (
      window as unknown as {
        __POCKETLIBRARY_ALIGN__?: { fail: (message: string) => void };
      }
    ).__POCKETLIBRARY_ALIGN__?.fail(
      "This book is too large to read for alignment.",
    );
  });

  const line = page.getByTestId("detail-align-status");
  await expect(line).toHaveAttribute("data-state", "failed");
  await expect(line).toContainText(
    "Alignment stopped: This book is too large to read for alignment.",
  );
  await expect(page.getByTestId("detail-align-retry")).toBeVisible();

  // The reader says the same thing instead of a blank "until it is aligned".
  await openReader(page);
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "alignment stopped: This book is too large to read for alignment.",
  );
});

test("a window the map is missing is visible, not rounded away", async ({
  page,
}) => {
  await boot(page, {
    alignQueue: {
      owed: [
        {
          bookId: 1,
          chapterIndex: 0,
          window: { startMs: 600_000, durationMs: 600_000 },
          attempts: 2,
          dueInMs: 0,
          code: "decode failed",
          exhausted: true,
        },
      ],
    },
  });
  await openDetail(page);

  // The artifact is complete in this mock, but a window with no map is not
  // "aligned through the whole recording": the line names the hole.
  const line = page.getByTestId("detail-align-status");
  await expect(line).toHaveAttribute("data-state", "gap");
  await expect(line).toContainText("10:00–20:00");
  await expect(line).toContainText("could not be aligned");
  await expect(page.getByTestId("detail-align-retry")).toBeVisible();
});

test("Follow resumes when the next window's map arrives", async ({ page }) => {
  await boot(page, { alignment: FIRST_WINDOW });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");
  await expect(reader).toHaveAttribute("data-follow", "on");

  // Sentence by sentence through the window. The last confident sentence is
  // held through the window's tail, then the page stops at the audio edge.
  await advance(page, 9_000);
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("A book lay open");
  await expect(reader).toHaveAttribute("data-align", "ready");
  await advance(page, 11_000);
  await expect(reader).toHaveAttribute("data-align", "ahead");
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "end of the aligned text",
  );

  // The next window completes while the voice is at the edge. Follow may wait
  // for the map, but it must come back on its own and land on the new text,
  // not turn the page back to the old window.
  await grow(page, SECOND_WINDOW);
  await advance(page, 500);
  await expect(reader).toHaveAttribute("data-align", "ready");
  await expect(reader).toHaveAttribute("data-follow", "on");
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("By morning the rain");
  await expect.poll(() => currentSection(page)).toBe(1);
});

test("a deliberate scroll stays off when the next window arrives", async ({
  page,
}) => {
  await boot(page, { alignment: FIRST_WINDOW, mode: "scrolled" });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");
  await expect(reader).toHaveAttribute("data-follow", "on");

  // A real user scroll after the opening layout settles takes the page back.
  await page.waitForTimeout(700);
  let direction = 1;
  await expect
    .poll(async () => {
      await page.evaluate((step) => {
        const view = document.querySelector("foliate-view") as
          | (HTMLElement & {
              renderer?: { scrollBy(dx: number, dy: number): void };
            })
          | null;
        view?.renderer?.scrollBy(step, step);
      }, 700 * direction);
      direction = -direction;
      return reader.getAttribute("data-follow");
    })
    .toBe("off");
  expect(
    await page.evaluate(() =>
      window.localStorage.getItem("pocketlibrary.follow.1"),
    ),
  ).toBe("off");
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "Tap a sentence",
  );
  await expect
    .poll(() => followLog(page))
    .toEqual(expect.arrayContaining([expect.stringContaining("off: scrolled")]));

  // The voice reaches the edge, the next window completes, and that readiness
  // change must not switch Follow back on behind the listener's back.
  await advance(page, 20_000);
  await expect(reader).toHaveAttribute("data-align", "ahead");
  await grow(page, SECOND_WINDOW);
  await expect(reader).toHaveAttribute("data-align", "ready");
  await page.waitForTimeout(800);
  expect(await reader.getAttribute("data-follow")).toBe("off");
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "Tap a sentence",
  );
});

test("a seek back into aligned text brings the page with it", async ({
  page,
}) => {
  await boot(page, { alignment: ALIGNMENT });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");

  await advance(page, 22_000);
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("By morning the rain");
  await expect.poll(() => currentSection(page)).toBe(1);

  // A seek from the bar or the room, not a sentence tap: Follow is still on
  // and must chase the voice back into the first chapter.
  await seek(page, 1_000);
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("The lamp was lit");
  await expect.poll(() => currentSection(page)).toBe(0);
  await expect(reader).toHaveAttribute("data-follow", "on");
  expect(await playbackPosition(page)).toBe(1_000);
});

test("a repeated sentence follows the occurrence near the page", async ({
  page,
}) => {
  await boot(page, { alignment: REPEATED });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");

  // Reach chapter two and follow a sentence there first. The repeated words
  // then have two homes in the book; the page's own chapter must win.
  await advance(page, 21_000);
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("By morning the rain");
  await expect.poll(() => currentSection(page)).toBe(1);

  await advance(page, 4_000);
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("and the house");
  await expect.poll(() => currentSection(page)).toBe(1);
  await expect(reader).toHaveAttribute("data-follow", "on");
});

test("an overlapping next window lights the sentence the old tail lacks", async ({
  page,
}) => {
  await boot(page, { alignment: OVERLAP });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");

  // The first entry's text ends at 12s, but its audio range runs to 20s and
  // the next entry starts at 12s. At 14s both ranges cover the Position; only
  // the next entry has a sentence there, so it must win and Follow must move.
  await advance(page, 14_000);
  await expect(reader).toHaveAttribute("data-align", "ready");
  await expect(reader).toHaveAttribute("data-follow", "on");
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("Outside, the street shone");
  await expect.poll(() => currentSection(page)).toBe(0);
});

test("a delayed scroll from Follow's own jump does not switch it off", async ({
  page,
}) => {
  // A phone log showed "on: toggled" and, two seconds later, "off: scrolled":
  // Follow's own jump reached the container after the guard window, which read
  // as the listener taking the page back. The page was still on the sentence
  // Follow painted, so it was not a takeover.
  await boot(page, { alignment: ALIGNMENT });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");
  await expect(reader).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });

  // Wait out the guard, then replay a late scroll that does not move the page.
  await page.waitForTimeout(900);
  await page.evaluate(() => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & { renderer?: HTMLElement })
      | null;
    view?.renderer?.dispatchEvent(new Event("scroll"));
  });
  await page.waitForTimeout(400);
  expect(await reader.getAttribute("data-follow")).toBe("on");
  await expect
    .poll(() => followLog(page))
    .not.toEqual(
      expect.arrayContaining([expect.stringContaining("off: scrolled")]),
    );

  // The voice still moves the page after that scroll.
  await advance(page, 5_000);
  await expect
    .poll(() => reader.getAttribute("data-spoken"))
    .toContain("It stood at the corner");
});

test("a scroll that leaves the painted sentence still stops Follow", async ({
  page,
}) => {
  // The other side of the same rule: a real takeover moves the page off the
  // sentence, and Follow must still stop for it.
  await boot(page, { alignment: ALIGNMENT, mode: "scrolled" });
  await startListening(page);
  await openReader(page);
  const reader = page.getByTestId("reader");
  await expect(reader).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  await page.waitForTimeout(900);

  let direction = 1;
  await expect
    .poll(async () => {
      await scrollReader(page, 2_000 * direction);
      direction = -direction;
      return reader.getAttribute("data-follow");
    })
    .toBe("off");
  await expect(page.getByTestId("reader-follow-note")).toContainText(
    "Tap a sentence",
  );
});
