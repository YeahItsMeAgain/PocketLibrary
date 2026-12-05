/**
 * Follow the voice *inside* a sentence, not only at its start.
 *
 * The chase places the page at a sentence's first word and leaves it there until
 * the next sentence begins. When a sentence is taller than the screen — ordinary
 * at a large text size, and the reason "auto-scroll in the middle of a sentence
 * doesn't work" — the listener is left looking at the sentence's opening while
 * the voice reads past the fold.
 *
 * So as the voice advances through a long sentence, check whether the point it
 * has reached is still on screen, and if not, move the page to that point. Two
 * guards keep this from fighting the reader:
 *
 * - only while Follow is on and the page is already on the spoken sentence;
 * - only once the voice has covered a quarter of the sentence since the last
 *   move, so a short sentence never moves and a long one advances in steps
 *   rather than a pixel per poll.
 *
 * The position inside a sentence is the share of its *spoken time* that has
 * passed (`progressWithinSentence`), not a second map: it chooses a viewport,
 * and the paint still marks the map's own sentence.
 */
import { useEffect, useRef } from "react";

import type { SentenceAlignment } from "../platform";
import type { FoliateView } from "./foliate";
import { cfiAtFraction, pointInView } from "./followDom";
import { progressWithinSentence, shouldReanchor } from "./followWithin";

export interface WithinSentenceInput {
  view: FoliateView;
  sentence: SentenceAlignment;
  positionMs: number;
  /** True when the page is already ours to move, or is free to take. */
  following: () => boolean;
  /** The sentence CFI already painted, or null before the first chase. */
  painted: () => string | null;
  /** The fraction last moved to, per sentence, kept by the caller. */
  lastMoved: { value: number };
  /** Mark the move as ours so its scroll is not read as a reader takeover. */
  beginChase: () => void;
  endChase: (ms: number) => void;
}

/**
 * Move the page within the spoken sentence if the voice has read past the
 * screen. Returns whether it moved; a no-op for a sentence that fits.
 */
export async function followWithinSentence(
  input: WithinSentenceInput,
): Promise<boolean> {
  const { view, sentence } = input;
  if (!input.following()) return false;
  const fraction = progressWithinSentence(
    sentence.startMs,
    sentence.endMs,
    input.positionMs,
  );
  // The start of a sentence is the chase's job, and the end has nothing left
  // to reveal; only the stretch between them needs an extra move.
  if (fraction <= 0 || fraction >= 1) return false;
  if (!shouldReanchor(input.lastMoved.value, fraction)) return false;

  const cfi = input.painted();
  if (!cfi) return false;
  let range: Range | null = null;
  let doc: Document | undefined;
  try {
    const resolved = view.resolveCFI(cfi);
    doc = view.renderer
      ?.getContents()
      .find((content) => content.index === resolved.index)?.doc;
    if (!doc) return false;
    range = resolved.anchor(doc) as Range | null;
  } catch {
    return false;
  }
  if (!range) return false;
  // The point the voice has reached is still on screen: nothing to do yet.
  if (pointInView(doc, range, fraction)) {
    input.lastMoved.value = fraction;
    return false;
  }

  // Re-anchor through the sentence's own CFI so `goTo` scrolls to the point
  // and keeps the highlight intact; searching again could find a different
  // match in a repeated passage. A CFI at the spoken fraction makes `goTo`
  // scroll to where the voice is, not to the sentence's first word.
  const at = cfiAtFraction(view, cfi, fraction) ?? cfi;
  input.beginChase();
  try {
    await view.goTo(at);
    input.lastMoved.value = fraction;
    return true;
  } catch {
    return false;
  } finally {
    input.endChase(600);
  }
}

/**
 * React wrapper: move the page within a long sentence as the voice reads it.
 *
 * Owns the per-sentence "last moved" bookkeeping so a pause cannot re-trigger a
 * move, and reads the live refs so a re-render mid-chase does not start a second
 * one. `followWithinSentence` is the testable core.
 */
export function useFollowWithinSentence(config: {
  ready: boolean;
  available: boolean;
  enabled: boolean;
  sentence: SentenceAlignment | null;
  positionMs: number;
  view: () => FoliateView | null;
  painted: () => string | null;
  /** True when the page is ours to move (Follow on, no jump in flight). */
  following: () => boolean;
  chase: {
    begin: () => void;
    end: (ms: number) => void;
  };
}): void {
  const moved = useRef<{ startMs: number; value: number }>({
    startMs: -1,
    value: 0,
  });
  useEffect(() => {
    const sentence = config.sentence;
    const view = config.view();
    if (!config.ready || !config.available || !config.enabled) return;
    if (!sentence || !view) return;
    if (moved.current.startMs !== sentence.startMs) {
      moved.current = { startMs: sentence.startMs, value: 0 };
    }
    void followWithinSentence({
      view,
      sentence,
      positionMs: config.positionMs,
      following: config.following,
      painted: config.painted,
      lastMoved: moved.current,
      beginChase: config.chase.begin,
      endChase: config.chase.end,
    }).catch(() => {});
  }, [
    config.ready,
    config.available,
    config.enabled,
    config.sentence,
    config.positionMs,
  ]);
}
