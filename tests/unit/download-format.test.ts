import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Download } from "../../src/platform/types.ts";
import {
  downloadProgressLabel,
  downloadStatusText,
} from "../../src/downloads/format.ts";

function download(overrides: Partial<Download> = {}): Download {
  return {
    id: 1,
    md5: "ia:big-book",
    title: "Big Book",
    authors: ["Alice Feeney"],
    year: 2021,
    format: "audio",
    source: "archive.org",
    mirrorUrls: [],
    state: "running",
    mirror: null,
    phase: "downloading",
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

describe("multi-file download progress", () => {
  test("a set names the part and keeps the aggregate byte bar", () => {
    const row = download({ bytes: 50, totalBytes: 200, partNumber: 4, partCount: 87 });
    assert.equal(
      downloadStatusText(row),
      "Part 4 of 87 · Downloading 50 B of 200 B",
    );
    assert.equal(downloadProgressLabel(row, null), "Part 4 of 87 · 25%");
  });

  test("a part still connecting keeps its place", () => {
    const row = download({ phase: "connecting", partNumber: 1, partCount: 2 });
    assert.equal(downloadStatusText(row), "Part 1 of 2 · Connecting");
  });

  test("a single file keeps the old byte and percent wording", () => {
    const row = download({ bytes: 1, totalBytes: 4 });
    assert.equal(downloadStatusText(row), "Downloading 1 B of 4 B");
    assert.equal(downloadProgressLabel(row, null), "25%");
  });

  test("an unknown set total is still honest about the part", () => {
    const row = download({ bytes: 1024, totalBytes: null, partNumber: 2, partCount: 3 });
    assert.equal(downloadStatusText(row), "Part 2 of 3 · Downloading 1.0 KB");
    assert.equal(downloadProgressLabel(row, null), "Part 2 of 3 · 1.0 KB");
  });
});
