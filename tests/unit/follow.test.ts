/**
 * Follow's decisions without a browser: the pair verdict, the state machine a
 * scroll and a sentence tap drive, and the per-Book preference.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type {
  AlignStatus,
  AlignmentArtifact,
  SentenceAlignment,
} from "../../src/platform/types.ts";
import {
  alignJobLabel,
  alignmentVerdict,
  followAfterScroll,
  followAfterTap,
  followAvailability,
  followExplanation,
  followStorageKey,
  initialFollowEnabled,
  loadFollowPreference,
  normaliseMatch,
  saveFollowPreference,
  sentenceAt,
  sentenceAtOffset,
} from "../../src/reader/follow.ts";

const SENTENCES: SentenceAlignment[] = [
  {
    text: "The lamp was lit before the rain began.",
    startMs: 0,
    endMs: 4_000,
    confidence: 0.9,
  },
  {
    text: "It stood at the corner of the desk.",
    startMs: 4_000,
    endMs: 8_000,
    confidence: 0.9,
  },
];

function artifact(
  overrides: Partial<AlignmentArtifact> = {},
): AlignmentArtifact {
  return {
    schema: 1,
    bookId: 7,
    textHash: "text",
    narrationId: "narration",
    bundleId: "align-test",
    complete: true,
    bookConfidence: 0.9,
    pairingConfidence: 0.9,
    pairing: "matched",
    chapters: [
      {
        index: 0,
        title: "Chapter One",
        startMs: 0,
        durationMs: 20_000,
        confidence: 0.9,
        sentences: SENTENCES,
      },
    ],
    updatedAt: 1,
    ...overrides,
  };
}

function status(overrides: Partial<AlignStatus["queue"]> = {}): AlignStatus {
  return {
    queue: {
      running: false,
      paused: false,
      stopped: false,
      pending: 0,
      completed: 0,
      failed: 0,
      currentBookId: null,
      currentChapter: null,
      stage: null,
      error: null,
      ...overrides,
    },
    model: {
      state: "ready",
      receivedBytes: 1,
      totalBytes: 1,
      error: null,
    },
  };
}

describe("the confidence verdict", () => {
  test("waits for a complete map and rejects low confidence", () => {
    assert.equal(alignmentVerdict(artifact({ complete: false })), "pending");
    assert.equal(alignmentVerdict(artifact()), "matched");
    assert.equal(
      alignmentVerdict(artifact({ bookConfidence: 0.2 })),
      "mismatch",
    );
    assert.equal(alignmentVerdict(null), "pending");
  });

  test("a failed probe wins and is never approximate following", () => {
    const failed = artifact({
      pairing: "mismatch",
      pairingConfidence: 0.04,
      complete: false,
    });
    assert.equal(alignmentVerdict(failed), "mismatch");
    const availability = followAvailability(failed, status(), 7);
    assert.equal(availability.state, "mismatch");
    assert.equal(followAfterTap(availability), false);
    assert.equal(
      followExplanation(availability, false),
      "This narration does not match this text.",
    );
  });
});

describe("Follow's state transitions", () => {
  test("off before an alignment, on by default once the map is usable", () => {
    const pending = followAvailability(
      null,
      status({
        running: true,
        currentBookId: 7,
        currentChapter: 2,
        stage: "transcribing",
      }),
      7,
    );
    assert.equal(pending.state, "pending");
    assert.match(pending.job ?? "", /transcribing · chapter 3/);
    assert.equal(initialFollowEnabled(pending, null), false);

    const ready = followAvailability(artifact(), status(), 7);
    assert.equal(initialFollowEnabled(ready, null), true);
    assert.equal(initialFollowEnabled(ready, false), false);
    assert.equal(
      followExplanation(ready, false),
      "Follow is off. Tap a sentence to follow again.",
    );
  });

  test("a scroll stops chasing and never seeks; a tap re-enables", () => {
    const ready = followAvailability(artifact(), status(), 7);
    assert.equal(followAfterScroll(), false);
    assert.equal(followAfterTap(ready), true);
  });

  test("no job reads as not aligned yet, with the worker's state when known", () => {
    const none = followAvailability(null, status(), 7);
    assert.equal(none.state, "none");
    assert.match(followExplanation(none, false) ?? "", /until this narration/);
    assert.match(
      alignJobLabel(status({ paused: true }), 7) ?? "",
      /paused/,
    );
    assert.match(
      alignJobLabel(status({ stopped: true }), 7) ?? "",
      /stopped/,
    );
  });

  test("the preference is per Book and survives a new reader mount", () => {
    const values = new Map<string, string>();
    const storage = {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => {
        values.set(key, value);
      },
    };
    assert.equal(loadFollowPreference(7, storage), null);
    saveFollowPreference(7, false, storage);
    saveFollowPreference(8, true, storage);
    assert.equal(followStorageKey(7), "pocketlibrary.follow.7");
    assert.equal(loadFollowPreference(7, storage), false);
    assert.equal(loadFollowPreference(8, storage), true);
    assert.equal(loadFollowPreference(9, storage), null);
  });
});

describe("the sentence under a position or a tap", () => {
  test("position picks the spoken sentence at both edges", () => {
    assert.equal(sentenceAt(artifact(), 0)?.startMs, 0);
    assert.equal(sentenceAt(artifact(), 3_999)?.startMs, 0);
    assert.equal(sentenceAt(artifact(), 4_000)?.startMs, 4_000);
    assert.equal(sentenceAt(artifact(), 20_000), null);
    assert.equal(sentenceAt(null, 0), null);
  });

  test("a tap in a paragraph maps to the sentence under the caret", () => {
    const text =
      "The lamp was lit before the rain began. It stood at the corner of the desk.";
    assert.equal(sentenceAtOffset(text, 6, SENTENCES)?.startMs, 0);
    assert.equal(sentenceAtOffset(text, 40, SENTENCES)?.startMs, 4_000);
    assert.equal(normaliseMatch("  The   lamp  "), "the lamp");
  });
});
