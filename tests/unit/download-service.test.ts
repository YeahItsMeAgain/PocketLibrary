/**
 * The queue-to-service decisions, without Android: which row the foreground
 * service follows, how often the bar moves, and what a finished row says.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Download } from "../../src/platform/types.ts";
import {
  SERVICE_IDLE,
  SERVICE_UPDATE_MS,
  finishedMessage,
  downloadInFlight,
  isTorrentDownload,
  nextServiceStep,
} from "../../src/downloads/service.ts";

function download(overrides: Partial<Download> = {}): Download {
  return {
    id: 1,
    md5: "torrent:0123456789abcdef0123456789abcdef01234567",
    title: "Ready Player One",
    authors: ["Ernest Cline"],
    year: 2011,
    format: "audio",
    source: "AudiobookBay",
    mirrorUrls: [],
    state: "running",
    mirror: null,
    phase: "downloading",
    bytes: 0,
    totalBytes: 1000,
    partNumber: null,
    partCount: null,
    error: null,
    errorCode: null,
    bookId: null,
    filename: null,
    createdAt: 0,
    finishedAt: null,
    ...overrides,
  };
}

describe("the row the service follows", () => {
  test("only an infohash key is a torrent", () => {
    assert.equal(isTorrentDownload(download()), true);
    assert.equal(isTorrentDownload(download({ md5: "d41d8cd98f00b204" })), false);
  });

  test("a running HTTP download holds the service too", () => {
    const row = download({
      md5: "d41d8cd98f00b204",
      source: "archive",
      format: "epub",
    });
    assert.equal(downloadInFlight([row])?.id, row.id);
  });

  test("a queued row is not started until it runs", () => {
    assert.equal(downloadInFlight([download({ state: "queued" })]), null);
  });
});

describe("service steps", () => {
  test("the first running row starts it, with its label and size", () => {
    const row = download();
    const { step, shown } = nextServiceStep(SERVICE_IDLE, [row], 1_000);
    assert.equal(step.kind, "start");
    assert.equal(step.kind === "start" ? step.download.id : null, 1);
    assert.deepEqual(shown, {
      downloadId: 1,
      bytes: 0,
      totalBytes: 1000,
      at: 1_000,
    });
  });

  test("nothing running leaves the service idle", () => {
    const { step, shown } = nextServiceStep(SERVICE_IDLE, [], 1_000);
    assert.equal(step.kind, "idle");
    assert.equal(shown.downloadId, null);
  });

  test("progress is forwarded at most once a second", () => {
    const shown = { downloadId: 1, bytes: 0, totalBytes: 1000, at: 1_000 };
    const early = nextServiceStep(shown, [download({ bytes: 100 })], 1_100);
    assert.equal(early.step.kind, "idle");
    assert.equal(early.shown.bytes, 0);

    const due = nextServiceStep(
      shown,
      [download({ bytes: 100 })],
      1_000 + SERVICE_UPDATE_MS,
    );
    assert.equal(due.step.kind, "update");
    assert.equal(due.shown.bytes, 100);
    assert.equal(due.shown.at, 1_000 + SERVICE_UPDATE_MS);
  });

  test("a total that arrives alone still moves the bar", () => {
    const shown = { downloadId: 1, bytes: 0, totalBytes: null, at: 1_000 };
    const { step } = nextServiceStep(
      shown,
      [download({ bytes: 0, totalBytes: 1000 })],
      2_000,
    );
    assert.equal(step.kind, "update");
  });

  test("an unchanged row does not rebuild the notification", () => {
    const shown = { downloadId: 1, bytes: 500, totalBytes: 1000, at: 1_000 };
    const { step, shown: next } = nextServiceStep(
      shown,
      [download({ bytes: 500 })],
      5_000,
    );
    assert.equal(step.kind, "idle");
    assert.equal(next, shown);
  });

  test("completion finishes once and then goes idle", () => {
    const shown = { downloadId: 1, bytes: 1000, totalBytes: 1000, at: 1_000 };
    const completed = download({ state: "completed", bookId: 9, bytes: 1000 });
    const first = nextServiceStep(shown, [completed], 2_000);
    assert.equal(first.step.kind, "finish");
    assert.equal(first.shown.downloadId, null);

    const second = nextServiceStep(first.shown, [completed], 2_500);
    assert.equal(second.step.kind, "idle");
  });

  test("a failed or cancelled row stops the service", () => {
    const shown = { downloadId: 1, bytes: 500, totalBytes: 1000, at: 1_000 };
    for (const state of ["failed", "cancelled", "queued"] as const) {
      const { step, shown: next } = nextServiceStep(
        shown,
        [download({ state })],
        2_000,
      );
      assert.equal(step.kind, "stop", state);
      assert.equal(next, SERVICE_IDLE);
    }
  });

  test("a row that disappeared stops the service", () => {
    const shown = { downloadId: 1, bytes: 500, totalBytes: 1000, at: 1_000 };
    const { step } = nextServiceStep(shown, [], 2_000);
    assert.equal(step.kind, "stop");
  });

  test("one torrent is followed at a time", () => {
    const shown = { downloadId: 1, bytes: 10, totalBytes: 1000, at: 1_000 };
    const other = download({ id: 2, bytes: 20 });
    const { step } = nextServiceStep(shown, [download({ bytes: 10 }), other], 2_000);
    assert.equal(step.kind, "idle");
  });
});

describe("the completion line", () => {
  test("names the book that landed", () => {
    assert.equal(
      finishedMessage(download({ state: "completed", bookId: 9 })),
      "Ready Player One is in your library.",
    );
  });

  test("admits a duplicate that was already there", () => {
    assert.equal(
      finishedMessage(download({ state: "completed", bookId: null })),
      "Ready Player One was already in your library.",
    );
  });
});
