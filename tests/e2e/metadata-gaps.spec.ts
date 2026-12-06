import { expect, test, type Page } from "@playwright/test";

import type {
  Book,
  CoverOption,
  EnrichmentOutcome,
  MockEnrichmentConfig,
} from "../../src/platform";

function book(id: number, title: string, overrides: Partial<Book> = {}): Book {
  return {
    id,
    contentHash: `hash-${id}`,
    format: "epub",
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
    ...overrides,
  };
}

const ALT_COVER =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="450"><rect width="300" height="450" fill="#294735"/></svg>',
  );

const LARGE_COVER =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="900" height="1350"><rect width="900" height="1350" fill="#294735"/></svg>',
  );

const ATTRIBUTION = {
  label: "Open Library",
  url: "https://openlibrary.org/books/OL1M",
  fields: ["description", "cover"],
};

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

function contains(outer: Box, inner: Box): boolean {
  const tolerance = 0.5;
  return (
    inner.x >= outer.x - tolerance &&
    inner.y >= outer.y - tolerance &&
    inner.x + inner.width <= outer.x + outer.width + tolerance &&
    inner.y + inner.height <= outer.y + outer.height + tolerance
  );
}

function overlaps(a: Box, b: Box): boolean {
  return (
    a.x < b.x + b.width &&
    b.x < a.x + a.width &&
    a.y < b.y + b.height &&
    b.y < a.y + a.height
  );
}

async function boot(
  page: Page,
  books: Book[],
  enrichment: MockEnrichmentConfig = {},
  options: { coverDataUrl?: string } = {},
) {
  await page.addInitScript(
    ({ nextBooks, nextEnrichment, nextCover }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: nextBooks,
        shelves: [{ id: 1, ordinal: 0, widthPx: 640 }],
        enrichment: nextEnrichment,
        ...(nextCover ? { coverDataUrl: nextCover } : {}),
      };
    },
    {
      nextBooks: books,
      nextEnrichment: enrichment,
      nextCover: options.coverDataUrl,
    },
  );
  await page.goto("/");
  await expect(page.getByTestId("library-wall")).toBeVisible();
}

async function openDetail(page: Page) {
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
}

async function openSettings(page: Page) {
  await page.getByRole("button", { name: "Open navigation" }).click();
  await page
    .getByRole("dialog", { name: "Navigation" })
    .getByRole("button", { name: "Settings" })
    .click();
  await expect(page.getByTestId("settings-view")).toBeVisible();
}

async function openBookMenu(page: Page) {
  await page.getByTestId("detail-edit").click();
  await expect(page.getByTestId("edit-book")).toBeVisible();
}

test("settings has no online-details control", async ({ page }) => {
  await boot(page, [book(1, "The Dispossessed")]);
  await openSettings(page);

  await expect(page.getByTestId("settings-online")).toHaveCount(0);
  await expect(
    page.getByRole("heading", { name: "Online details" }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: /^(Off|Ask|Automatic)$/ }),
  ).toHaveCount(0);
  await expect(page.getByText("Lookup mode")).toHaveCount(0);
});

test("launch forces automatic mode even when the mock starts at off", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    mode: "off",
    lookup: {
      1: {
        state: "applied",
        source: "open_library",
        fields: ["description"],
        attribution: { ...ATTRIBUTION, fields: ["description"] },
      },
    },
    appliedDescription: "Forced automatic on launch.",
  });

  await expect
    .poll(() =>
      page.evaluate(() => {
        const stored = window.localStorage.getItem(
          "pocketlibrary.mock.enrichmentMode",
        );
        return stored === null ? null : (JSON.parse(stored) as string);
      }),
    )
    .toBe("automatic");

  await openDetail(page);
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "Forced automatic on launch.",
  );
});

test("the shelf still paints if forcing automatic mode fails", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    setModeError: {
      code: "enrichment_unavailable",
      message: "The online-details setting could not be saved.",
    },
  });

  await expect(page.getByTestId("library-wall")).toBeVisible();
  await expect(page.getByTestId("spine").first()).toBeVisible();
});

