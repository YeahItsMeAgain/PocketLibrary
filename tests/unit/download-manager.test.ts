import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Download } from "../../src/platform/types.ts";
import {
  aggregateDownloadRate,
  downloadActiveCount,
  downloadFormatLabel,
  downloadManagerOrder,
  downloadMetaText,
  downloadSourceLabel,
  downloadStateLabel,
  downloadSummary,
  downloadSummaryText,
} from "../../src/downloads/manager.ts";

function download(overrides: Partial<Download> = {}): Download {
  return {
    id: 1,
    md5: "libgen:big-book",
    title: "Big Book",
    authors: ["Alice Feeney"],
    year: 2021,
    format: "epub",
    source: "libgen",
    mirrorUrls: [],
    state: "running",
    mirror: null,
    phase: "downloading",
    bytes: 1024,
    totalBytes: 2048,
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

describe("download manager labels", () => {
  test("an audio file is an audiobook and a reading file is a book", () => {
    assert.equal(downloadFormatLabel(download()), "Book");
    assert.equal(downloadFormatLabel(download({ format: "audio" })), "Audiobook");
  });

  test("a torrent row says torrent, not web", () => {
    assert.equal(
      downloadSourceLabel(
        download({ md5: "torrent:abc", source: "torrent" }),
      ),
      "Torrent",
    );
    assert.equal(downloadSourceLabel(download()), "Web");
  });

  test("state is a word, not only a colour", () => {
    assert.equal(downloadStateLabel(download({ state: "queued" })), "Queued");
    assert.equal(downloadStateLabel(download({ state: "running" })), "Downloading");
    assert.equal(downloadStateLabel(download({ state: "completed" })), "Landed");
    assert.equal(
      downloadStateLabel(download({ state: "completed" }), true),
      "Preparing",
    );
    assert.equal(downloadStateLabel(download({ state: "failed" })), "Failed");
    assert.equal(downloadStateLabel(download({ state: "cancelled" })), "Cancelled");
  });
});

describe("download manager meta line", () => {
  test("running rows name bytes, total, percent and rate", () => {
    assert.equal(
      downloadMetaText(download(), 1024),
      "1.0 KB of 2.0 KB · 50% · 1.0 KB/s",
    );
  });

  test("an unknown total keeps the byte counter and rate", () => {
    assert.equal(
      downloadMetaText(download({ totalBytes: null, bytes: 4096 }), 2048),
      "4.0 KB · 2.0 KB/s",
    );
  });

  test("no bar or byte line before a transfer has something to draw", () => {
    assert.equal(
      downloadMetaText(
        download({ phase: "connecting", bytes: 0, totalBytes: null }),
        0,
      ),
      null,
    );
    assert.equal(downloadMetaText(download({ state: "queued" }), 0), null);
  });

  test("a landed row names its saved file or the duplicate outcome", () => {
    assert.equal(
      downloadMetaText(
        download({
          state: "completed",
          filename: "Alice Feeney - Big Book (2021).epub",
        }),
        0,
      ),
      "Saved as Alice Feeney - Big Book (2021).epub",
    );
    assert.equal(downloadMetaText(download({ state: "completed" }), 0), "Landed in your library folder.");
    assert.equal(
      downloadMetaText(
        download({ state: "completed", errorCode: "duplicate" }),
        0,
      ),
      "The existing copy stays on your shelf.",
    );
  });
});

describe("download manager summary", () => {
  const rows = [
    download({ id: 1, state: "running", createdAt: 10 }),
    download({ id: 2, state: "running", createdAt: 20 }),
    download({ id: 3, state: "queued", createdAt: 30 }),
    download({ id: 4, state: "failed", createdAt: 40 }),
    download({ id: 5, state: "completed", createdAt: 50 }),
    download({ id: 6, state: "cancelled", createdAt: 60 }),
  ];

  test("counts each state once", () => {
    assert.deepEqual(downloadSummary(rows), {
      active: 3,
      running: 2,
      queued: 1,
      failed: 1,
      completed: 1,
    });
    assert.equal(downloadActiveCount(rows), 3);
  });

  test("the summary names active work and the aggregate rate", () => {
    assert.equal(
      downloadSummaryText(rows, 3072),
      "2 downloading · 1 queued · 3.0 KB/s",
    );
    assert.equal(downloadSummaryText(rows), "2 downloading · 1 queued");
  });

  test("nothing active still reports what needs a person", () => {
    assert.equal(
      downloadSummaryText([download({ state: "failed" })]),
      "Nothing on the way · 1 to retry.",
    );
    assert.equal(
      downloadSummaryText([download({ state: "completed" })]),
      "Nothing on the way · everything has landed.",
    );
    assert.equal(downloadSummaryText([]), "Nothing on the way just now.");
  });

  test("only running rows contribute a rate", () => {
    const rates = new Map([
      [1, 1024],
      [3, 4096],
      [5, 4096],
    ]);
    assert.equal(aggregateDownloadRate(rows, rates), 1024);
  });
});

describe("download manager order", () => {
  test("running, queued, failed, cancelled, landed; newest first inside a group", () => {
    const ordered = downloadManagerOrder([
      download({ id: 1, state: "completed", createdAt: 1 }),
      download({ id: 2, state: "cancelled", createdAt: 2 }),
      download({ id: 3, state: "failed", createdAt: 3 }),
      download({ id: 4, state: "queued", createdAt: 4 }),
      download({ id: 5, state: "running", createdAt: 5 }),
      download({ id: 6, state: "running", createdAt: 6 }),
    ]);
    assert.deepEqual(
      ordered.map((row) => row.id),
      [6, 5, 4, 3, 2, 1],
    );
  });
});
