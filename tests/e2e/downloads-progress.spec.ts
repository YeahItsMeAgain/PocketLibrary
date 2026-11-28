import { expect, test } from "@playwright/test";

// Evidence shots are taken at 390 px wide and DPR 2, as requested.
test.use({ deviceScaleFactor: 2 });

const EVIDENCE = ".scratch/download-progress/evidence";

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

async function startDownload(page: import("@playwright/test").Page) {
  await page.getByTestId("search-query").fill("Rock Paper Scissors");
  await page.getByTestId("search-submit").click();
  await page.getByTestId("search-result").first().click();
  await page.getByTestId("result-download").click();
  await expect(page.getByTestId("download-queue")).toBeVisible();
  // Close the detail sheet so the evidence shots show the delivery hatch,
  // not the modal that happens to cover it.
  await page.getByTestId("result-detail-close").click();
  await expect(page.getByTestId("result-detail")).toHaveCount(0);
}

test("the queue names each phase and never sits at 0%", async ({ page }) => {
  await boot(page, { downloadStepMs: 300, downloadPhaseMs: 1800 });
  await startDownload(page);

  const status = page.getByTestId("download-status").first();
  const queue = page.getByTestId("download-queue");

  await expect(status).toHaveText("Finding a mirror", { timeout: 5000 });
  await queue.screenshot({ path: `${EVIDENCE}/phase-resolving.png` });

  await expect(status).toHaveText("Connecting", { timeout: 5000 });
  await queue.screenshot({ path: `${EVIDENCE}/phase-connecting.png` });

  await expect(status).toHaveText(/Downloading .* of 46\.1 MB/, {
    timeout: 5000,
  });
  const bar = page.getByTestId("download-progress").first();
  await expect(bar).toHaveAttribute("aria-valuenow", /^(?:[1-9]|[1-9][0-9])$/);
  await expect(page.getByTestId("download-progress-label").first()).toHaveText(
    /%$/,
  );
  await queue.screenshot({ path: `${EVIDENCE}/phase-downloading.png` });

  await expect(status).toHaveText("Checking the file", { timeout: 8000 });
  await queue.screenshot({ path: `${EVIDENCE}/phase-verifying.png` });

  await expect(status).toHaveText("Adding to your library", {
    timeout: 5000,
  });
  await queue.screenshot({ path: `${EVIDENCE}/phase-landing.png` });

  await expect(status).toHaveText(/Added to library|Preparing the spine/, {
    timeout: 10000,
  });
  // 100% belongs to the completed row, never to a row still landing.
  await expect(bar).toHaveCount(0);
});

test("an unknown total is an indeterminate bar with bytes and rate", async ({
  page,
}) => {
  await boot(page, {
    downloadStepMs: 500,
    downloadPhaseMs: 500,
    downloadUnknownTotal: true,
  });
  await startDownload(page);

  const bar = page.getByTestId("download-progress").first();
  await expect(bar).toHaveClass(/is-indeterminate/, { timeout: 8000 });
  const label = page.getByTestId("download-progress-label").first();
  // Two polls produce a rate; until then the byte counter is already honest.
  await expect(label).toHaveText(/\d+(?:\.\d)? (?:KB|MB) · \d/, {
    timeout: 8000,
  });
  await expect(bar).not.toHaveAttribute("aria-valuenow");
  await page
    .getByTestId("download-queue")
    .screenshot({ path: `${EVIDENCE}/phase-indeterminate.png` });
});

test("a landed book says it is preparing its spine", async ({ page }) => {
  await boot(page, {
    downloadStepMs: 80,
    downloadPhaseMs: 80,
    spine: { queueStartPaused: true },
  });
  await startDownload(page);

  const status = page.getByTestId("download-status").first();
  await expect(status).toHaveText("Preparing the spine", { timeout: 10000 });
  await page
    .getByTestId("download-queue")
    .screenshot({ path: `${EVIDENCE}/phase-preparing.png` });
});

test("a failed download shows the reason and a retry", async ({ page }) => {
  await boot(page, {
    downloadStepMs: 200,
    downloadPhaseMs: 200,
    downloadFail: true,
    downloadFailCode: "mirror_failed",
  });
  await startDownload(page);

  const status = page.getByTestId("download-status").first();
  await expect(status).toHaveText(/mirror refused or timed out/, {
    timeout: 10000,
  });
  await expect(page.getByTestId("download-retry").first()).toBeVisible();
  await page
    .getByTestId("download-queue")
    .screenshot({ path: `${EVIDENCE}/failure-retry.png` });

  // Retrying clears the terminal state and starts a fresh phase walk.
  await page.getByTestId("download-retry").first().click();
  await expect(status).toHaveText(/Finding a mirror|Connecting|Downloading/, {
    timeout: 5000,
  });
});
