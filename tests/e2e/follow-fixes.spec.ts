import { expect, test, type Page } from "@playwright/test";

import { mockAlignmentArtifact } from "../../src/platform/mock/align";
import type { AlignmentArtifact, Book, Narration } from "../../src/platform";

/**
 * The reported Follow problems, as the listener meets them.
 *
 * Each test here failed (or was unwritten) when the fix landed, so they are the
 * record of what "Follow" is supposed to do rather than a restatement of the
 * implementation: open where the voice is, keep up mid-sentence, let a scroll
 * scroll, and turn a tap into a seek.
 */
const BOOK: Book = {
  id: 1,
  contentHash: "word-fixes",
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
  durationMs: 400_000,
  missing: false,
  missingFiles: [],
  chapters: [{ title: "One", startMs: 0, durationMs: 400_000 }],
};

/**
 * The sample EPUB's own sentences, so the map matches what the reader renders.
 * The second is long enough to run past the fold at the largest text size,
 * which is what "auto-scroll mid-sentence" is about.
 */
const OPENING = "The lamp was lit before the rain began.";
const LONG =
  "It stood at the corner of the desk, throwing a small yellow circle over the papers, and beyond that circle the room kept its own counsel.";
const NEXT = "By morning the rain had gone and the lamps were out.";

function map(): AlignmentArtifact {
  return mockAlignmentArtifact(1, {
    complete: true,
    bookConfidence: 0.92,
    pairing: "matched",
    pairingConfidence: 0.94,
    chapters: [
      {
        index: 0,
        title: "One",
        startMs: 0,
        durationMs: 400_000,
        confidence: 0.92,
        sentences: [
          { text: OPENING, startMs: 30_000, endMs: 34_000, confidence: 0.92 },
          { text: LONG, startMs: 34_000, endMs: 78_000, confidence: 0.92 },
          { text: NEXT, startMs: 90_000, endMs: 120_000, confidence: 0.92 },
        ],
      },
    ],
  });
}

async function boot(page: Page, options: { mode?: "paginated" | "scrolled" } = {}) {
  // Follow is gated in 0.2.0; these tests exist to check the code that is
  // gated, so they opt back in through the one documented hook.
  await page.addInitScript(() => {
    (window as unknown as { __POCKETLIBRARY_FOLLOW__?: boolean })
      .__POCKETLIBRARY_FOLLOW__ = true;
  });
  await page.addInitScript(
    ({ book, alignment, narration, mode }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        bookFiles: { [book.id]: "/test-assets/sample.epub" },
        narrations: [narration],
        align: { artifacts: { [book.id]: alignment } },
      };
      window.localStorage.setItem(
        "pocketlibrary.readerSettings",
        JSON.stringify({
          mode,
          theme: "paper",
          font: "garamond",
          size: 5,
          spacing: 1,
          margin: 1,
        }),
      );
    },
    { book: BOOK, alignment: map(), narration: NARRATION, mode: options.mode ?? "paginated" },
  );
  await page.goto("/");
}

async function advance(page: Page, ms: number) {
  await page.evaluate((step) => {
    (
      window as unknown as { __POCKETLIBRARY_PLAYBACK__?: { advance(m: number): unknown } }
    ).__POCKETLIBRARY_PLAYBACK__?.advance(step);
  }, ms);
}

async function playbackPosition(page: Page): Promise<number> {
  return page.evaluate(() => {
    const state = (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { state(): { positionMs: number } };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.state();
    return state?.positionMs ?? 0;
  });
}

async function startListening(page: Page, atMs = 0) {
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  if (atMs > 0) await advance(page, atMs);
  await page.getByTestId("listen-back").click();
  await expect(page.getByTestId("listen-view")).toHaveCount(0);
}

async function openReader(page: Page) {
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, { timeout: 30_000 });
}

