/**
 * The DOM half of Follow's chase: resolve the spoken sentence to a CFI, move
 * the page and paint the sentence while Follow is on.
 *
 * When Follow is off there is no paint at all. A lit sentence is the claim
 * "the voice is being followed here"; Follow off means that claim is not
 * being made, so the page shows plain text.
 *
 * The reader owns the refs and the lifecycle; this module owns the sequence so
 * the reader effect says only "this sentence, that direction".
 */
import { useEffect } from "react";

import type { Platform, SentenceAlignment } from "../platform";
import { formatClock } from "./follow";
import {
  findSentenceCfi,
  type SentenceSearchDirection,
} from "./followDom";
import type { FoliateView } from "./foliate";

export type FollowLogLevel = "info" | "warn";
export type FollowLogger = (level: FollowLogLevel, decision: string) => void;

export interface FollowStep {
  view: FoliateView;
  sentence: SentenceAlignment;
  /**
   * Whether Follow is on right now: move the page and paint, or do neither.
   *
   * Read after the CFI resolves, not when the step starts: Follow may be
   * switched on (or off) while a sentence search is in flight, and the newer
   * choice must win without starting a second, racing search.
   */
  chase: () => boolean;
  /** The CFI the page is anchored to, used to tell two matches apart. */
  near: string | null;
  /** Which way the voice moved since the last sentence. */
  direction: SentenceSearchDirection;
  /** Resolved sentence CFIs, keyed by start and text. */
  cache: Map<string, string>;
  /** The CFI currently painted, or null. */
  painted: string | null;
  /** True once a newer sentence owns the page. */
  cancelled: () => boolean;
  /** Mark our own jump before it starts, so its scroll is not the reader's. */
  beginChase: () => void;
  /** Keep the scroll guard up for `ms` after the jump settles. */
  endChase: (ms: number) => void;
  /** Remember the newly painted CFI for the next step. */
  paint: (cfi: string) => void;
  /** Note whether the page currently claims a sentence. */
  paintedNow: (painted: boolean) => void;
  /** Note the sentence the voice reached, even when Follow is off. */
  reached: (startMs: number) => void;
  log: FollowLogger;
}

export async function followStep(step: FollowStep): Promise<void> {
  const { view, sentence, cache } = step;
  const key = `${sentence.startMs}\u0000${sentence.text}`;
  let cfi = cache.get(key);
  if (!cfi) {
    cfi =
      (await findSentenceCfi(view, sentence.text, {
        near: step.near,
        direction: step.direction,
        section: sentence.section,
      })) ?? undefined;
    if (cfi) cache.set(key, cfi);
  }
  if (step.cancelled()) return;
  if (!cfi) {
    step.log(
      "warn",
      `jump: no CFI for sentence at ${formatClock(sentence.startMs)}`,
    );
    return;
  }
  const chase = step.chase();
  step.reached(sentence.startMs);
  if (!chase) {
    // Follow is off: no jump and no paint. Withdraw the previous sentence's
    // paint too — it was lit while Follow was on and must not outlive the
    // toggle, or the page keeps claiming a followed sentence nobody follows.
    if (step.painted) {
      await view.addAnnotation({ value: step.painted }, true).catch(() => {});
    }
    step.paintedNow(false);
    return;
  }
  if (chase) {
    step.beginChase();
    try {
      await view.goTo(cfi);
    } catch {
      // A structural CFI can miss after a reflow; the next tick retries.
      step.log(
        "warn",
        `jump: goTo failed for sentence at ${formatClock(sentence.startMs)}`,
      );
    } finally {
      // foliate's container scroll event can arrive a frame after the
      // programmatic jump. Keep the guard briefly so that scroll is ours, not
      // the reader's; a later user scroll still stops Follow.
      step.endChase(600);
    }
    if (step.cancelled()) return;
  }
  if (step.painted && step.painted !== cfi) {
    await view.addAnnotation({ value: step.painted }, true).catch(() => {});
  }
  step.paint(cfi);
  await view.addAnnotation({ value: cfi, kind: "follow" }).catch(() => {});
  // The paint is removed at the next step, which is why a stop has to say so
  // explicitly instead of waiting for a sentence that may never come.
  step.paintedNow(true);
}

/**
 * Withdraw the highlight when the voice is not inside any mapped sentence.
 *
 * The paint used to be cleared only when a *newer* sentence replaced it
 * (`followStep`'s "remove the previous"). So when Follow stopped — a jump into
 * a stretch the map does not cover, the voice leaving the aligned text, the map
 * still being worked on — the page kept one sentence lit indefinitely while the
 * narration read somewhere else entirely. The owner saw exactly that: the paint
 * still on "I didn't know anything about who Aech was" while the voice read
 * "It was an unspoken rule among gunters", seventeen sentences later.
 *
 * A highlight is a claim about what is being said *now*. When nothing is being
 * said from this map, the honest page has no claim on it, so the last sentence
 * is withdrawn and the reader sees the text with no false marker.
 */
