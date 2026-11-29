import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { NarrationChapter } from "../../src/platform/types.ts";
import {
  chapterAt,
  chapterLabel,
  clampSeek,
  playbackClock,
  remainingClock,
  speedLabel,
} from "../../src/player/format.ts";

const CHAPTERS: NarrationChapter[] = [
  { title: "Chapter One", startMs: 0, durationMs: 1_800_000 },
  { title: "Chapter Two", startMs: 1_800_000, durationMs: 1_800_000 },
  { title: "Chapter Three", startMs: 3_600_000, durationMs: 1_800_000 },
];

describe("playback clock", () => {
  test("keeps m:ss under an hour and h:mm:ss over one", () => {
    assert.equal(playbackClock(0), "0:00");
    assert.equal(playbackClock(42_000), "0:42");
    assert.equal(playbackClock(1_905_000), "31:45");
    assert.equal(playbackClock(5_400_000), "1:30:00");
  });

  test("never shows a negative time", () => {
    assert.equal(playbackClock(-5_000), "0:00");
  });

  test("remaining counts down with the player's minus sign", () => {
    assert.equal(remainingClock(0, 5_400_000), "-1:30:00");
    assert.equal(remainingClock(1_905_000, 5_400_000), "-58:15");
    assert.equal(remainingClock(5_400_000, 5_400_000), "-0:00");
    assert.equal(remainingClock(6_000_000, 5_400_000), "-0:00");
  });
});

describe("chapters", () => {
  test("picks the chapter containing the position", () => {
    assert.deepEqual(chapterAt(CHAPTERS, 0), { index: 0, title: "Chapter One" });
    assert.deepEqual(chapterAt(CHAPTERS, 1_799_999), {
      index: 0,
      title: "Chapter One",
    });
    assert.deepEqual(chapterAt(CHAPTERS, 1_800_000), {
      index: 1,
      title: "Chapter Two",
    });
    assert.deepEqual(chapterAt(CHAPTERS, 5_000_000), {
      index: 2,
      title: "Chapter Three",
    });
  });

  test("falls back to a plain label when the container has no marks", () => {
    assert.equal(chapterAt([], 12_000), null);
    assert.equal(chapterLabel([], 12_000), "Narration");
    assert.equal(
      chapterLabel([{ title: "  ", startMs: 0, durationMs: 1_000 }], 0),
      "Chapter 1",
    );
  });

  test("a chapter tap lands exactly on its start, whatever came before", () => {
    for (const chapter of CHAPTERS) {
      assert.equal(
        clampSeek(0, chapter.startMs, 5_400_000),
        chapter.startMs,
      );
      assert.equal(chapterAt(CHAPTERS, chapter.startMs)?.title, chapter.title);
    }
  });
});

describe("skips and speed", () => {
  test("thirty-second skips stop at the narration's edges", () => {
    assert.equal(clampSeek(0, -30_000, 5_400_000), 0);
    assert.equal(clampSeek(10_000, -30_000, 5_400_000), 0);
    assert.equal(clampSeek(50_000, 30_000, 5_400_000), 80_000);
    assert.equal(clampSeek(5_390_000, 30_000, 5_400_000), 5_400_000);
  });

  test("an unknown end lets a forward skip through", () => {
    assert.equal(clampSeek(1_000, 30_000, 0), 31_000);
  });

  test("speeds read as the control labels them", () => {
    assert.equal(speedLabel(1), "1×");
    assert.equal(speedLabel(1.25), "1.25×");
    assert.equal(speedLabel(1.5), "1.5×");
    assert.equal(speedLabel(2), "2×");
  });
});
