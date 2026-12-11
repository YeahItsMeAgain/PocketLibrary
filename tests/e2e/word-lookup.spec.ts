import { expect, test, type Page } from "@playwright/test";

import type { Book, Narration } from "../../src/platform";

const BOOK: Book = {
  id: 1,
  contentHash: "word-lookup-hash",
  format: "epub",
  title: "The Lamplighter's Marginalia",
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
    { title: "Chapter Two", startMs: 20_000, durationMs: 40_000 },
  ],
};

async function boot(page: Page, withNarration = false) {
  await page.addInitScript(
    ({ book, narration }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        bookFiles: { [book.id]: "/test-assets/sample.epub" },
        narrations: narration ? [narration] : [],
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
    },
    { book: BOOK, narration: withNarration ? NARRATION : null },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
}

async function openReader(page: Page) {
  await page.getByTestId("spine").first().click();
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 15_000,
  });
}

/** Select `text` (first occurrence) inside foliate's iframe. */
async function selectText(page: Page, text: string) {
  await page.evaluate((needle) => {
    const view = document.querySelector("foliate-view") as unknown as {
      renderer: { getContents(): Array<{ doc: Document }> };
    };
    const doc = view.renderer.getContents()[0]?.doc;
    if (!doc) throw new Error("reader iframe is not loaded");
    const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
    let node: Node | null;
    while ((node = walker.nextNode())) {
      const value = node.nodeValue ?? "";
      const index = value.toLowerCase().indexOf(needle.toLowerCase());
      if (index < 0) continue;
      const range = doc.createRange();
      range.setStart(node, index);
      range.setEnd(node, index + needle.length);
      const selection = doc.defaultView?.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(range);
      doc.dispatchEvent(new Event("selectionchange"));
      return;
    }
    throw new Error(`text not found in reader: ${needle}`);
  }, text);
  await expect(page.getByTestId("reader-selection-popover")).toBeVisible();
}

async function playbackStatus(page: Page): Promise<string> {
  return page.evaluate(() => {
    const hook = (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { state: () => { status: string } };
      }
    ).__POCKETLIBRARY_PLAYBACK__;
    return hook?.state().status ?? "missing";
  });
}

test("a selected word opens its offline definition with the book sentence", async ({
  page,
}) => {
  await boot(page);
  await openReader(page);

  await selectText(page, "lamp");
  const define = page.getByTestId("reader-define-selection");
  await expect(define).toBeEnabled();
  // The Define action must not squeeze the highlight swatches: they keep
  // their full 36px circles on their own row above the action row.
  const swatchBox = await page
    .getByTestId("reader-highlight-brass")
    .boundingBox();
  expect(swatchBox?.width).toBeGreaterThanOrEqual(34);
  await define.click();

  const sheet = page.getByTestId("reader-define-sheet");
  await expect(sheet).toBeVisible();
  await expect(sheet).toContainText("lamp");
  await expect(page.getByTestId("reader-define-sentence")).toContainText(
    "The lamp was lit before the rain began.",
  );
  await expect(page.getByTestId("reader-define-simple")).toContainText(
    "A device that produces light.",
  );
  await expect(page.getByTestId("reader-define-sense")).toHaveCount(2);
  await expect(sheet).toContainText("Offline");

  await page.getByTestId("reader-define-close").click();
  await expect(sheet).toHaveCount(0);
});

test("a phrase selection leaves Define disabled", async ({ page }) => {
  await boot(page);
  await openReader(page);

  await selectText(page, "The lamp");
  await expect(page.getByTestId("reader-define-selection")).toBeDisabled();
});

test("a word only the online dictionary knows is tagged online", async ({
  page,
}) => {
  await boot(page);
  await openReader(page);

  await selectText(page, "draught");
  await page.getByTestId("reader-define-selection").click();

  const sheet = page.getByTestId("reader-define-sheet");
  await expect(sheet).toBeVisible();
  await expect(sheet).toContainText("draught");
  await expect(sheet).toContainText("/drɑːft/");
  await expect(sheet).toContainText("Online");
  await expect(page.getByTestId("reader-define-sense")).toContainText(
    "current of air",
  );
});

test("an unknown word reports not found instead of inventing a definition", async ({
  page,
}) => {
  await boot(page);
  await openReader(page);

  await selectText(page, "counsel");
  await page.getByTestId("reader-define-selection").click();

  await expect(page.getByTestId("reader-define-miss")).toContainText(
    "No definition found for “counsel”",
  );
});

test("opening a definition pauses the narration and closing leaves it paused", async ({
  page,
}) => {
  await boot(page, true);
  await page.getByTestId("spine").first().click();
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await expect.poll(() => playbackStatus(page)).toBe("playing");
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 15_000,
  });
  await expect.poll(() => playbackStatus(page)).toBe("playing");

  await selectText(page, "lamp");
  await page.getByTestId("reader-define-selection").click();
  await expect(page.getByTestId("reader-define-sheet")).toBeVisible();
  await expect.poll(() => playbackStatus(page)).toBe("paused");

  await page.getByTestId("reader-define-close").click();
  await expect(page.getByTestId("reader-define-sheet")).toHaveCount(0);
  await expect.poll(() => playbackStatus(page)).toBe("paused");
});