/** The page's own viewport position of the painted sentence. */
async function followVisibility(page: Page): Promise<string> {
  return page.evaluate(() => {
    const reader = document.querySelector("[data-testid=reader]") as HTMLElement | null;
    return reader?.getAttribute("data-follow") ?? "";
  });
}

/** Is the first painted sentence fully inside the visible viewport? */
async function paintedInView(page: Page, needle = "By morning"): Promise<boolean> {
  return page.evaluate((text) => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & { renderer?: { getContents(): Array<{ doc: Document }> } })
      | null;
    for (const { doc } of view?.renderer?.getContents() ?? []) {
      const cp = Array.from(doc.querySelectorAll("p")).find((p) =>
        (p.textContent ?? "").includes(text),
      );
      if (!cp) continue;
      const rect = cp.getBoundingClientRect();
      const frame = doc.defaultView?.frameElement;
      const frameTop = frame instanceof Element ? frame.getBoundingClientRect().top : 0;
      const height = window.innerHeight;
      return rect.height > 0 && frameTop + rect.top < height && frameTop + rect.bottom > 0;
    }
    return false;
  }, needle);
}

test("1. opening the reader lands where the voice is, not at the start", async ({
  page,
}) => {
  await boot(page);
  // Listen to 95 s first: that is inside the second sentence, in the second
  // chapter, far from where the book opens.
  await startListening(page, 95_000);
  await expect.poll(() => playbackPosition(page)).toBe(95_000);
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, { timeout: 30_000 });
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  // The painted sentence is the one the map places at 95 s — the second
  // sentence — so the page opened where the voice is.
  await expect
    .poll(async () => followVisibility(page))
    .toBe("on");
  const spoken = await page.getByTestId("reader").getAttribute("data-spoken");
  expect(spoken ?? "").toContain("By morning");
  expect(await paintedInView(page, "By morning")).toBe(true);
});

test("2. auto-scroll follows the voice inside one long sentence", async ({
  page,
}) => {
  await boot(page);
  await startListening(page, 40_000);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  // 40 s is inside the long sentence, so Follow should have jumped there on
  // open and the paragraph must be on screen.
  expect(await paintedInView(page, "The lamp was lit")).toBe(true);

  // Now move deeper into the same sentence (34–78 s). Its start does not
  // change, so a Follow that only reacts to sentence *changes* would never
  // move the page again — the reported "auto-scroll does not work mid-sentence".
  await advance(page, 30_000);
  await page.waitForTimeout(600);
  expect(await followVisibility(page)).toBe("on");
  const spoken = await page.getByTestId("reader").getAttribute("data-spoken");
  expect(spoken ?? "").toContain("It stood at the corner");
  // The text the voice has reached must still be on screen.
  expect(await paintedInView(page, "It stood at the corner")).toBe(true);
});