test("automatic lookup fills a missing blurb and generated cover", async ({
  page,
}) => {
  const applied: EnrichmentOutcome = {
    state: "applied",
    source: "open_library",
    fields: ["description", "cover"],
    attribution: ATTRIBUTION,
  };
  await boot(page, [book(1, "The Dispossessed")], {
    lookup: { 1: applied },
    appliedDescription: "A quiet revolution gathers behind the palace doors.",
    appliedCoverUrl: ALT_COVER,
  });
  await openDetail(page);

  await expect(page.getByTestId("detail-blurb")).toContainText(
    "A quiet revolution gathers",
  );
  await openBookMenu(page);
  await expect(page.getByTestId("edit-attribution")).toContainText(
    "Open Library",
  );
  await expect(page.getByTestId("edit-attribution")).toContainText(
    "the blurb and the cover",
  );
  await expect(
    page.getByTestId("edit-attribution").getByRole("link"),
  ).toHaveAttribute("href", "https://openlibrary.org/books/OL1M");
  await page.getByTestId("edit-book-close").click();
  await expect(page.getByTestId("detail-cover")).toHaveAttribute(
    "src",
    ALT_COVER,
  );
});

test("a no-match leaves the generated plate and the honest blank blurb", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    lookup: {
      1: { state: "noMatch", source: "open_library", reason: "no_result" },
    },
  });
  await openDetail(page);
  const before = await page.getByTestId("detail-cover").getAttribute("src");

  await openBookMenu(page);
  await page.getByTestId("edit-lookup").click();

  await expect(page.getByTestId("edit-enrichment-notice")).toContainText(
    "No online match found for this edition",
  );
  await page.getByTestId("edit-book-close").click();
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "No blurb was printed with this edition.",
  );
  await expect(page.getByTestId("detail-cover")).toHaveAttribute(
    "src",
    before ?? "",
  );
  await expect(page.getByTestId("detail-attribution")).toHaveCount(0);
});

test("an offered edition waits for the reader, then lists and applies only the chosen one", async ({
  page,
}) => {
  const review: EnrichmentOutcome = {
    state: "needsReview",
    candidates: [
      {
        key: "open_library:/books/OL1M",
        source: "open_library",
        title: "The Dispossessed",
        authors: ["Ursula K. Le Guin"],
        year: 1974,
        publisher: "Harper & Row",
        hasCover: true,
        coverDataUrl: ALT_COVER,
        sourceUrl: "https://openlibrary.org/books/OL1M",
      },
      {
        key: "open_library:/books/OL2M",
        source: "open_library",
        title: "The Dispossessed",
        authors: ["Ursula K. Le Guin"],
        year: 1975,
        publisher: "Avon",
        hasCover: true,
        coverDataUrl: ALT_COVER,
        sourceUrl: "https://openlibrary.org/books/OL2M",
      },
    ],
    attribution: ATTRIBUTION,
  };
  await boot(page, [book(1, "The Dispossessed")], {
    lookup: { 1: review },
    appliedDescription: "The chosen edition's blurb.",
  });
  await openDetail(page);

  // The lookup the app starts by itself offers the match; it never covers the
  // page the reader opened with a sheet they did not ask for.
  await expect(page.getByTestId("detail-edition-offer")).toBeVisible();
  await expect(page.getByTestId("enrichment-review")).toHaveCount(0);
  await page.getByTestId("detail-review-editions").click();

  await expect(page.getByTestId("enrichment-review")).toBeVisible();
  await expect(page.getByTestId("enrichment-candidate")).toHaveCount(2);
  await expect(page.getByTestId("enrichment-accept")).toBeDisabled();
  await page.getByTestId("enrichment-candidate").nth(1).click();
  await page.getByTestId("enrichment-accept").click();

  await expect(page.getByTestId("enrichment-review")).toHaveCount(0);
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "The chosen edition's blurb.",
  );
  await openBookMenu(page);
  await expect(page.getByTestId("edit-attribution")).toContainText(
    "Open Library",
  );
});

