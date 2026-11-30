import { expect, test } from "@playwright/test";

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
  await openSearch(page);
}

async function openSearch(page: import("@playwright/test").Page) {
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Search" })
    .click();
  await expect(page.getByTestId("search-view")).toBeVisible();
}

test("there is no free-text box; title and author lead, the rest sit behind More", async ({
  page,
}) => {
  await boot(page);

  await expect(page.getByTestId("search-query")).toHaveCount(0);
  await expect(page.locator('input[type="search"]')).toHaveCount(0);

  const title = page.getByTestId("search-title");
  const author = page.getByTestId("search-author");
  await expect(title).toBeVisible();
  await expect(author).toBeVisible();
  // The two typed fields share the first row.
  const titleBox = await title.boundingBox();
  const authorBox = await author.boundingBox();
  expect(titleBox).not.toBeNull();
  expect(authorBox).not.toBeNull();
  if (!titleBox || !authorBox) return;
  expect(Math.abs(titleBox.y - authorBox.y)).toBeLessThan(2);

  await expect(page.getByTestId("search-language")).toBeHidden();
  await page.getByTestId("search-advanced-toggle").click();
  await expect(page.getByTestId("search-language")).toBeVisible();
  await expect(page.getByTestId("search-format")).toBeVisible();
  await expect(page.getByTestId("search-media")).toBeVisible();
  await expect(page.getByTestId("search-year-from")).toBeVisible();
  await expect(page.getByTestId("search-year-to")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Search the catalogues" }),
  ).toHaveCount(1);
});

test("the desk remembers the last search across a reload", async ({ page }) => {
  await boot(page);

  await page.getByTestId("search-title").fill("Rock Paper Scissors");
  await page.getByTestId("search-author").fill("Alice Feeney");
  await page.getByTestId("search-advanced-toggle").click();
  await page.getByTestId("search-year-from").fill("2021");
  await page.getByTestId("search-language").selectOption("English");
  await page.getByTestId("search-media").selectOption("both");
  await page.getByTestId("search-format").selectOption("epub");
  await page.getByTestId("search-submit").click();
  await expect(page.getByTestId("search-counts")).toBeVisible();

  await page.reload();
  await expect(page.getByTestId("library-wall")).toBeVisible();
  await openSearch(page);

  await expect(page.getByTestId("search-title")).toHaveValue("Rock Paper Scissors");
  await expect(page.getByTestId("search-author")).toHaveValue(
    "Alice Feeney",
  );
  await expect(page.getByTestId("search-year-from")).toHaveValue("2021");
  // A remembered search keeps its More row open so nothing is hidden.
  await expect(page.getByTestId("search-language")).toHaveValue("English");
  await expect(page.getByTestId("search-media")).toHaveValue("both");
  await expect(page.getByTestId("search-format")).toHaveValue("epub");
});

test("each source names the fields it cannot use and the app filters them", async ({
  page,
}) => {
  await boot(page, { includeMotw: true });

  await page.getByTestId("search-title").fill("Rock Paper Scissors");
  await page.getByTestId("search-advanced-toggle").click();
  await page.getByTestId("search-year-from").fill("2021");
  await page.getByTestId("search-language").selectOption("English");
  await page.getByTestId("search-submit").click();

  const libgen = page.getByTestId("source-status-libgen");
  await expect(libgen).toBeVisible();
  await expect(libgen).toContainText("cannot use year and language");
  await expect(libgen).toContainText("filtered on this page");
  const motw = page.getByTestId("source-status-motw");
  await expect(motw).toContainText("cannot use year and language");
});

test("the empty state explains what the desk searches", async ({ page }) => {
  await boot(page);
  const idle = page.getByTestId("search-idle");
  await expect(idle).toContainText("Libgen");
  await expect(idle).toContainText("Internet Archive");
  await expect(idle).toContainText("HDAudiobooks");
});
