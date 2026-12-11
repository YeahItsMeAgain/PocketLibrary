import { expect, test, type Page } from "@playwright/test";

import type { MockPacksConfig, MockUpdateConfig } from "../../src/platform";

const SPINE_ID = "spine-v1";
const ALIGN_ID = "align-wav2vec2-base960h-int8-en-v1";
const DICTIONARY_ID = "dictionary-en-wordnet2025-simple-v1";

type PackCall = {
  method: string;
  bundleId: string;
  allowMetered?: boolean;
};

async function boot(
  page: Page,
  packs: MockPacksConfig,
  updates?: MockUpdateConfig,
) {
  await page.addInitScript((config) => {
    (
      window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
    ).__POCKETLIBRARY_MOCK__ = {
      state: "ready",
      folderName: "PocketLibrary",
      books: [],
      shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
      packs: config.packs,
      ...(config.updates ? { updates: config.updates } : {}),
    };
  }, { packs, updates });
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

async function openSettings(page: Page) {
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Settings" })
    .click();
  await expect(page.getByTestId("settings-view")).toBeVisible();
}

test("missing packs show only the game-style loading bar and auto-start, with no per-pack options or skip", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 5_000,
    spine: { state: "missing" },
    align: { state: "missing" },
  });

  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("library-wall")).toHaveCount(0);

  // One overall loading stage — never per-pack rows with their own
  // download buttons on the gate page, and no manual start button on
  // an unmetered connection (the packs auto-start; the only action
  // while bytes move is Pause). The single status line always matches
  // reality, so it never reads "Downloading" over a waiting state.
  await expect(page.getByTestId("pack-spine")).toHaveCount(0);
  await expect(page.getByTestId("pack-align")).toHaveCount(0);
  await expect(page.getByTestId("assets-continue")).toHaveCount(0);
  await expect(page.getByTestId("assets-primary-action")).toHaveCount(0);
  await expect(page.getByTestId("assets-status")).toContainText(
    /Preparing your library|Downloading/,
  );
  const bar = page.getByTestId("assets-progress");
  await expect(bar).toBeVisible();
  await expect(bar).toHaveAttribute("aria-valuetext", /^\d+%$/);
  await expect
    .poll(async () => Number(await bar.getAttribute("aria-valuemax")))
    .toBeGreaterThan(0);

  // Both packs auto-start without any tap (the shell queues them).
  await expect
    .poll(async () =>
      (await packCalls(page)).filter(
        (call) => call.method === "packDownload" && !call.allowMetered,
      ).map((call) => call.bundleId),
    )
    .toEqual(expect.arrayContaining([SPINE_ID, ALIGN_ID]));
  await expect(page.getByTestId("library-wall")).toHaveCount(0);
});

test("the dictionary pack missing alone gates, auto-downloads and opens the library", async ({
  page,
}) => {
  // Spine and align stay at their absent-default `ready`; only the
  // dictionary is missing, and that alone must hold the gate (ticket 11:
  // the dictionary is the third mandatory catalog entry).
  await boot(page, {
    stepMs: 40,
    dictionary: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("library-wall")).toHaveCount(0);

  // It auto-starts without a tap, like the model packs.
  await expect
    .poll(async () =>
      (await packCalls(page))
        .filter((call) => call.method === "packDownload")
        .map((call) => call.bundleId),
    )
    .toContain(DICTIONARY_ID);

  // Completion opens the gate by itself, and Settings shows it ready.
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);
  await openSettings(page);
  const section = page.getByTestId("settings-packs");
  await expect(section.getByTestId("pack-state-dictionary")).toContainText(
    "Ready",
  );
  await expect(section.getByTestId("pack-size-dictionary")).toContainText(
    "26 MB",
  );
});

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