for (const width of [390, 320]) {
  test(`candidate covers stay inside their cards at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    const review: EnrichmentOutcome = {
      state: "needsReview",
      candidates: [
        {
          key: "open_library:/books/OL1M",
          source: "open_library",
          title: "The Dispossessed",
          authors: ["Ursula K. Le Guin"],
          year: 1974,
          publisher: "Harper & Row",
          hasCover: true,
          coverDataUrl: LARGE_COVER,
          sourceUrl: "https://openlibrary.org/books/OL1M",
        },
        {
          key: "open_library:/books/OL2M",
          source: "open_library",
          title: "The Dispossessed",
          authors: ["Ursula K. Le Guin"],
          year: 1975,
          publisher: "Avon",
          hasCover: true,
          coverDataUrl: LARGE_COVER,
          sourceUrl: "https://openlibrary.org/books/OL2M",
        },
      ],
      attribution: ATTRIBUTION,
    };
    await boot(page, [book(1, "The Dispossessed")], {
      lookup: { 1: review },
    });
    await openDetail(page);
    await expect(page.getByTestId("detail-review-editions")).toBeVisible();
    await page.getByTestId("detail-review-editions").click();
    await expect(page.getByTestId("enrichment-review")).toBeVisible();
    // The sheet slides in. Boxes measured mid-transform round differently for
    // a parent and its child, which is not the spill this test is about.
    await page.getByTestId("enrichment-review").evaluate(async (node) => {
      await Promise.all(
        node.getAnimations({ subtree: true }).map((animation) => animation.finished),
      );
    });

    const cards = page.getByTestId("enrichment-candidate");
    await expect(cards).toHaveCount(2);

    for (let index = 0; index < 2; index += 1) {
      const card = cards.nth(index);
      const art = card.locator(".enrichment-candidate-art");
      const image = art.locator("img");
      await expect(image).toBeVisible();

      // The seeded covers are 900 x 1350, the sort of cover that used to
      // paint at its natural size and spill across the sheet.
      expect(
        await image.evaluate((node) => (node as HTMLImageElement).naturalWidth),
      ).toBe(900);

      const cardBox = await card.boundingBox();
      const artBox = await art.boundingBox();
      const imageBox = await image.boundingBox();
      expect(cardBox).not.toBeNull();
      expect(artBox).not.toBeNull();
      expect(imageBox).not.toBeNull();
      if (!cardBox || !artBox || !imageBox) return;

      expect(contains(cardBox, artBox)).toBe(true);
      expect(contains(artBox, imageBox)).toBe(true);
      expect(imageBox.width).toBeLessThanOrEqual(cardBox.width);

      const sizes = await page.evaluate(() => ({
        document: document.documentElement.scrollWidth,
        viewport: window.innerWidth,
      }));
      expect(sizes.document).toBeLessThanOrEqual(sizes.viewport + 1);
    }

    const firstBox = await cards.nth(0).boundingBox();
    const secondBox = await cards.nth(1).boundingBox();
    expect(firstBox).not.toBeNull();
    expect(secondBox).not.toBeNull();
    if (!firstBox || !secondBox) return;
    expect(overlaps(firstBox, secondBox)).toBe(false);
  });
}

test("the cover chooser previews an online cover, applies it, and resets", async ({
  page,
}) => {
  const candidate: CoverOption = {
    key: "online:open_library:id:123",
    source: "open_library",
    label: "The Dispossessed",
    detail: "Ursula K. Le Guin · 1974 · Harper & Row",
    previewDataUrl: ALT_COVER,
    isCurrent: false,
    isOriginal: false,
    providerCoverKey: "id:123",
    sourceUrl: "https://openlibrary.org/books/OL1M",
  };
  await boot(
    page,
    [
      book(1, "The Dispossessed", {
        description: "File blurb.",
      }),
    ],
    {
      fileCoverIds: [1],
      coverCandidates: { 1: [candidate] },
    },
  );
  await openDetail(page);
  const original = await page.getByTestId("detail-cover").getAttribute("src");

  // The cover itself is the second way in; it opens the same sheet as Edit.
  await page.getByTestId("detail-change-cover").click();
  await expect(page.getByTestId("cover-chooser")).toBeVisible();
  // The hero shows the cover in use exactly once, marked as current.
  await expect(page.getByTestId("cover-preview")).toBeVisible();
  await expect(page.getByTestId("cover-current")).toHaveText("Current cover");
  // Opening the sheet makes no request and shows no online cover yet.
  await expect(page.getByTestId("cover-find")).toBeVisible();
  await expect(page.getByTestId("cover-candidates")).toHaveCount(0);

  await page.getByTestId("cover-find").click();
  await expect(page.getByTestId("cover-count")).toHaveText("1 found");
  await expect(page.getByTestId("cover-use")).toHaveCount(0);
  await page.getByTestId("cover-option-online-open-library-id-123").click();
  await expect(page.getByTestId("cover-current")).toHaveText("Selected");
  await page.getByTestId("cover-use").click();

  await expect(page.getByTestId("cover-chooser")).toHaveCount(0);
  await expect(page.getByTestId("detail-cover")).not.toHaveAttribute(
    "src",
    original ?? "",
  );

  // The new cover is attributed and protected in Edit.
  await openBookMenu(page);
  await expect(page.getByTestId("edit-attribution")).toContainText(
    "Open Library",
  );
  await expect(page.getByTestId("edit-manual-provenance")).toContainText(
    "Cover chosen by you",
  );

  // Going back to the file's own cover is an action, not a second tile.
  await page.getByTestId("edit-change-cover").click();
  await expect(page.getByTestId("cover-reset")).toBeEnabled();
  await page.getByTestId("cover-reset").click();
  await expect(page.getByTestId("cover-chooser")).toHaveCount(0);
  await expect(page.getByTestId("edit-attribution")).toHaveCount(0);
  await page.getByTestId("edit-book-close").click();
  await expect(page.getByTestId("detail-cover")).toHaveAttribute(
    "src",
    original ?? "",
  );
});

test("Edit opens the same cover sheet as the detail cover", async ({ page }) => {
  await boot(page, [book(1, "The Dispossessed")], { fileCoverIds: [1] });
  await openDetail(page);
  await openBookMenu(page);
  await page.getByTestId("edit-change-cover").click();
  await expect(page.getByTestId("cover-chooser")).toBeVisible();
  await expect(page.getByTestId("cover-current")).toHaveText("Current cover");
  await page.getByTestId("cover-close").click();
  await expect(page.getByTestId("cover-chooser")).toHaveCount(0);
  await expect(page.getByTestId("edit-book")).toBeVisible();
});

test("a device image can be previewed and applied without leaving the app", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    fileCoverIds: [1],
  });
  await openDetail(page);
  await openBookMenu(page);
  await page.getByTestId("edit-change-cover").click();
  await expect(page.getByTestId("cover-chooser")).toBeVisible();

  await page.getByTestId("cover-device").click();
  await expect(
    page.getByTestId("cover-option-device-device-1-1"),
  ).toBeVisible();
  await page.getByTestId("cover-use").click();

  await expect(page.getByTestId("cover-chooser")).toHaveCount(0);
  await expect(page.getByTestId("edit-manual-provenance")).toContainText(
    "Cover chosen by you",
  );
});

test("a cover that needs acknowledgement cannot be used unchecked", async ({
  page,
}) => {
  const warning = "This image is 800 × 300 and not cover-shaped.";
  await boot(page, [book(1, "The Dispossessed")], {
    fileCoverIds: [1],
    devicePreview: {
      1: {
        token: "device-1-9",
        previewDataUrl: ALT_COVER,
        width: 800,
        height: 300,
        warning,
      },
    },
  });
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-device").click();

  // The warning sits with the preview; the commit is disabled until it is
  // acknowledged.
  await expect(page.getByTestId("cover-preview")).toBeVisible();
  await expect(page.getByTestId("cover-chooser")).toContainText(warning);
  await expect(page.getByTestId("cover-use")).toBeDisabled();
  await expect(page.getByTestId("cover-current")).toHaveText("Selected");

  await page.getByTestId("cover-ack").check();
  await expect(page.getByTestId("cover-use")).toBeEnabled();
  await page.getByTestId("cover-use").click();
  await expect(page.getByTestId("cover-chooser")).toHaveCount(0);
  await expect(page.getByTestId("detail-cover")).not.toHaveAttribute(
    "src",
    "",
  );
});

test("a found cover that is already the current one is marked, not duplicated", async ({
  page,
}) => {
  // The cache is content-addressed, so the same bytes mean the same cover.
  const shared = ALT_COVER;
  const candidate: CoverOption = {
    key: "online:open_library:id:123",
    source: "open_library",
    label: "The Dispossessed",
    detail: "1974 · Harper & Row · Ursula K. Le Guin",
    previewDataUrl: shared,
    isCurrent: false,
    isOriginal: false,
    providerCoverKey: "id:123",
    sourceUrl: "https://openlibrary.org/books/OL1M",
  };
  await boot(
    page,
    [book(1, "The Dispossessed")],
    { coverCandidates: { 1: [candidate] } },
    { coverDataUrl: shared },
  );
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-find").click();

  const tile = page.getByTestId("cover-option-online-open-library-id-123");
  await expect(tile).toContainText("Current");
  await tile.click();
  // Choosing it changes nothing: the hero stays on the current cover and no
  // commit bar appears.
  await expect(page.getByTestId("cover-current")).toHaveText("Current cover");
  await expect(page.getByTestId("cover-use")).toHaveCount(0);
});

test("automatic mode looks up a gap when the Flip opens", async ({ page }) => {
  await boot(page, [book(1, "The Dispossessed")], {
    mode: "automatic",
    lookup: {
      1: {
        state: "applied",
        source: "open_library",
        fields: ["description"],
        attribution: { ...ATTRIBUTION, fields: ["description"] },
      },
    },
    appliedDescription: "Added automatically for a gap.",
  });
  await openDetail(page);

  await expect(page.getByTestId("detail-blurb")).toContainText(
    "Added automatically for a gap.",
  );
  await openBookMenu(page);
  await expect(page.getByTestId("edit-attribution")).toContainText(
    "the blurb",
  );
});

test("a blurb edited by the reader survives a refresh", async ({ page }) => {
  await boot(page, [book(1, "The Dispossessed")], {
    lookup: {
      1: {
        state: "applied",
        source: "open_library",
        fields: ["description"],
        attribution: { ...ATTRIBUTION, fields: ["description"] },
      },
    },
    appliedDescription: "A catalogue blurb.",
  });
  await openDetail(page);
  await openBookMenu(page);
  await page.getByTestId("edit-lookup").click();
  await expect(page.getByTestId("edit-enrichment-notice")).toContainText(
    "Added blurb",
  );
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "A catalogue blurb.",
  );

  await page.getByTestId("edit-blurb").fill("My own note about this edition.");
  await page.getByTestId("edit-blurb").blur();
  await expect(page.getByTestId("edit-blurb-status")).toContainText("Saved");
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "My own note about this edition.",
  );
  await expect(page.getByTestId("edit-manual-provenance")).toContainText(
    "Blurb edited by you",
  );

  await page.getByTestId("edit-lookup").click();
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "My own note about this edition.",
  );
});

test("revert removes online details and restores the file's blank", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    mode: "automatic",
    lookup: {
      1: {
        state: "applied",
        source: "open_library",
        fields: ["description", "cover"],
        attribution: ATTRIBUTION,
      },
    },
    appliedDescription: "Temporary online blurb.",
    appliedCoverUrl: ALT_COVER,
  });
  await openDetail(page);
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "Temporary online blurb.",
  );

  await openBookMenu(page);
  await page.getByTestId("edit-revert").click();
  await expect(page.getByTestId("edit-enrichment-notice")).toContainText(
    "Reverted to the file's own details",
  );
  await page.getByTestId("edit-book-close").click();
  await expect(page.getByTestId("detail-blurb")).toContainText(
    "No blurb was printed with this edition.",
  );
  await expect(page.getByTestId("detail-attribution")).toHaveCount(0);
});

test("a cover lookup with no cover says the book is known but has none", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    coverLookup: {
      1: { state: "noMatch", source: "open_library", reason: "no_cover" },
    },
  });
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-find").click();

  const state = page.getByTestId("cover-state");
  await expect(state).toContainText(
    "Open Library knows this book but lists no cover.",
  );
  await expect(state).not.toContainText("no record");
  // The spinner ends and the reader can try again.
  await expect(page.getByTestId("cover-find")).toBeEnabled();
  await expect(page.getByTestId("cover-find")).toHaveText("Find covers");
  await expect(page.getByTestId("cover-count")).toHaveText("");
});

test("covers that were fetched and rejected are not reported as no match", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    coverLookup: {
      1: {
        state: "noMatch",
        source: "open_library",
        reason: "covers_rejected",
      },
    },
  });
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-find").click();

  const state = page.getByTestId("cover-state");
  await expect(state).toContainText(
    "Covers came back, but none could be used.",
  );
  await expect(state).not.toContainText("lists no cover");
  await expect(page.getByTestId("cover-retry")).toBeEnabled();
});

test("a book with no record at all says so, and offers a retry", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    coverLookup: {
      1: { state: "noMatch", source: "open_library", reason: "no_result" },
    },
  });
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-find").click();

  await expect(page.getByTestId("cover-state")).toContainText(
    "Open Library has no record of this book.",
  );
  await page.getByTestId("cover-retry").click();
  await expect(page.getByTestId("cover-state")).toBeVisible();
});

test("a failed cover lookup shows a retryable error instead of an empty state", async ({
  page,
}) => {
  const message =
    "Open Library could not be reached. Check your connection and try again.";
  await boot(page, [book(1, "The Dispossessed")], {
    coverLookup: {
      1: {
        state: "unavailable",
        source: "open_library",
        code: "offline",
        message,
      },
    },
  });
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-find").click();

  const state = page.getByTestId("cover-state");
  await expect(state).toHaveText(new RegExp(message.slice(0, 32)));
  await expect(state).not.toContainText("lists no cover");
  await expect(page.getByTestId("cover-find")).toBeEnabled();
  await expect(page.getByTestId("cover-retry")).toBeEnabled();
});

test("an interrupted cover search is reported instead of going quiet", async ({
  page,
}) => {
  await boot(page, [book(1, "The Dispossessed")], {
    coverLookup: {
      1: { state: "cancelled" },
    },
  });
  await openDetail(page);
  await page.getByTestId("detail-change-cover").click();
  await page.getByTestId("cover-find").click();

  await expect(page.getByTestId("cover-state")).toContainText(
    "That search was interrupted before it finished.",
  );
  await expect(page.getByTestId("cover-find")).toHaveText("Find covers");
});

test("the cover chooser shows the online cover found for Rock Paper Scissors", async ({
  page,
}) => {
  const candidate: CoverOption = {
    key: "online:open_library:id:10826952",
    source: "open_library",
    label: "Rock Paper Scissors",
    detail: "Alice Feeney · 2021 · Flatiron Books",
    previewDataUrl: ALT_COVER,
    isCurrent: false,
    isOriginal: false,
    providerCoverKey: "id:10826952",
    sourceUrl: "https://openlibrary.org/works/OL24311121W",
  };
  await boot(
    page,
    [
      book(1, "Rock Paper Scissors", {
        authors: ["Alice Feeney"],
        publishedDate: "2021-09-07",
      }),
    ],
    {
      fileCoverIds: [1],
      coverCandidates: { 1: [candidate] },
    },
  );
  await openDetail(page);

  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await page.getByTestId("detail-change-cover").click();
    await page.getByTestId("cover-find").click();
    const tile = page.getByTestId("cover-option-online-open-library-id-10826952");
    await expect(tile).toBeVisible();
    await tile.click();
    await expect(page.getByTestId("cover-selected")).toContainText(
      "Rock Paper Scissors",
    );
    const overflow = await page.evaluate(() => {
      const sheet = document.querySelector<HTMLElement>(
        '[data-testid="cover-chooser"]',
      );
      const grid = document.querySelector<HTMLElement>("[data-testid=cover-candidates]");
      return {
        document: document.documentElement.scrollWidth,
        viewport: window.innerWidth,
        sheet: sheet?.scrollWidth ?? 0,
        sheetClient: sheet?.clientWidth ?? 0,
        grid: grid?.scrollWidth ?? 0,
        gridClient: grid?.clientWidth ?? 0,
      };
    });
    expect(overflow.document).toBeLessThanOrEqual(overflow.viewport);
    expect(overflow.sheet).toBeLessThanOrEqual(overflow.sheetClient + 1);
    expect(overflow.grid).toBeLessThanOrEqual(overflow.gridClient + 1);
    await page.getByTestId("cover-cancel").click();
    await expect(page.getByTestId("cover-current")).toHaveText(
      "Current cover",
    );
    await page.getByTestId("cover-close").click();
  }
});

test("the cover chooser keeps online results inside a narrow screen", async ({
  page,
}) => {
  const candidate: CoverOption = {
    key: "online:open_library:id:123",
    source: "open_library",
    label: "The Dispossessed",
    detail: "Ursula K. Le Guin · 1974 · Harper & Row",
    previewDataUrl: ALT_COVER,
    isCurrent: false,
    isOriginal: false,
    providerCoverKey: "id:123",
    sourceUrl: "https://openlibrary.org/books/OL1M",
  };
  await boot(page, [book(1, "The Dispossessed")], {
    fileCoverIds: [1],
    coverCandidates: { 1: [candidate] },
  });
  await openDetail(page);

  for (const width of [390, 360, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await page.getByTestId("detail-change-cover").click();
    await expect(page.getByTestId("cover-chooser")).toBeVisible();
    await page.getByTestId("cover-find").click();
    await expect(
      page.getByTestId("cover-option-online-open-library-id-123"),
    ).toBeVisible();

    const overflow = await page.evaluate(() => {
      const sheet = document.querySelector<HTMLElement>(
        '[data-testid="cover-chooser"]',
      );
      return {
        document: document.documentElement.scrollWidth,
        viewport: window.innerWidth,
        sheet: sheet?.scrollWidth ?? 0,
        sheetClient: sheet?.clientWidth ?? 0,
      };
    });
    expect(overflow.document).toBeLessThanOrEqual(overflow.viewport);
    expect(overflow.sheet).toBeLessThanOrEqual(overflow.sheetClient + 1);

    // Every control is at least a 44px tap target. A checkbox counts as its
    // label, which is the whole row the reader can tap.
    const small = await page.evaluate(() =>
      Array.from(
        document.querySelectorAll<HTMLElement>(
          '[data-testid="cover-chooser"] button, [data-testid="cover-chooser"] label',
        ),
      )
        .filter((el) => el.offsetParent !== null)
        .map((el) => el.getBoundingClientRect())
        .filter((rect) => rect.height < 43.5 || rect.width < 43.5).length,
    );
    expect(small).toBe(0);

    await page.getByTestId("cover-close").click();
    await expect(page.getByTestId("cover-chooser")).toHaveCount(0);
  }
});
