import { expect, test, type Page } from "@playwright/test";

import type { Book } from "../../src/platform";

/**
 * An AudiobookBay acquisition keeps the jacket the post printed: the shelf
 * paints its spine from that image and the Flip shows the same Book cover.
 * The core stores the bytes at import; this guards the two surfaces that read
 * them.
 */

const COVER = `data:image/svg+xml;utf8,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="499">' +
    '<rect width="320" height="499" fill="#1d5c46"/>' +
    '<rect x="18" y="18" width="284" height="463" fill="none" stroke="#d8b978" stroke-width="3"/>' +
    "</svg>",
)}`;

function audioBook(): Book {
  return {
    id: 1,
    contentHash: "audiobookbay-cover",
    format: "audio",
    title: "The Whisper Man",
    authors: ["Alex North"],
    series: null,
    language: "English",
    description: null,
    publisher: null,
    publishedDate: null,
    identifier: null,
    pageCount: null,
    addedAt: 1,
    shelfId: 1,
    slotIndex: 0,
    readingStatus: "unread",
    labels: [],
    spineStyle: "art",
  };
}

async function boot(page: Page): Promise<void> {
  await page.addInitScript(
    ({ books, coverDataUrl }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books,
        shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
        enrichment: { mode: "off" },
        coverDataUrl,
      };
      window.localStorage.setItem("pocketlibrary.dragHintSeen", "1");
    },
    { books: [audioBook()], coverDataUrl: COVER },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine")).toHaveCount(1);
}

test("the shelf and the Flip use the audiobook's acquisition jacket", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await boot(page);

  // The spine is painted from the Book's cover, not the cloth fallback.
  const spine = page.getByTestId("spine").first();
  await expect(spine).toHaveClass(/has-generated/, { timeout: 15_000 });
  const generated = page.getByTestId("spine-generated").first();
  await expect(generated).toHaveAttribute("src", /^data:image\//);

  await spine.click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await expect(page.getByTestId("detail-cover")).toHaveAttribute("src", COVER);
});
