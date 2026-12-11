import { expect, test, type Page } from "@playwright/test";

import type { MockPacksConfig } from "../../src/platform";

const SPINE_ID = "spine-v1";
const ALIGN_ID = "align-wav2vec2-base960h-int8-en-v1";

type PackCall = {
  method: string;
  bundleId: string;
  allowMetered?: boolean;
};

async function boot(page: Page, packs: MockPacksConfig) {
  await page.addInitScript((config) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = {
      state: "ready",
      folderName: "PocketLibrary",
      books: [],
      shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
      packs: config,
    };
  }, packs);
  await page.goto("/");
}

function packCalls(page: Page): Promise<PackCall[]> {
  return page.evaluate(() => {
    const scope = window as unknown as {
      __POCKETLIBRARY_PACK_CALLS__?: PackCall[];
    };
    return scope.__POCKETLIBRARY_PACK_CALLS__ ?? [];
  });
}

test("missing packs gate the ready library, show exact sizes, and skip returns to the shelf", async ({
  page,
}) => {
  await boot(page, {
    spine: { state: "missing" },
    align: { state: "missing" },
  });

  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("library-wall")).toHaveCount(0);

  // Plain-language names and the exact wire sizes (decimal MB), never the
  // installed-basis totals.
  await expect(page.getByTestId("pack-spine")).toContainText("Spine art models");
  await expect(page.getByTestId("pack-size-spine")).toContainText("36.2 MB");
  await expect(page.getByTestId("pack-align")).toContainText(
    "Narration alignment model",
  );
  await expect(page.getByTestId("pack-size-align")).toContainText("61 MB");

  await expect(page.getByTestId("pack-download-spine")).toBeVisible();
  await expect(page.getByTestId("pack-download-align")).toBeVisible();
  await expect(page.getByTestId("assets-download-all")).toContainText("97.2 MB");

  // Showing the gate starts nothing.
  expect(await packCalls(page)).toEqual([]);

  await page.getByTestId("assets-continue").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);
  expect(await packCalls(page)).toEqual([]);

  // Dismissal is in-memory per launch: a fresh launch gates again.
  await page.reload();
  await expect(page.getByTestId("assets-page")).toBeVisible();
  expect(await packCalls(page)).toEqual([]);
});

async function openSettings(page: Page) {
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Settings" })
    .click();
  await expect(page.getByTestId("settings-view")).toBeVisible();
}

test("an upgrade over installed packs shows no page and starts no download", async ({
  page,
}) => {
  await boot(page, {});
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);
  expect(await packCalls(page)).toEqual([]);
  // Missing-ness was still derived from the status command.
  const statusCalls = await page.evaluate(() => {
    const scope = window as unknown as {
      __POCKETLIBRARY_PACK_STATUS_CALLS__?: number;
    };
    return scope.__POCKETLIBRARY_PACK_STATUS_CALLS__ ?? 0;
  });
  expect(statusCalls).toBeGreaterThanOrEqual(1);
});

test("the gate never shows before the library is ready", async ({ page }) => {
  await page.addInitScript(() => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = {
      state: "needsFolder",
      folderName: null,
      books: [],
      packs: {
        spine: { state: "missing" },
        align: { state: "missing" },
      },
    };
  });
  await page.goto("/");
  await expect(page.getByTestId("onboarding")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);
});

test("on a metered connection a plain tap moves no bytes and the override is sized", async ({
  page,
}) => {
  await boot(page, {
    metered: true,
    stepMs: 40,
    spine: { state: "missing" },
    align: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("pack-metered-spine")).toContainText("metered");

  await page.getByTestId("pack-download-spine").click();
  await expect(page.getByTestId("pack-state-spine")).toContainText(
    "Waiting for Wi-Fi",
  );
  expect(await packCalls(page)).toEqual([
    { method: "packDownload", bundleId: SPINE_ID, allowMetered: false },
  ]);

  await page.getByTestId("pack-download-anyway-spine").click();
  expect(await packCalls(page)).toContainEqual({
    method: "packDownload",
    bundleId: SPINE_ID,
    allowMetered: true,
  });
  await expect(page.getByTestId("pack-state-spine")).toContainText("Ready");
  // The align pack is still missing, so the page stays up.
  await expect(page.getByTestId("assets-page")).toBeVisible();
});

test("a seeded waiting pack shows its state and the sized override", async ({
  page,
}) => {
  await boot(page, {
    metered: true,
    spine: { state: "ready" },
    align: { state: "waitingForWifi" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("pack-state-align")).toContainText(
    "Waiting for Wi-Fi",
  );
  await expect(page.getByTestId("pack-download-anyway-align")).toContainText(
    "Download anyway · 61 MB",
  );
});

test("downloads progress, pause and resume on the page, then completion opens the shelf", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 120,
    spine: { state: "missing" },
    align: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();

  await page.getByTestId("pack-download-align").click();
  await expect(page.getByTestId("pack-state-align")).toContainText(
    "Downloading",
  );
  const progress = page.getByTestId("pack-progress-align");
  await expect
    .poll(async () => Number(await progress.getAttribute("aria-valuenow")))
    .toBeGreaterThan(0);

  await page.getByTestId("pack-pause-align").click();
  await expect(page.getByTestId("pack-state-align")).toContainText("Paused");
  await expect(page.getByTestId("pack-resume-align")).toBeVisible();
  expect(await packCalls(page)).toContainEqual({
    method: "packPause",
    bundleId: ALIGN_ID,
  });

  await page.getByTestId("pack-resume-align").click();
  await expect(page.getByTestId("pack-state-align")).toContainText("Ready");
  await expect(page.getByTestId("pack-state-spine")).toContainText(
    "Not downloaded",
  );

  await page.getByTestId("pack-download-spine").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);
});

test("after skipping, Settings shows progress and completion on return", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 60,
    spine: { state: "missing" },
    align: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await page.getByTestId("assets-continue").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();

  await openSettings(page);
  const section = page.getByTestId("settings-packs");
  await expect(section).toBeVisible();
  await expect(section.getByTestId("pack-size-align")).toContainText("61 MB");
  await expect(section.getByTestId("pack-state-spine")).toContainText(
    "Not downloaded",
  );

  await section.getByTestId("pack-download-spine").click();
  await expect(section.getByTestId("pack-state-spine")).toContainText(
    "Downloading",
  );
  await expect(section.getByTestId("pack-state-spine")).toContainText("Ready");
});

test("a failed pack shows its error and retries from the page", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 40,
    spine: {
      state: "failed",
      error: "The download stopped before it finished.",
      receivedBytes: 20_000_000,
    },
    align: { state: "ready" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("pack-error-spine")).toContainText(
    "download stopped",
  );
  await page.getByTestId("pack-download-spine").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
});

test("a download that fails keeps its bytes and succeeds on retry in Settings", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 40,
    failOnce: [SPINE_ID],
    spine: { state: "missing" },
    align: { state: "ready" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await page.getByTestId("assets-continue").click();
  await openSettings(page);
  const section = page.getByTestId("settings-packs");

  await section.getByTestId("pack-download-spine").click();
  await expect(section.getByTestId("pack-state-spine")).toContainText(
    "Download failed",
  );
  await expect(section.getByTestId("pack-error-spine")).toContainText(
    "stopped",
  );

  await section.getByTestId("pack-download-spine").click();
  await expect(section.getByTestId("pack-state-spine")).toContainText("Ready");
});