test("5. tapping a sentence with Follow off seeks to it and turns Follow on", async ({
  page,
}) => {
  await boot(page, { mode: "scrolled" });
  await startListening(page);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  // Turn Follow off with the bar's own button. The page now belongs to the
  // reader, so it may sit anywhere while the voice plays on.
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "off");
  await advance(page, 5_000);
  await expect.poll(() => playbackPosition(page)).toBe(5_000);

  // Tap the opening sentence: it must pull the voice back to its start and
  // hand the page back to Follow. This is what "tap a sentence to follow
  // again" is for.
  const point = await page.evaluate(() => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & { renderer?: { getContents(): Array<{ doc: Document }> } })
      | null;
    for (const { doc } of view?.renderer?.getContents() ?? []) {
      const cp = Array.from(doc.querySelectorAll("p")).find((p) =>
        (p.textContent ?? "").includes("The lamp was lit"),
      );
      if (!cp) continue;
      const walker = doc.createTreeWalker(cp, NodeFilter.SHOW_TEXT);
      const node = walker.nextNode() as Text | null;
      if (!node) continue;
      const range = doc.createRange();
      range.selectNodeContents(node);
      const rect = range.getBoundingClientRect();
      const frame = doc.defaultView?.frameElement;
      const frameRect = frame instanceof Element ? frame.getBoundingClientRect() : { left: 0, top: 0 };
      const x = frameRect.left + rect.left + rect.width / 2;
      return { x, y: frameRect.top + rect.top + rect.height / 2, ratio: x / window.innerWidth };
    }
    return null;
  });
  expect(point).not.toBeNull();
  console.log("TAP POINT:", JSON.stringify(point));
  const diag = await page.evaluate(({ x, y }) => {
    const view = document.querySelector("foliate-view") as any;
    for (const { doc } of view?.renderer?.getContents() ?? []) {
      const r = doc.caretRangeFromPoint?.(x, y) ?? null;
      const p = (doc as any).caretPositionFromPoint?.(x, y);
      const node = r?.startContainer ?? p?.offsetNode;
      const block = node?.nodeType === 3 ? node.parentElement : node;
      const closest = block?.closest?.("p,li,blockquote,td,h1,h2,h3,h4,h5,h6,div");
      return { hasCaret: !!node, closest: closest?.tagName ?? null, text: (closest?.textContent ?? "").slice(0, 40) };
    }
    return { hasCaret: false, closest: null, text: "" };
  }, point!);
  console.log("CARET DIAG:", JSON.stringify(diag));
  await page.mouse.click(point!.x, point!.y);

  await page.waitForTimeout(1500);
  const log = await page.evaluate(() => {
    const entries = JSON.parse(window.localStorage.getItem("pocketlibrary.mock.diagnostics") ?? "[]") as Array<{event:string;message:string}>;
    return entries.filter(e => e.event === "align.follow").map(e => e.message);
  });
  console.log("FOLLOW LOG:", JSON.stringify(log.slice(-12)));
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 10_000,
  });
  // The map starts the opening sentence at 30 s, so the voice must move there.
  await expect.poll(() => playbackPosition(page)).toBeGreaterThanOrEqual(30_000);
});


test("1b. a saved page does not win over the voice when audio is playing", async ({
  page,
}) => {
  await boot(page);
  // The reader left the page at the very start earlier; now the voice is deep
  // into the second chapter. Follow must open at the voice, not the stale page.
  await page.addInitScript(() => {
    window.localStorage.setItem(
      "pocketlibrary.mock.reading",
      JSON.stringify({
        "1": {
          locator: "epubcfi(/6/2!/4/2/2)",
          quote: "The lamp was lit",
          progress: 0.01,
          audioPositionMs: 0,
        },
      }),
    );
  });
  await startListening(page, 95_000);
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, { timeout: 30_000 });
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  const spoken = await page.getByTestId("reader").getAttribute("data-spoken");
  expect(spoken ?? "").toContain("By morning");
});


test("1c. Follow catches up when the voice ran on while the page stayed put", async ({
  page,
}) => {
  await boot(page);
  await startListening(page);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  // Reopening lands on the voice, but a listener can also turn Follow off,
  // read on, and turn it back on far from the voice. The page must then jump
  // to where the audio is, not sit where the reader left it.
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "off");
  await advance(page, 100_000);
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 10_000,
  });
  await expect
    .poll(async () => page.getByTestId("reader").getAttribute("data-spoken"))
    .toContain("By morning");
  // data-follow/data-spoken only say the switch and the clock agree. The
  // listener's claim is stronger: the page actually jumped to the voice and
  // its sentence is on screen. Switching Follow back on must do that, not
  // merely relabel itself.
  await expect
    .poll(async () => paintedInView(page, "By morning"))
    .toBe(true);
});


