import { expect, test } from "@playwright/test";

import type { LibgenResult } from "../../src/platform";
import { MOCK_AUDIO_RESULTS } from "../../src/platform/mock/audioFixtures";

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
  await page.getByTestId("search-title").fill(term);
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
  await boot(page, {
    searchResults: MOCK_AUDIO_RESULTS,
    searchTotal: MOCK_AUDIO_RESULTS.length,
  });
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

test("a torrent result offers a 60-second sample and says it is a sample", async ({
  page,
}) => {
  await boot(page, {
    searchResults: [torrentRow()],
    preview: { delayMs: 300 },
  });
  await searchAudio(page, "Torrented");

  // The row and the sheet both offer the sample.
  await expect(page.getByTestId("preview-toggle")).toHaveAccessibleName(
    "Play 60-second sample",
  );
  await page.getByTestId("search-result").click();
  await expect(page.getByTestId("result-detail")).toBeVisible();
  await expect(page.getByTestId("result-preview-note")).toContainText(
    "This is a 60-second sample read from the torrent",
  );
  await expect(page.getByTestId("result-preview-note")).toContainText(
    "Nothing is added to your library",
  );

  const preview = page.getByTestId("result-preview");
  await expect(preview).toHaveAttribute("data-state", "idle");
  await expect(preview).toContainText("Preview 60s");
  await preview.click();
  await expect(preview).toHaveAttribute("data-state", "preparing");
  await expect(preview).toContainText("Preparing…");
  await expect(preview).toHaveAttribute("data-state", "playing");
  await expect(preview).toContainText("Stop sample");

  // The sheet closing stops the local clip; the backend has already stopped
  // its session after handing over the bytes.
  await page.getByTestId("result-detail-close").click();
  await expect(page.getByTestId("result-detail")).toHaveCount(0);
});

test("a torrent sample that fails shows the swarm's reason", async ({
  page,
}) => {
  await boot(page, {
    searchResults: [torrentRow()],
    preview: { fail: "The swarm did not deliver the sample." },
  });
  await searchAudio(page, "Torrented");
  await page.getByTestId("search-result").click();

  const preview = page.getByTestId("result-preview");
  await preview.click();
  await expect(preview).toHaveAttribute("data-state", "failed");
  await expect(preview).toContainText("Try again");
  await expect(page.getByTestId("result-preview-reason")).toContainText(
    "The swarm did not deliver the sample.",
  );
});

test("the preview control sits on the result row and does not shift when it plays", async ({
  page,
}) => {
  await boot(page);
  await searchAudio(page, "Ready Player One");

  const row = page.getByTestId("search-result").first();
  const toggle = page.getByTestId("preview-toggle").first();
  await expect(toggle).toHaveAccessibleName("Play 45s preview");
  const rowBox = await row.boundingBox();
  const before = await toggle.boundingBox();
  expect(rowBox).not.toBeNull();
  expect(before).not.toBeNull();
  if (!rowBox || !before) return;
  // The control is an action in the row, not a line under it.
  expect(Math.abs(before.y - rowBox.y)).toBeLessThan(2);
  expect(before.height).toBeLessThanOrEqual(rowBox.height);

  await toggle.click();
  await expect(toggle).toHaveAttribute("data-state", "playing");
  await expect(toggle).toHaveAccessibleName("Stop preview");
  const after = await toggle.boundingBox();
  const afterRow = await row.boundingBox();
  expect(after).not.toBeNull();
  expect(afterRow).not.toBeNull();
  if (!after || !afterRow) return;
  // The page may scroll the control into view; its place in the row must not
  // move and its own box must not change.
  expect(after.x - afterRow.x).toBeCloseTo(before.x - rowBox.x, 0);
  expect(after.y - afterRow.y).toBeCloseTo(before.y - rowBox.y, 0);
  expect(after.width).toBeCloseTo(before.width, 0);
  expect(after.height).toBeCloseTo(before.height, 0);
});
