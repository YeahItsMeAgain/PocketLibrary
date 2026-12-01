import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { PlaybackState } from "../../src/platform/types.ts";
import {
  listeningPosition,
  playerTarget,
} from "../../src/player/target.ts";

function state(
  bookId: number | null,
  status: PlaybackState["status"],
  positionMs = 0,
  durationMs = 5_400_000,
): PlaybackState {
  return {
    bookId,
    status,
    positionMs,
    durationMs,
    speed: 1,
    sleepTimerMinutes: null,
    sleepTimerRemainingMs: null,
    error: null,
  };
}

describe("which Book the bar is about", () => {
  test("a playing Book keeps the bar, even over another Book's reader", () => {
    assert.deepEqual(playerTarget(state(7, "playing"), 21), {
      bookId: 7,
      mode: "service",
    });
    assert.deepEqual(playerTarget(state(7, "buffering"), null), {
      bookId: 7,
      mode: "service",
    });
  });

  test("a paused Book steps aside for the Book being read", () => {
    assert.deepEqual(playerTarget(state(7, "paused"), 21), {
      bookId: 21,
      mode: "ready",
    });
  });

  test("the reader's own Book is the service's Book", () => {
    assert.deepEqual(playerTarget(state(7, "paused"), 7), {
      bookId: 7,
      mode: "service",
    });
  });

  test("a paused Book with no reader keeps the bar", () => {
    assert.deepEqual(playerTarget(state(7, "paused"), null), {
      bookId: 7,
      mode: "service",
    });
  });

  test("nothing playing and nothing read is no bar", () => {
    assert.equal(playerTarget(null, null), null);
    assert.equal(playerTarget(state(null, "idle"), null), null);
    assert.equal(playerTarget(state(7, "error"), null), null);
    assert.equal(playerTarget(state(7, "idle"), null), null);
  });

  test("a finished Book hands the bar to the reader's Book", () => {
    assert.deepEqual(playerTarget(state(7, "ended"), 21), {
      bookId: 21,
      mode: "ready",
    });
    // With no reader it stays in service mode so the "Play again" tap works.
    assert.deepEqual(playerTarget(state(7, "ended"), null), {
      bookId: 7,
      mode: "service",
    });
  });

  test("a reader alone opens the ready bar", () => {
    assert.deepEqual(playerTarget(state(null, "idle"), 21), {
      bookId: 21,
      mode: "ready",
    });
  });
});

describe("where listening resumes", () => {
  test("the exact listened millisecond wins over book progress", () => {
    assert.equal(listeningPosition("audio:540000", 5_400_000), 540_000);
  });

  test("a Book only ever read starts listening at zero", () => {
    assert.equal(listeningPosition("epubcfi(/6/4!/4/2)", 5_400_000), 0);
    assert.equal(listeningPosition(null, 5_400_000), 0);
  });

  test("a stored position past the end is clamped, junk is zero", () => {
    assert.equal(listeningPosition("audio:9000000", 5_400_000), 5_400_000);
    assert.equal(listeningPosition("audio:soon", 5_400_000), 0);
    assert.equal(listeningPosition("audio:-5", 5_400_000), 0);
  });
});