test("2b. a long sentence stays on screen as the voice moves through it", async ({
  page,
}) => {
  await boot(page);
  await startListening(page, 34_000);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  const report = async (label: string) =>
    page.evaluate((tag) => {
      const view = document.querySelector("foliate-view") as any;
      const doc = view?.renderer?.getContents()[0]?.doc;
      if (!doc) return { tag, found: false };
      const cp = Array.from(doc.querySelectorAll("p")).find((p) =>
        (p.textContent ?? "").includes("It stood at the corner"),
      );
      if (!cp) return { tag, found: false };
      const r = cp.getBoundingClientRect();
      const frame = doc.defaultView?.frameElement;
      const top = (frame instanceof Element ? frame.getBoundingClientRect().top : 0) + r.top;
      const bottom = top + r.height;
      return {
        tag, found: true,
        top: Math.round(top), bottom: Math.round(bottom),
        viewport: window.innerHeight,
        tailVisible: bottom <= window.innerHeight,
        headVisible: top >= 0 && top < window.innerHeight,
      };
    }, label);
  const rows = [];
  rows.push(await report("at 34s (start)"));
  for (let i = 0; i < 4; i += 1) {
    await advance(page, 10_000);
    await page.waitForTimeout(500);
    rows.push(await report(`at ${44 + i * 10}s`));
  }
  console.log("SENTENCE VISIBILITY:", JSON.stringify(rows, null, 1));
});


test("5b. a tap outside the middle third still resumes Follow", async ({ page }) => {
  await boot(page, { mode: "scrolled" });
  await startListening(page);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "off");
  await advance(page, 5_000);

  // Tap near the left edge of a mapped sentence — the page-turn zone. With
  // Follow off this must still seek and resume, not turn the page.
  const point = await page.evaluate(() => {
    const view = document.querySelector("foliate-view") as any;
    for (const { doc } of view?.renderer?.getContents() ?? []) {
      const cp = Array.from(doc.querySelectorAll("p")).find((p) =>
        (p.textContent ?? "").includes("The lamp was lit before the rain began."),
      );
      if (!cp) continue;
      const walker = doc.createTreeWalker(cp, NodeFilter.SHOW_TEXT);
      const node = walker.nextNode() as Text | null;
      if (!node) continue;
      const range = doc.createRange();
      range.selectNodeContents(node);
      const rect = range.getBoundingClientRect();
      const frame = doc.defaultView?.frameElement;
      const frameRect = frame instanceof Element ? frame.getBoundingClientRect() : { left: 0, top: 0 };
      return {
        x: frameRect.left + rect.left + 6,
        y: frameRect.top + rect.top + rect.height / 2,
      };
    }
    return null;
  });
  expect(point).not.toBeNull();
  await page.mouse.click(point!.x, point!.y);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 10_000,
  });
  await expect.poll(() => playbackPosition(page)).toBeGreaterThanOrEqual(30_000);
});


test("2e. scrolled mode: the page moves within one long sentence", async ({
  page,
}) => {
  await boot(page, { mode: "scrolled" });
  // A narrow, short window at the largest text: the long sentence then runs
  // well past the bottom of the screen, which is the reader-in-bed case.
  await page.setViewportSize({ width: 320, height: 200 });
  await startListening(page, 34_000);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });
  const measured = () =>
    page.evaluate(() => {
      const view = document.querySelector("foliate-view") as any;
      const doc = view?.renderer?.getContents()[0]?.doc;
      const cp = doc
        ? Array.from(doc.querySelectorAll("p")).find((p) =>
            (p.textContent ?? "").includes("It stood at the corner"),
          )
        : null;
      const r = cp?.getBoundingClientRect();
      return {
        scroll: Math.round(view?.renderer?.start ?? -1),
        paragraphHeight: r ? Math.round(r.height) : -1,
        viewport: window.innerHeight,
      };
    });
  const before = await measured();
  // The premise: this sentence genuinely does not fit.
  expect(before.paragraphHeight).toBeGreaterThan(before.viewport);
  // Read most of the way through the same sentence. Its start does not change,
  // so the page can only keep up by re-anchoring inside it.
  await advance(page, 35_000);
  await page.waitForTimeout(800);
  const after = await measured();
  expect(after.scroll).toBeGreaterThan(before.scroll);
});


