import { expect, test } from "@playwright/test";

import type { LibgenResult } from "../../src/platform";

async function boot(
  page: import("@playwright/test").Page,
  config: Record<string, unknown> = {},
) {
  await page.addInitScript((mock) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = {
      state: "ready",
      folderName: "PocketLibrary",
      books: [],
      ...mock,
    };
  }, config);
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await page.getByRole("button", { name: "Open navigation" }).click();
  const drawer = page.getByRole("dialog", { name: "Navigation" });
  await drawer.getByRole("button", { name: "Search" }).click();
  await expect(page.getByTestId("search-view")).toBeVisible();
}

async function searchAudio(page: import("@playwright/test").Page, term: string) {
  await page.getByTestId("search-advanced-toggle").click();
  await page.getByTestId("search-media").selectOption("audio");
  await page.getByTestId("search-query").fill(term);
  await page.getByTestId("search-submit").click();
}

function torrentRow(): LibgenResult {
  return {
    md5: "ipaudio:torrent-only",
    title: "A Torrented Narration",
    authors: ["Someone"],
    publisher: null,
    year: 2020,
    language: "English",
    pages: null,
    sizeText: "1 GB",
    sizeBytes: 1_000_000_000,
    extension: "torrent",
    fileId: null,
    coverUrl: null,
    source: "goldenaudiobooks.com",
    mirrors: [],
    media: "torrent",
    parts: [],
    infohash: "0123456789abcdef0123456789abcdef01234567",
  };
}

test("audio rows preview one at a time and stop when the sheet closes", async ({
  page,
}) => {
  await boot(page);
  await searchAudio(page, "Ready Player One");

  const toggles = page.getByTestId("preview-toggle");
  await expect(toggles).toHaveCount(2);
  await expect(toggles.first()).toHaveAttribute("data-state", "idle");
  await toggles.first().click();
  await expect(toggles.first()).toHaveAttribute("data-state", "playing");
  await expect(toggles.first()).toContainText("Stop preview");

  // Starting the second clip stops the first.
  await toggles.nth(1).click();
  await expect(toggles.nth(1)).toHaveAttribute("data-state", "playing");
  await expect(toggles.first()).toHaveAttribute("data-state", "idle");

  // Opening and closing the detail sheet leaves no clip running.
  await page.getByTestId("search-result").first().click();
  await expect(page.getByTestId("result-detail")).toBeVisible();
  await page.getByTestId("result-detail-close").click();
  await expect(page.getByTestId("result-detail")).toHaveCount(0);
  await expect(page.getByTestId("preview-toggle").first()).toHaveAttribute(
    "data-state",
    "idle",
  );
});

test("a torrent row says there is no preview instead of showing a dead control", async ({
  page,
}) => {
  await boot(page, { searchResults: [torrentRow()] });
  await searchAudio(page, "Torrented");

  await expect(page.getByTestId("preview-toggle")).toHaveCount(0);
  const none = page.getByTestId("preview-none");
  await expect(none).toBeVisible();
  await expect(none).toContainText("No preview");
  await expect(none).toContainText("Torrent");
});
