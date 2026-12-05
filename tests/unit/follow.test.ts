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
  alignedAt,
  alignedEnd,
  alignmentVerdict,
  chapterAt,
  coveredEnd,
  followAfterScroll,
  followAfterTap,
  followAvailability,
  followExplanation,
  followStorageKey,
  formatClock,
  formatEta,
  initialFollowEnabled,
  loadFollowPreference,
  normaliseMatch,
  owedSummary,
  saveFollowPreference,
  sentenceAt,
  sentenceAtOffset,
  nearestSentenceAt,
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

function windowed(
  overrides: Partial<AlignmentArtifact> = {},
): AlignmentArtifact {
  return artifact({
    complete: false,
    pairing: "matched",
    pairingConfidence: 0.9,
    chapters: [
      {
        index: 600_000,
        title: "Part 2",
        startMs: 600_000,
        durationMs: 600_000,
        confidence: 0.9,
        sentences: [
          {
            text: "The window begins here.",
            startMs: 604_000,
            endMs: 608_000,
            confidence: 0.9,
          },
          {
            text: "It ends before the next window.",
            startMs: 608_000,
            endMs: 612_000,
            confidence: 0.9,
          },
        ],
      },
    ],
    ...overrides,
  });
}

/**
 * Two windows that overlap in audio: the first entry's text stops at 5:00 but
 * its declared audio runs to 10:00, and the next window starts at 8:20.
 */
function overlapping(overrides: Partial<AlignmentArtifact> = {}): AlignmentArtifact {
  return artifact({
    complete: false,
    pairing: "matched",
    pairingConfidence: 0.9,
    chapters: [
      {
        index: 0,
        title: "Part 1",
        startMs: 0,
        durationMs: 600_000,
        confidence: 0.9,
        sentences: [
          {
            text: "The first window's last confident words.",
            startMs: 296_000,
            endMs: 300_000,
            confidence: 0.9,
          },
        ],
      },
      {
        index: 500_000,
        title: "Part 2",
        startMs: 500_000,
        durationMs: 600_000,
        confidence: 0.9,
        sentences: [
          {
            text: "The next window begins inside the overlap.",
            startMs: 520_000,
            endMs: 540_000,
            confidence: 0.9,
          },
        ],
      },
    ],
    ...overrides,
  });
}