test("on a metered connection the auto-start spends no bytes and the sized single button overrides", async ({
  page,
}) => {
  await boot(page, {
    metered: true,
    stepMs: 40,
    spine: { state: "missing" },
    align: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();

  // The gate attempts the start, but the supervisor parks both packs:
  // no override call has been made, so no mobile data has been spent.
  await expect(page.getByTestId("assets-status")).toContainText(
    "Waiting for Wi-Fi",
  );
  expect(
    (await packCalls(page)).filter((call) => call.allowMetered),
  ).toEqual([]);

  const primary = page.getByTestId("assets-primary-action");
  // The sized total sums only the not-ready packs (spine + align here;
  // the dictionary is at its ready default, so its 26 MB is not quoted).
  await expect(primary).toContainText("Download anyway · 97.1 MB");
  // The override is a quiet secondary action, never the giant gold
  // primary button: waiting is the default state, not a call to spend.
  await expect(primary).toHaveClass(/secondary-action/);
  await primary.click();
  expect(await packCalls(page)).toContainEqual({
    method: "packDownload",
    bundleId: SPINE_ID,
    allowMetered: true,
  });
  await expect(page.getByTestId("library-wall")).toBeVisible();
});

test("a seeded waiting pack shows the sized single override", async ({
  page,
}) => {
  await boot(page, {
    metered: true,
    spine: { state: "ready" },
    align: { state: "waitingForWifi" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("assets-status")).toContainText(
    "Waiting for Wi-Fi",
  );
  await expect(page.getByTestId("assets-primary-action")).toContainText(
    "Download anyway · 61 MB",
  );
});

test("the app-update banner stays off the gate and returns once the shelf opens", async ({
  page,
}) => {
  await boot(
    page,
    {
      stepMs: 40,
      spine: { state: "paused" },
      align: { state: "ready" },
    },
    {
      scenario: "available",
      currentVersion: "0.1.7",
      latestVersion: "0.2.0",
      notes: "A larger edition.",
      pubDate: "2026-11-25T10:00:00Z",
      size: 800_000,
      stepMs: 40,
    },
  );
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("assets-status")).toContainText("Paused");

  // The update check resolves immediately in the mock, so a banner
  // suppressed only by the gate must still be absent once it has had
  // every chance to appear over the loading page.
  await page.waitForTimeout(600);
  await expect(page.getByTestId("update-banner")).toHaveCount(0);

  await page.getByTestId("assets-primary-action").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("update-banner")).toBeVisible();
});

test("while classification is still unknown the button is a plain Download, not Download anyway", async ({
  page,
}) => {
  await boot(page, {
    // Boot-time Unknown on the wire: offline+metered bools, pack parked.
    online: false,
    metered: true,
    spine: { state: "waitingForWifi" },
    align: { state: "ready" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("assets-status")).toContainText(
    "Preparing your library",
  );
  await expect(page.getByTestId("assets-primary-action")).toContainText(
    "Download · 36.2 MB",
  );
  await expect(page.getByTestId("assets-primary-action")).not.toContainText(
    "anyway",
  );
});

test("auto-started downloads progress under the overall bar, pause and resume, then completion opens the shelf", async ({
  page,
}) => {
  // stepMs 250 keeps the spine transfer in flight long enough for the
  // pause tap to land on spine (at 120 the transfer could finish and
  // the tap would pause align instead — a timing flake, not a product
  // difference), while resume still completes well inside the expects.
  await boot(page, {
    stepMs: 250,
    spine: { state: "missing" },
    align: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();
  await expect(page.getByTestId("assets-status")).toContainText(
    "Downloading",
  );

  const overall = page.getByTestId("assets-progress");
  await expect
    .poll(async () => Number(await overall.getAttribute("aria-valuenow")))
    .toBeGreaterThan(0);

  await page.getByTestId("assets-pause").click();
  await expect(page.getByTestId("assets-status")).toContainText("Paused");
  expect(await packCalls(page)).toContainEqual({
    method: "packPause",
    bundleId: SPINE_ID,
  });

  await page.getByTestId("assets-primary-action").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);
});

test("after the mandatory download completes, Settings shows all packs ready", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 60,
    spine: { state: "missing" },
    align: { state: "missing" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();

  // Auto-started downloads run to completion and the gate opens by itself.
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("assets-page")).toHaveCount(0);

  await openSettings(page);
  const section = page.getByTestId("settings-packs");
  await expect(section).toBeVisible();
  await expect(section.getByTestId("pack-size-align")).toContainText("61 MB");
  await expect(section.getByTestId("pack-state-spine")).toContainText("Ready");
  await expect(section.getByTestId("pack-state-align")).toContainText("Ready");
  await expect(section.getByTestId("pack-state-dictionary")).toContainText(
    "Ready",
  );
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
  await expect(page.getByTestId("assets-status")).toContainText(
    "download stopped",
  );
  await page.getByTestId("assets-primary-action").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
});

test("an auto-started download that fails stays on the page and succeeds on retry", async ({
  page,
}) => {
  await boot(page, {
    stepMs: 40,
    failOnce: [SPINE_ID],
    spine: { state: "missing" },
    align: { state: "ready" },
  });
  await expect(page.getByTestId("assets-page")).toBeVisible();

  // The auto-start fails once; the mandatory page stays up with the error
  // and a retry — there is still no way past it.
  await expect(page.getByTestId("assets-status")).toContainText("stopped");
  await expect(page.getByTestId("assets-continue")).toHaveCount(0);
  await expect(page.getByTestId("library-wall")).toHaveCount(0);

  await page.getByTestId("assets-primary-action").click();
  await expect(page.getByTestId("library-wall")).toBeVisible();
});
