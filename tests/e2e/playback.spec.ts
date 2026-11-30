import { expect, test, type Page } from "@playwright/test";

import type { Book, Narration } from "../../src/platform";

function audioBook(id: number, title: string): Book {
  return {
    id,
    contentHash: `hash-${id}`,
    format: "audio",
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
    labels: [],
  };
}

const NARRATION: Narration = {
  bookId: 1,
  shape: "m4b",
  durationMs: 5_400_000,
  missing: false,
  missingFiles: [],
  chapters: [],
};

async function boot(page: Page) {
  await page.addInitScript(
    ({ books, narration }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books,
        shelves: [{ id: 1, ordinal: 0, capacity: 12 }],
        narrations: [narration],
      };
    },
    { books: [audioBook(1, "The Dispossessed")], narration: NARRATION },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(1);
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

// The browser mock replaces the native service, so this covers the seam and
// the room's transport only. Screen-off playback is a device test.
test("Listen opens the room and its transport starts, pauses and resumes", async ({
  page,
}) => {
  await boot(page);

  const listen = page.getByTestId("detail-listen");
  await expect(listen).toContainText("Listen");
  await listen.click();

  const toggle = page.getByTestId("listen-toggle");
  await expect(page.getByTestId("listen-view")).toBeVisible();
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");
  await expect(toggle).toHaveAttribute("aria-label", "Pause");

  await toggle.click();
  await expect(page.getByTestId("listen-status")).toHaveText("Paused");
  await expect(toggle).toHaveAttribute("aria-label", "Play");

  await toggle.click();
  await expect(page.getByTestId("listen-status")).toHaveText("Playing");
});