function status(overrides: Partial<AlignStatus["queue"]> = {}): AlignStatus {
  return {
    queue: {
      running: false,
      paused: false,
      stopped: false,
      pending: 0,
      priority: 0,
      completed: 0,
      failed: 0,
      owed: [],
      currentBookId: null,
      currentChapter: null,
      stage: null,
      window: null,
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
    assert.doesNotMatch(
      followExplanation(none, false) ?? "",
      /aligns/,
      "with nothing running, Follow must not claim the narration is aligning",
    );
    assert.match(followExplanation(none, false) ?? "", /has no alignment yet/);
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

describe("progressive windows", () => {
  test("a completed window is Followable across its whole audio span", () => {
    const artifact = windowed();
    assert.equal(alignedAt(artifact, 599_999), false);
    assert.equal(alignedAt(artifact, 600_000), false);
    assert.equal(alignedAt(artifact, 602_999), false);
    assert.equal(alignedAt(artifact, 604_000), true);
    assert.equal(alignedAt(artifact, 611_999), true);
    assert.equal(alignedAt(artifact, 612_000), true);
    assert.equal(alignedAt(artifact, 1_199_999), true);
    assert.equal(alignedAt(artifact, 1_200_000), false);
    // The text ends at 612000; the window's audio edge is where Follow stops.
    assert.equal(alignedEnd(artifact), 612_000);
    assert.equal(coveredEnd(artifact), 1_200_000);

    assert.equal(followAvailability(artifact, status(), 7, 604_000).state, "ready");
    assert.equal(
      initialFollowEnabled(
        followAvailability(artifact, status(), 7, 604_000),
        null,
      ),
      true,
    );
  });

  test("at the edge Follow says it is still aligning ahead", () => {
    const edge = followAvailability(windowed(), status(), 7, 1_300_000);
    assert.equal(edge.state, "ahead");
    assert.match(
      followExplanation(edge, true) ?? "",
      /still aligning ahead/,
    );
    assert.equal(sentenceAt(windowed(), 1_300_000), null);
  });

  test("an overlapping window with the nearest text wins the edge", () => {
    const artifact = overlapping();

    // 8:40 is inside both declared audio ranges. The first entry has no text
    // past 5:00, so the new entry's sentence is the one the voice is on.
    assert.equal(chapterAt(artifact, 530_000)?.title, "Part 2");
    assert.equal(alignedAt(artifact, 530_000), true);
    assert.equal(
      sentenceAt(artifact, 530_000)?.text,
      "The next window begins inside the overlap.",
    );
    assert.equal(
      followAvailability(artifact, status(), 7, 530_000).state,
      "ready",
    );

    // 9:50 is past both matched spans. The nearer entry (9:00, not 4:56) is
    // held; the older window's dead tail no longer stops Follow.
    assert.equal(chapterAt(artifact, 590_000)?.title, "Part 2");
    assert.equal(alignedAt(artifact, 590_000), true);
    assert.equal(
      sentenceAt(artifact, 590_000)?.text,
      "The next window begins inside the overlap.",
    );
    assert.equal(
      followAvailability(artifact, status(), 7, 590_000).state,
      "ready",
    );

    // Past the last window's audio there is still an honest edge.
    assert.equal(
      followAvailability(artifact, status(), 7, 1_300_000).state,
      "ahead",
    );
  });

  test("a window job shows the live stage and its conservative time left", () => {
    const job = alignJobLabel(
      status({
        running: true,
        currentBookId: 7,
        stage: "transcribing",
        window: {
          startMs: 600_000,
          durationMs: 600_000,
          alignedMs: 120_000,
          etaMs: 40_000,
        },
      }),
      7,
    );
    assert.match(job ?? "", /transcribing/);
    assert.match(job ?? "", /~40s left/);
    assert.equal(formatEta(40_000), "40s");
    assert.equal(formatEta(150_000), "2m 30s");
  });

  test("Follow holds the last sentence until the window's audio ends", () => {
    const artifact = windowed();
    assert.equal(sentenceAt(artifact, 611_999)?.text, "It ends before the next window.");
    assert.equal(sentenceAt(artifact, 612_000)?.text, "It ends before the next window.");
    assert.equal(sentenceAt(artifact, 1_199_999)?.text, "It ends before the next window.");
    assert.equal(sentenceAt(artifact, 1_200_000), null);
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

  test("a sentence is lit when it begins, never before", () => {
    // The book's first words are at 12.7 s; before that the voice is silence,
    // and the page must light nothing rather than the sentence to come.
    const opening = artifact({
      chapters: [
        {
          index: 0,
          title: "Opening",
          startMs: 0,
          durationMs: 60_000,
          confidence: 0.9,
          sentences: [
            {
              text: "Everyone my age remembers.",
              startMs: 12_730,
              endMs: 20_000,
              confidence: 0.9,
            },
          ],
        },
      ],
    });
    for (const before of [0, 1_000, 12_729]) {
      assert.equal(sentenceAt(opening, before), null, `at ${before} ms`);
    }
    assert.equal(sentenceAt(opening, 12_730)?.startMs, 12_730);

    // The same holds at every window: the lead is not lit either.
    const window = windowed();
    assert.equal(sentenceAt(window, 603_999), null);
    assert.equal(sentenceAt(window, 604_000)?.startMs, 604_000);

    // A started sentence is still held across the pause before the next one.
    const paused = artifact({
      chapters: [
        {
          index: 0,
          title: "Pause",
          startMs: 0,
          durationMs: 60_000,
          confidence: 0.9,
          sentences: [
            {
              text: "The lamp was lit.",
              startMs: 1_000,
              endMs: 3_000,
              confidence: 0.9,
            },
            {
              text: "Then the rain came.",
              startMs: 9_000,
              endMs: 12_000,
              confidence: 0.9,
            },
          ],
        },
      ],
    });
    // 3–9 s is silence; the spoken sentence holds, the next does not jump in.
    assert.equal(sentenceAt(paused, 6_000)?.text, "The lamp was lit.");
    assert.equal(sentenceAt(paused, 8_999)?.text, "The lamp was lit.");
    assert.equal(sentenceAt(paused, 9_000)?.text, "Then the rain came.");
  });

  test("opening the reader before the first words still lands on them", () => {
    const opening = artifact({
      chapters: [
        {
          index: 0,
          title: "Opening",
          startMs: 0,
          durationMs: 60_000,
          confidence: 0.9,
          sentences: [
            {
              text: "Everyone my age remembers.",
              startMs: 12_730,
              endMs: 20_000,
              confidence: 0.9,
            },
          ],
        },
      ],
    });
    // Nothing is spoken at 2 s, so nothing is lit…
    assert.equal(sentenceAt(opening, 2_000), null);
    // …but opening the page there chooses the words about to be said.
    assert.equal(nearestSentenceAt(opening, 2_000)?.startMs, 12_730);
    // While speaking, the two agree.
    assert.equal(nearestSentenceAt(opening, 15_000)?.startMs, 12_730);
    assert.equal(nearestSentenceAt(null, 2_000), null);
  });

  test("a tap in a paragraph maps to the sentence under the caret", () => {
    const text =
      "The lamp was lit before the rain began. It stood at the corner of the desk.";
    assert.equal(sentenceAtOffset(text, 6, SENTENCES)?.startMs, 0);
    assert.equal(sentenceAtOffset(text, 40, SENTENCES)?.startMs, 4_000);
    assert.equal(normaliseMatch("  The   lamp  "), "the lamp");
  });
});

describe("a window the map is missing", () => {
  const owed = {
    bookId: 7,
    chapterIndex: 0,
    window: { startMs: 600_000, durationMs: 600_000 },
    attempts: 1,
    dueInMs: 0,
    code: "decode failed",
    exhausted: false,
  };

  test("says a window is owed instead of claiming the map reaches further", () => {
    const summary = owedSummary([owed], 1_200_000);
    if (!summary) throw new Error("the owed window must be visible");
    assert.equal(summary.state, "retrying");
    assert.match(summary.text, /Aligned up to 20:00/);
    assert.match(summary.text, /10:00–20:00/);
    assert.match(summary.text, /still to align/);
    assert.match(summary.text, /trying again now/);
  });

  test("the retry countdown and the number of holes are in the line", () => {
    const summary = owedSummary(
      [
        { ...owed, dueInMs: 30_000 },
        { ...owed, window: { startMs: 1_200_000, durationMs: 600_000 } },
      ],
      1_800_000,
    );
    assert.match(summary?.text ?? "", /trying again in 30s/);
    assert.match(summary?.text ?? "", /and 1 more/);
    assert.equal(owedSummary([], 1_200_000), null);

    // A chaptered Book names the chapter, not a window it does not have.
    const chapter = owedSummary([{ ...owed, window: null, chapterIndex: 2 }], 1_200_000);
    assert.match(chapter?.text ?? "", /chapter 3 is still to align/);
  });

  test("a given-up window is a hole, not an alignment in progress", () => {
    const summary = owedSummary([{ ...owed, attempts: 2, exhausted: true }], 1_200_000);
    assert.equal(summary?.state, "gap");
    assert.match(summary?.text ?? "", /could not be aligned/);
    assert.match(summary?.text ?? "", /Aligned up to 20:00/);
    assert.match(
      alignJobLabel(status({ owed: [{ ...owed, exhausted: true }] }), 7) ?? "",
      /could not be aligned/,
    );
  });

  test("a clock reads a position in the recording", () => {
    assert.equal(formatClock(42_000), "0:42");
    assert.equal(formatClock(4_360_000), "1:12:40");
  });
});