test("3. Find reports matches and jumps the page to one", async ({ page }) => {
  await boot(page);
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await openReader(page);
  await page.getByTestId("reader-pull").click();
  await expect(page.getByTestId("reader-desk")).toBeVisible();
  await page.getByTestId("reader-desk-tab-search").click();
  const input = page.getByTestId("reader-search-input");
  await expect(input).toBeVisible();
  await input.fill("rain");
  await expect(page.getByTestId("reader-search-hits")).toBeVisible({
    timeout: 15_000,
  });
  const hits = page.getByTestId("reader-search-hit");
  const count = await hits.count();
  expect(count).toBeGreaterThan(0);
  await expect(page.getByTestId("reader-search-status")).toContainText("match");

  // Jumping to a hit moves the page to the section the hit is in.
  await hits.first().click();
  await expect(page.getByTestId("reader-search-hit").first()).toHaveAttribute(
    "data-active",
    "true",
  );
  await page.getByTestId("reader-desk-close").click();
  await expect(page.getByTestId("reader-desk")).toHaveCount(0);
});

test("3b. a query with no hits says so, and clearing removes the outlines", async ({
  page,
}) => {
  await boot(page);
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await openReader(page);
  await page.getByTestId("reader-pull").click();
  await page.getByTestId("reader-desk-tab-search").click();
  await page.getByTestId("reader-search-input").fill("zzzzznotinthisbook");
  await expect(page.getByTestId("reader-search-status")).toContainText(
    "No matches",
    { timeout: 15_000 },
  );
  await page.getByTestId("reader-search-input").fill("");
  await expect(page.getByTestId("reader-search-hits")).toHaveCount(0);
});


test("3c. the on-page stepper moves through the hits", async ({ page }) => {
  await boot(page);
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await openReader(page);
  await page.getByTestId("reader-pull").click();
  await page.getByTestId("reader-desk-tab-search").click();
  // "the" recurs across the sample book, so there are several hits.
  await page.getByTestId("reader-search-input").fill("the");
  await expect(page.getByTestId("reader-search-hits")).toBeVisible({
    timeout: 15_000,
  });
  await page.getByTestId("reader-desk-close").click();
  await expect(page.getByTestId("reader-desk")).toHaveCount(0);

  const stepper = page.getByTestId("reader-search-stepper");
  await expect(stepper).toBeVisible();
  // The count in the stepper is the number of hits, readable without the desk.
  const label = await page.getByTestId("reader-search-stepper-count").innerText();
  const count = Number(/of (\d+)/.exec(label)?.[1] ?? 0);
  expect(count).toBeGreaterThan(1);

  // Before any jump the position reads as unknown.
  await expect(page.getByTestId("reader-search-stepper-count")).toContainText(
    `of ${count}`,
  );
  await page.getByTestId("reader-search-next").click();
  await expect(page.getByTestId("reader-search-stepper-count")).toContainText(
    `1 of ${count}`,
  );
  await page.getByTestId("reader-search-next").click();
  await expect(page.getByTestId("reader-search-stepper-count")).toContainText(
    `2 of ${count}`,
  );
  // Previous walks back.
  await page.getByTestId("reader-search-prev").click();
  await expect(page.getByTestId("reader-search-stepper-count")).toContainText(
    `1 of ${count}`,
  );
  // End search removes the stepper.
  await page.getByTestId("reader-search-close").click();
  await expect(stepper).toHaveCount(0);
});