export async function clearFollowPaint(step: {
  view: FoliateView;
  painted: string | null;
  clear: () => void;
}): Promise<void> {
  if (!step.painted) return;
  await step.view
    .addAnnotation({ value: step.painted }, true)
    .catch(() => {});
  step.clear();
}

/** The sentence search's direction from the previous spoken sentence. */
export function followDirection(
  lastStartMs: number | null,
  startMs: number,
): SentenceSearchDirection {
  if (lastStartMs === null || startMs === lastStartMs) return "nearest";
  return startMs > lastStartMs ? "forward" : "back";
}

/** Why Follow moved, waited or stopped, in the alignment log's own style. */
export function logFollowDecision(
  platform: Pick<Platform, "logDiagnostic">,
  bookId: number,
  positionMs: number | null,
  level: FollowLogLevel,
  decision: string,
): void {
  const position = positionMs === null ? "unknown" : formatClock(positionMs);
  void platform
    .logDiagnostic(
      level,
      "align.follow",
      `book ${bookId} ${decision} at ${position}`,
    )
    .catch(() => {});
}

/**
 * React wrapper for one chase step per spoken sentence.
 *
 * Owns the "one search in flight per sentence" guard and the shared refs, so the
 * reader's effect is a single call. The testable core is [`followStep`].
 */
export function useFollowChase(config: {
  ready: boolean;
  available: boolean;
  enabled: boolean;
  /** Read live at chase time: Follow may be turned on mid-search. */
  followNow: () => boolean;
  sentence: SentenceAlignment | null;
  /** The sentence the reader now believes is spoken, read at resolve time. */
  currentSentence: () => SentenceAlignment | null;
  view: () => FoliateView | null;
  refs: {
    /** The sentence whose search is in flight. */
    inFlight: { current: number | null };
    /** Whether the page is ours right now. */
    following: { current: boolean };
    /** The CFI Follow last painted. */
    cfi: { current: string | null };
    /**
     * Whether the page currently claims a sentence.
     *
     * Kept apart from `cfi` because the CFI is also the search anchor for the
     * next sentence; forgetting it would make the next search start from the
     * page instead of from where the voice was.
     */
    painted: { current: boolean };
    /** The page's own CFI, when Follow is off. */
    pageCfi: { current: string | null };
    /** The sentence the voice last reached. */
    start: { current: number | null };
  };
  cache: Map<string, string>;
  /** True when Follow was on at the start of this step; picks the anchor. */
  chaseAtStart: boolean;
  /** A restore timer that must not drag the page back. */
  cancelRestore: () => void;
  chase: { begin: () => void; end: (ms: number) => void };
  log: FollowLogger;
}): void {
  useEffect(() => {
    const { sentence, refs } = config;
    if (!config.ready) return;
    // Nothing is being spoken from this map any more, or Follow is off:
    // withdraw the highlight rather than leave the page claiming a sentence
    // from somewhere else — or a followed sentence while Follow is off.
    if (!config.enabled || !config.available || !sentence) {
      if (!refs.painted.current) return;
      refs.painted.current = false;
      void clearFollowPaint({
        view: config.view() as FoliateView,
        painted: refs.cfi.current,
        // The CFI is *kept*: it records where the voice was last mapped, and it
        // is the next sentence search's anchor. Forgetting it made the next
        // search start from the visible page — the stale place — which is how a
        // withdrawn paint used to turn into a wrong one.
        clear: () => {},
      }).catch(() => {});
      return;
    }
    const view = config.view();
    if (!view) return;
    if (refs.inFlight.current === sentence.startMs) return;
    refs.inFlight.current = sentence.startMs;
    void followStep({
      view,
      sentence,
      chase: config.followNow,
      near:
        config.chaseAtStart
          ? (refs.cfi.current ?? refs.pageCfi.current)
          : (refs.pageCfi.current ?? refs.cfi.current),
      direction: followDirection(refs.start.current, sentence.startMs),
      cache: config.cache,
      painted: refs.cfi.current,
      // Read at resolve time: a search already in flight must abandon its
      // paint and jump when a newer sentence owns the page — or when there is
      // no sentence at all, which is a stop, not a match. Without the null
      // case a jump out of the map let the old step finish and repaint the
      // sentence the page had just withdrawn.
      cancelled: () => config.currentSentence()?.startMs !== sentence.startMs,
      beginChase: () => {
        refs.following.current = true;
        config.cancelRestore();
        config.chase.begin();
      },
      endChase: config.chase.end,
      paint: (cfi) => {
        refs.cfi.current = cfi;
      },
      paintedNow: (painted) => {
        refs.painted.current = painted;
      },
      reached: (startMs) => {
        refs.start.current = startMs;
      },
      log: config.log,
    })
      .catch(() => {})
      .finally(() => {
        if (refs.inFlight.current === sentence.startMs) {
          refs.inFlight.current = null;
        }
      });
    // Key on the sentence's start, not the object: `sentenceAt` returns a fresh
    // object every render, and the original effect re-ran only when the spoken
    // sentence actually changed. `sentence` itself is read from this render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    config.ready,
    config.available,
    config.enabled,
    config.sentence?.startMs,
    config.log,
  ]);
}
