/**
 * The preview player without a browser: one clip at a time, a capped window,
 * and honest "unavailable" rows.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { AudioPreview, LibgenResult } from "../../src/platform/types.ts";
import {
  AudioPreviewController,
  PREVIEW_SECONDS,
  previewSupport,
  type PreviewAudio,
  type PreviewState,
} from "../../src/search/preview.ts";

function result(overrides: Partial<LibgenResult> = {}): LibgenResult {
  return {
    md5: "ia:book",
    title: "A Book",
    authors: [],
    publisher: null,
    year: null,
    language: null,
    pages: null,
    sizeText: "",
    sizeBytes: null,
    extension: "audio",
    fileId: null,
    coverUrl: null,
    source: "archive.org",
    mirrors: [],
    media: "file",
    parts: [],
    ...overrides,
  };
}

class FakeAudio implements PreviewAudio {
  src: string;
  loop = false;
  onended: PreviewAudio["onended"] = null;
  plays = 0;
  pauses = 0;
  constructor(src: string) {
    this.src = src;
  }
  play() {
    this.plays += 1;
  }
  pause() {
    this.pauses += 1;
  }
}

function harness(preview: AudioPreview | Promise<AudioPreview>) {
  const states: (PreviewState | null)[] = [];
  const audios: FakeAudio[] = [];
  const timers: { ms: number; fire: () => void }[] = [];
  const requested: number[] = [];
  const cancelled: string[] = [];
  const controller = new AudioPreviewController({
    fetchPreview: async (_result, seconds) => {
      requested.push(seconds);
      return preview;
    },
    createAudio: (src) => {
      const audio = new FakeAudio(src);
      audios.push(audio);
      return audio;
    },
    onState: (state) => states.push(state),
    setTimer: (callback, ms) => {
      timers.push({ ms, fire: callback });
      return timers.length;
    },
    clearTimer: () => {},
    cancelPreview: (key) => cancelled.push(key),
  });
  return { controller, states, audios, timers, requested, cancelled };
}

const ready: AudioPreview = {
  state: "ready",
  dataUrl: "data:audio/wav;base64,AA==",
  mimeType: "audio/wav",
  seconds: 45,
};

describe("audio preview", () => {
  test("start then stop pauses the clip and asks for one window only", async () => {
    const { controller, states, audios, timers } = harness(ready);
    await controller.toggle(result(), "ia:book");
    assert.equal(audios.length, 1);
    assert.equal(audios[0].plays, 1);
    assert.equal(states.at(-1)?.status, "playing");
    assert.equal(timers.length, 1);
    assert.ok(timers[0].ms <= PREVIEW_SECONDS * 1000);
    assert.ok(timers[0].ms >= 30_000);
    await controller.toggle(result(), "ia:book");
    assert.equal(audios[0].pauses, 1);
    assert.equal(states.at(-1), null);
  });

  test("starting another preview stops the first", async () => {
    const { controller, audios } = harness(ready);
    await controller.toggle(result(), "ia:one");
    await controller.toggle(result({ md5: "ipaudio:two" }), "ipaudio:two");
    assert.equal(audios.length, 2);
    assert.equal(audios[0].pauses, 1);
    assert.equal(audios[1].plays, 1);
  });

  test("the clock stops the clip at the end of the window", async () => {
    const { controller, audios, timers } = harness(ready);
    await controller.toggle(result(), "ia:book");
    timers[0].fire();
    assert.equal(audios[0].pauses, 1);
  });

  test("an unavailable row says why instead of playing", async () => {
    const { controller, states, audios } = harness({
      state: "unavailable",
      reason: "This source listed no playable part for a preview.",
    });
    await controller.toggle(result({ md5: "ipaudio:abc" }), "ipaudio:abc");
    assert.equal(audios.length, 0);
    assert.equal(states.at(-1)?.status, "unavailable");
    assert.match(states.at(-1)?.reason ?? "", /playable part/);
  });

  test("a torrent asks for a minute and a stop cancels its pending read", async () => {
    let release: (value: AudioPreview) => void = () => {};
    const pending = new Promise<AudioPreview>((resolve) => {
      release = resolve;
    });
    const { controller, requested, cancelled } = harness(pending);
    const torrent = result({
      md5: "torrent:abc",
      media: "torrent",
      infohash: "abc",
    });
    const run = controller.toggle(torrent, "torrent:abc");
    assert.deepEqual(requested, [60]);
    controller.stop();
    assert.deepEqual(cancelled, ["torrent:abc"]);
    release(ready);
    await run;
  });

  test("stopping a sample already playing does not cancel a finished read", async () => {
    const { controller, cancelled } = harness({ ...ready, seconds: 60 });
    await controller.toggle(result({ md5: "torrent:abc" }), "torrent:abc");
    controller.stop();
    assert.deepEqual(cancelled, []);
  });

  test("a late answer after cancel is ignored", async () => {
    let release: (value: AudioPreview) => void = () => {};
    const pending = new Promise<AudioPreview>((resolve) => {
      release = resolve;
    });
    const { controller, states, audios } = harness(pending);
    const run = controller.toggle(result(), "ia:book");
    controller.stop();
    release(ready);
    await run;
    assert.equal(audios.length, 0);
    assert.equal(states.at(-1), null);
  });

  test("support is honest about torrents, books and direct parts", () => {
    assert.equal(
      previewSupport(result({ media: "torrent", infohash: "abc" })).available,
      true,
    );
    assert.equal(
      previewSupport(result({ media: "book", extension: "epub" })).available,
      false,
    );
    assert.equal(previewSupport(result()).available, true);
    assert.equal(
      previewSupport(
        result({
          md5: "ipaudio:x",
          source: "goldenaudiobooks.com",
          parts: [{ url: "https://x/01.mp3", mirrors: [], bytes: null, durationMs: null, title: null }],
        }),
      ).available,
      true,
    );
    assert.equal(
      previewSupport(
        result({ md5: "ipaudio:x", source: "goldenaudiobooks.com", parts: [] }),
      ).available,
      false,
    );
  });
});
