/**
 * The playhead, smoothed between the player's reports.
 *
 * The native service publishes its position once a second (`TICK_MS` in
 * `AudioService.kt`), and the browser mock ticks the same way. Follow reads
 * that number, so it can be a full tick behind the voice — and at 1.5x a tick
 * covers 1 500 ms of narration. To the listener that is the page turning after
 * the words were said.
 *
 * Each report is accurate for the instant it describes, so the honest estimate
 * between reports is that position plus the wall time since it arrived, scaled
 * by the playback rate. Only a playing state is extrapolated: a pause, a stall
 * or a seek is taken at face value, and a seek's new position is used at once
 * rather than grown from the old one.
 *
 * The estimate is only published when `keyOf` changes, so a reader that keys on
 * the spoken sentence re-renders when a new sentence begins, not four times a
 * second.
 */
import { useEffect, useRef, useState } from "react";

import type { AlignmentArtifact, PlaybackState } from "../platform";
import { chapterAt, sentenceAt } from "./follow";

/** How often the estimate is checked while the voice is moving. */
const STEP_MS = 150;

/**
 * How far past its own report the estimate may run.
 *
 * A report that stops arriving (a suspended WebView, a service that died) must
 * not let the page drift on its own for minutes, so extrapolation is capped at
 * two ticks. Past that the page waits for real evidence again.
 */
const MAX_EXTRAPOLATION_MS = 2_000;

export function useSmoothedPosition(
  state: PlaybackState | null,
  bookId: number,
  /** What the caller actually renders; a change publishes a new value. */
  keyOf: (positionMs: number) => string | number = (positionMs) => positionMs,
): number {
  const [published, setPublished] = useState(-1);
  const keyOfRef = useRef(keyOf);
  keyOfRef.current = keyOf;
  // The report the estimate grows from, and the moment it was applied.
  const anchor = useRef<{ positionMs: number; at: number } | null>(null);
  const publishedKey = useRef<string | number | null>(null);

  const publish = (positionMs: number, force = false) => {
    const key = keyOfRef.current(positionMs);
    if (!force && publishedKey.current === key) return;
    publishedKey.current = key;
    setPublished(positionMs);
  };

  useEffect(() => {
    if (!state || state.bookId !== bookId) {
      anchor.current = null;
      publishedKey.current = null;
      setPublished(-1);
      return;
    }
    // A report always restarts the estimate from its own number. That is what
    // makes a seek immediate and stops a stale anchor being carried across a
    // pause or a rate change.
    anchor.current = { positionMs: state.positionMs, at: performance.now() };
    publish(state.positionMs, true);
  }, [state, bookId]);

  useEffect(() => {
    if (!state || state.bookId !== bookId || state.status !== "playing") return;
    const timer = window.setInterval(() => {
      const current = anchor.current;
      if (!current) return;
      const elapsed = Math.min(
        Math.max(0, performance.now() - current.at),
        MAX_EXTRAPOLATION_MS,
      );
      const estimate = Math.round(
        current.positionMs + elapsed * (state.speed || 1),
      );
      publish(
        state.durationMs > 0 ? Math.min(estimate, state.durationMs) : estimate,
      );
    }, STEP_MS);
    return () => window.clearInterval(timer);
  }, [state, bookId]);

  return published;
}

/**
 * The playhead a reader should use: smoothed, but only publishing a value when
 * the sentence Follow would paint actually changes.
 *
 * Without the key, the estimate would re-render the whole reader several times
 * a second for no visible difference. With it, the page moves on the sentence
 * boundary and the bar's clock still advances once a second.
 */
export function useFollowPosition(
  state: PlaybackState | null,
  bookId: number,
  artifact: AlignmentArtifact | null | undefined,
): number {
  return useSmoothedPosition(state, bookId, (ms) => {
    const sentence = sentenceAt(artifact, ms);
    const chapter = artifact ? chapterAt(artifact, ms) : null;
    return `${sentence?.startMs ?? -1}:${chapter?.index ?? -1}:${
      ms >= 0 ? Math.floor(ms / 1_000) : -1
    }`;
  });
}