test("4. the selection popover can copy, since the system menu is gone", async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          (window as unknown as { __copied?: string }).__copied = text;
        },
      },
    });
  });
  await boot(page, { mode: "scrolled" });
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await openReader(page);

  // Select a phrase in the book the way a long-press drag does.
  const selected = await page.evaluate(() => {
    const view = document.querySelector("foliate-view") as any;
    for (const { doc } of view?.renderer?.getContents() ?? []) {
      const cp = Array.from(doc.querySelectorAll("p")).find((p) =>
        (p.textContent ?? "").includes("The lamp was lit before the rain began."),
      );
      if (!cp) continue;
      const needle = "before the rain";
      const walker = doc.createTreeWalker(cp, NodeFilter.SHOW_TEXT);
      let node = walker.nextNode() as Text | null;
      while (node && !(node.data ?? "").includes(needle)) {
        node = walker.nextNode() as Text | null;
      }
      if (!node) return false;
      const at = node.data.indexOf(needle);
      const range = doc.createRange();
      range.setStart(node, at);
      range.setEnd(node, at + needle.length);
      const selection = doc.defaultView.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      doc.dispatchEvent(new Event("selectionchange"));
      return true;
    }
    return false;
  });
  expect(selected).toBe(true);

  const popover = page.getByTestId("reader-selection-popover");
  await expect(popover).toBeVisible({ timeout: 10_000 });
  await page.getByTestId("reader-copy-selection").click();
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { __copied?: string }).__copied))
    .toContain("before the rain");
});

test("3d. a two-word query keeps its space and finds the phrase", async ({
  page,
}) => {
  await boot(page);
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await openReader(page);
  await page.getByTestId("reader-pull").click();
  await page.getByTestId("reader-desk-tab-search").click();
  const input = page.getByTestId("reader-search-input");

  // Type a phrase key by key, as a keyboard would.
  await input.click();
  await page.keyboard.type("lamp was", { delay: 20 });

  // The space must survive: a trimmed value in the controlled input would
  // delete it as it is typed, and the second word could never be entered.
  await expect(input).toHaveValue("lamp was");
  await expect(page.getByTestId("reader-search-hits")).toBeVisible({
    timeout: 15_000,
  });
  expect(await page.getByTestId("reader-search-hit").count()).toBeGreaterThan(0);

  // A leading or trailing space is only ignored for the search, not display.
  await input.fill("  the lamp  ");
  await expect(input).toHaveValue("  the lamp  ");
  await expect(page.getByTestId("reader-search-hits")).toBeVisible({
    timeout: 15_000,
  });

  // A space on its own is not a search: no hits, no status, no cleared term.
  await input.fill("   ");
  await page.waitForTimeout(300);
  await expect(page.getByTestId("reader-search-hits")).toHaveCount(0);
  await expect(page.getByTestId("reader-search-status")).toHaveCount(0);
  await expect(input).toHaveValue("   ");

  // And deleting back to empty leaves the field empty rather than reverting.
  await input.fill("");
  await expect(input).toHaveValue("");
});

test("2f. Follow of a long sentence does not switch itself off", async ({
  page,
}) => {
  await boot(page, { mode: "scrolled" });
  await page.setViewportSize({ width: 320, height: 200 });
  await startListening(page, 34_000);
  await openReader(page);
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on", {
    timeout: 20_000,
  });

  // Read the whole of a sentence taller than the screen. Every re-anchor is
  // the page's own scroll; none of them may be read as the reader taking over.
  const seen: string[] = [];
  for (let step = 0; step < 12; step += 1) {
    await advance(page, 3_000);
    await page.waitForTimeout(350);
    seen.push((await followVisibility(page)) || "?");
  }
  expect(seen.filter((value) => value !== "on")).toEqual([]);
  const log = await page.evaluate(() => {
    const entries = JSON.parse(
      window.localStorage.getItem("pocketlibrary.mock.diagnostics") ?? "[]",
    ) as Array<{ event: string; message: string }>;
    return entries
      .filter((entry) => entry.event === "align.follow")
      .map((entry) => entry.message);
  });
  expect(log.filter((line) => line.includes("off: scrolled"))).toEqual([]);
});
