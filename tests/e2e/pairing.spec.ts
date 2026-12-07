import { expect, test, type Page } from "@playwright/test";

import type { Book, Label, Narration } from "../../src/platform";

function book(
  id: number,
  format: Book["format"],
  title: string,
  labels: Label[] = [],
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
    shelfId: 1,
    slotIndex: id - 1,
    readingStatus: "unread",
    labels,
  };
}

const NARRATION: Narration = {
  bookId: 2,
  shape: "m4b",
  durationMs: 5_400_000,
  missing: false,
  missingFiles: [],
  chapters: [],
};

interface BootOptions {
  narration?: Narration;
  openIndex?: number;
  config?: Record<string, unknown>;
}

async function boot(page: Page, books: Book[], options: BootOptions = {}) {
  const { narration = NARRATION, openIndex = 0, config = {} } = options;
  await page.addInitScript(
    ({ nextBooks, nextNarration, extra }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        ...extra,
        state: "ready",
        folderName: "PocketLibrary",
        books: nextBooks,
        shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
        narrations: [nextNarration],
        enrichment: { mode: "off" },
      };
    },
    { nextBooks: books, nextNarration: narration, extra: config },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(books.length);
  await page.getByTestId("spine").nth(openIndex).click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

test("a paired Book offers one way in, and Unpair splits the rows again", async ({
  page,
}) => {
  await boot(page, [
    book(1, "epub", "The Dispossessed"),
    book(2, "audio", "The Dispossessed"),
  ]);

  await page.getByTestId("detail-pair-narration").click();
  await page.getByTestId("detail-pair-choice").click();
  await expect(page.getByTestId("detail-pair-notice")).toContainText("Paired");
  await expect(page.getByTestId("detail-read")).toBeVisible();
  await expect(page.getByTestId("detail-listen")).toBeVisible();
  await expect(page.getByTestId("detail-listen")).toHaveClass(/is-secondary/);
  await expect(page.getByTestId("spine")).toHaveCount(1);

  await page.getByTestId("detail-unpair").click();
  await expect(page.getByTestId("detail-pair-notice")).toContainText(
    "Unpaired",
  );
  await expect(page.getByTestId("spine")).toHaveCount(2);
  await expect(page.getByTestId("detail-pair-narration")).toBeVisible();
});

test("pairing asks first when the audio row wears a label", async ({ page }) => {
  const label: Label = {
    id: 9,
    name: "To listen",
    colour: "#294735",
    createdAt: 1,
  };
  await boot(page, [
    book(1, "epub", "The Dispossessed"),
    book(2, "audio", "The Dispossessed", [label]),
  ]);

  await page.getByTestId("detail-pair-narration").click();
  await page.getByTestId("detail-pair-choice").click();
  await expect(page.getByTestId("detail-pair-confirm")).toBeVisible();
  await page.getByTestId("detail-pair-confirm-yes").click();
  await expect(page.getByTestId("detail-pair-notice")).toContainText("Paired");
  await expect(page.getByTestId("spine")).toHaveCount(1);
});


test("the Narration block sits above the fold at 390 by 844", async ({
  page,
}, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await boot(
    page,
    [book(1, "epub", "Ready Player One")],
    {
      narration: {
        bookId: 1,
        shape: "m4b",
        durationMs: 56_460_000,
        missing: true,
        missingFiles: ["ReadyPlayerOnePart1 ep6.m4b", "ReadyPlayerOnePart2 ep6.m4b"],
        chapters: [],
      },
    },
  );

  const block = page.getByTestId("detail-pairing");
  await expect(block).toBeVisible();
  await expect(block).toBeInViewport();
  const box = await block.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.y + box!.height).toBeLessThanOrEqual(844);
  await expect(page.getByTestId("detail-narration")).toContainText(
    "files are missing",
  );
  await expect(page.getByTestId("detail-missing-files")).toContainText(
    "ReadyPlayerOnePart1 ep6.m4b",
  );
  await page.screenshot({
    path: testInfo.outputPath("flip-390x844-narration.png"),
    fullPage: false,
  });
});

test("Connect an audiobook opens a picker with length and missing files", async ({
  page,
}) => {
  await boot(page, [
    book(1, "epub", "The Dispossessed"),
    book(2, "audio", "The Dispossessed"),
  ], {
    narration: { ...NARRATION, missing: true, missingFiles: ["voice.m4b"] },
  });

  await page.getByTestId("detail-pair-narration").click();
  const choice = page.getByTestId("detail-pair-choice");
  await expect(choice).toContainText("The Dispossessed");
  await expect(choice).toContainText("1h 30m");
  await expect(choice).toContainText("files missing");
});

test("an audio-only Book can connect the text", async ({ page }) => {
  await boot(
    page,
    [
      book(1, "epub", "The Dispossessed"),
      book(2, "audio", "The Dispossessed"),
    ],
    { openIndex: 1 },
  );

  await expect(page.getByTestId("detail-pair-text")).toBeVisible();
  await page.getByTestId("detail-pair-text").click();
  const choice = page.getByTestId("detail-pair-choice");
  await expect(choice).toContainText("The Dispossessed");
  await choice.click();
  await expect(page.getByTestId("book-detail")).toHaveCount(0);
  await expect(page.getByTestId("spine")).toHaveCount(1);
});

test("Look again relinks a narration whose files were found", async ({
  page,
}) => {
  await boot(
    page,
    [book(1, "epub", "Ready Player One")],
    {
      narration: {
        bookId: 1,
        shape: "m4b",
        durationMs: 56_460_000,
        missing: true,
        missingFiles: ["ReadyPlayerOnePart1 ep6.m4b"],
        chapters: [],
      },
      config: { relinkNarrations: [1] },
    },
  );

  await expect(page.getByTestId("detail-missing-files")).toContainText(
    "ReadyPlayerOnePart1 ep6.m4b",
  );
  await page.getByTestId("detail-look-again").click();
  await expect(page.getByTestId("detail-pair-notice")).toContainText(
    "Narration relinked",
  );
  await expect(page.getByTestId("detail-listen")).toBeEnabled();
  await expect(page.getByTestId("detail-narration")).toContainText(
    "Narration paired",
  );
});

test("a slow Book shows its plate opening, never an empty sheet", async ({
  page,
}) => {
  // The Flip used to render only its scrim until the whole batch of queries
  // answered, so a slow one left the reader staring at a dimmed shelf.
  await boot(page, [book(1, "epub", "The Dispossessed")], {
    config: { detailDelayMs: 900 },
  });
  await expect(
    page.getByTestId("book-detail").getByRole("heading", { name: "Opening…" }),
  ).toBeVisible();
  await expect(page.getByTestId("detail-title")).toHaveText(
    "The Dispossessed",
    { timeout: 5_000 },
  );
});
