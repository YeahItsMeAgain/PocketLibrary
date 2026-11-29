import { expect, test } from "@playwright/test";

import type { Book, Download } from "../../src/platform";
import {
  downloadIsIndeterminate,
  downloadPercent,
  downloadProgressLabel,
  downloadStatusText,
} from "../../src/downloads/format";
import { shelfMark, shelfSpineStyle } from "../../src/library/spine";

function book(id: number, overrides: Partial<Book> = {}): Book {
  return {
    id,
    contentHash: `hash-${id}`,
    format: "epub",
    title: `Book ${id}`,
    authors: ["Ursula K. Le Guin"],
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: null,
    identifier: null,
    pageCount: null,
    addedAt: 1_700_000_000,
    shelfId: 1,
    slotIndex: 0,
    readingStatus: "unread",
    labels: [],
    ...overrides,
  };
}

function download(overrides: Partial<Download> = {}): Download {
  return {
    id: 1,
    md5: "md5",
    title: "A Wizard of Earthsea",
    authors: ["Ursula K. Le Guin"],
    year: 1968,
    format: "epub",
    source: "libgen.li",
    mirrorUrls: [],
    state: "queued",
    mirror: null,
    phase: null,
    bytes: 0,
    totalBytes: null,
    partNumber: null,
    partCount: null,
    error: null,
    errorCode: null,
    bookId: null,
    filename: null,
    createdAt: 1,
    finishedAt: null,
    ...overrides,
  };
}

test("shelfMark uses Roman numerals and falls back past twelve", () => {
  expect(shelfMark(0)).toBe("I");
  expect(shelfMark(11)).toBe("XII");
  expect(shelfMark(12)).toBe("13");
});

test("shelfSpineStyle is deterministic and independent of placement", () => {
  const first = book(1);
  expect(shelfSpineStyle(first)).toEqual(shelfSpineStyle({ ...first }));
  expect(shelfSpineStyle(first)).toEqual(
    shelfSpineStyle({ ...first, slotIndex: 7, shelfId: 3 }),
  );
  expect(shelfSpineStyle(book(2, { contentHash: "other" }))).not.toEqual(
    shelfSpineStyle(first),
  );
});

test("downloadPercent clamps progress and never claims success early", () => {
  expect(downloadPercent(download({ state: "completed" }))).toBe(100);
  expect(downloadPercent(download({ state: "running", bytes: 50, totalBytes: 200 }))).toBe(25);
  expect(
    downloadPercent(download({ state: "running", bytes: 300, totalBytes: 200 })),
  ).toBe(99);
  expect(downloadPercent(download({ state: "running", bytes: 1, totalBytes: null }))).toBe(0);
  expect(
    downloadIsIndeterminate(
      download({ state: "running", bytes: 1, totalBytes: null }),
    ),
  ).toBe(true);
  expect(
    downloadIsIndeterminate(
      download({ state: "running", bytes: 1, totalBytes: 4 }),
    ),
  ).toBe(false);
});

test("downloadStatusText names each state and phase without inventing success", () => {
  expect(downloadStatusText(download({ state: "queued" }))).toBe("Queued");
  expect(downloadStatusText(download({ state: "running", bytes: 1, totalBytes: 4 }))).toBe(
    "Downloading 1 B of 4 B",
  );
  expect(
    downloadStatusText(
      download({ state: "running", bytes: 1024, totalBytes: null }),
    ),
  ).toBe("Downloading 1.0 KB");
  expect(
    downloadStatusText(
      download({ state: "running", bytes: 1, totalBytes: 4, phase: "resolving" }),
    ),
  ).toBe("Finding a mirror");
  expect(
    downloadStatusText(
      download({ state: "running", bytes: 1, totalBytes: 4, phase: "connecting" }),
    ),
  ).toBe("Connecting");
  expect(
    downloadStatusText(
      download({ state: "running", bytes: 4, totalBytes: 4, phase: "verifying" }),
    ),
  ).toBe("Checking the file");
  expect(
    downloadStatusText(
      download({ state: "running", bytes: 4, totalBytes: 4, phase: "landing" }),
    ),
  ).toBe("Adding to your library");
  expect(
    downloadStatusText(download({ state: "completed" }), { preparing: true }),
  ).toBe("Preparing the spine");
  expect(downloadStatusText(download({ state: "completed" }))).toBe(
    "Added to library",
  );
  expect(
    downloadStatusText(download({ state: "completed", errorCode: "duplicate" })),
  ).toBe("Already in your library");
  expect(downloadStatusText(download({ state: "failed", error: "Truncated" }))).toBe(
    "Truncated",
  );
  expect(downloadStatusText(download({ state: "cancelled" }))).toBe("Cancelled");
});

test("a running download with no total never reads as 0%", () => {
  const running = download({ state: "running", bytes: 12_400, totalBytes: null });
  const text = downloadStatusText(running);
  expect(text).not.toContain("0%");
  expect(text).toBe("Downloading 12.1 KB");
});

test("a multi-file set reports progress by part, not just bytes", () => {
  const running = download({
    state: "running",
    phase: "downloading",
    bytes: 50,
    totalBytes: 200,
    partNumber: 4,
    partCount: 87,
  });
  expect(downloadStatusText(running)).toBe(
    "Part 4 of 87 · Downloading 50 B of 200 B",
  );
  expect(downloadProgressLabel(running, null)).toBe("Part 4 of 87 · 25%");

  const connecting = download({
    state: "running",
    phase: "connecting",
    bytes: 0,
    totalBytes: 800,
    partNumber: 1,
    partCount: 2,
  });
  expect(downloadStatusText(connecting)).toBe("Part 1 of 2 · Connecting");

  const single = download({ state: "running", bytes: 1, totalBytes: 4 });
  expect(downloadStatusText(single)).toBe("Downloading 1 B of 4 B");
});
