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
  chapters: [],
};

async function boot(page: Page, books: Book[]) {
  await page.addInitScript(
    ({ nextBooks, narration }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: nextBooks,
        shelves: [{ id: 1, ordinal: 0, capacity: 12 }],
        narrations: [narration],
        enrichment: { mode: "off" },
      };
    },
    { nextBooks: books, narration: NARRATION },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(2);
  await page.getByTestId("spine").first().click();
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
  await expect(page.getByTestId("detail-pair-confirm")).toBeVisible();
  await page.getByTestId("detail-pair-confirm-yes").click();
  await expect(page.getByTestId("detail-pair-notice")).toContainText("Paired");
  await expect(page.getByTestId("spine")).toHaveCount(1);
});
