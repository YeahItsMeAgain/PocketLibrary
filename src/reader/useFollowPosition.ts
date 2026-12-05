/**
 * Where the voice is, as the reader should believe it.
 *
 * The native service publishes its position once a second (`TICK_MS` in
 * `AudioService.kt`), and the browser mock ticks the same way. Reading only
 * those reports made Follow turn the page up to a tick late, which at 1.5x is
 * 1 500 ms of narration.
 *
 * Guessing the position between reports is the wrong fix. An earlier version
 * extrapolated forward from the last report, and a report that arrived late — a
 * busy main thread, a throttled WebView — let the page run *ahead* of the
 * voice: a sentence was lit before it was spoken. Being early is a lie about
 * the narration; being late is only late.
 *
 * So the position is never invented. The player is simply *asked* more often
 * than it volunteers: [`Platform.playbackState`] is a live read of the player's
 * own clock on the phone (`AudioPlugin.state` no longer returns a cached tick),
 * so polling it a few times a second gives the true position without guessing.
 * The published value is therefore always something the player said, and the
 * map's sentence is what decides whether the reader re-renders.
 */
import { useEffect, useRef, useState } from "react";

import type { AlignmentArtifact, PlaybackState, Platform } from "../platform";
import { chapterAt, sentenceAt } from "./follow";

/**
 * How often the reader asks the player where it is.
 *
 * A quarter of a second is well under a sentence, so the page turns promptly,
 * and it is four cheap reads a second rather than a redraw: the result only
 * repaints when the map's sentence changes.
 */
const POLL_MS = 250;

/**
 * The playhead to render, published only when what the caller draws changes.
 *
 * `keyOf` names the things the caller actually paints (the spoken sentence, the
 * chapter, the clock's second). A change in that key publishes a new position;
 * a reading that changes nothing visible does not re-render the reader.
 */
export function usePlaybackPosition(
  state: PlaybackState | null,
  bookId: number,
  keyOf: (positionMs: number) => string | number,
  read?: () => Promise<PlaybackState>,
): number {
  const [published, setPublished] = useState(-1);
  const keyOfRef = useRef(keyOf);
  keyOfRef.current = keyOf;
  const readRef = useRef(read);
  readRef.current = read;
  const publishedKey = useRef<string | number | null>(null);

  const publish = (positionMs: number) => {
    const key = keyOfRef.current(positionMs);
    if (publishedKey.current === key) return;
    publishedKey.current = key;
    setPublished(positionMs);
  };

  useEffect(() => {
    if (!state || state.bookId !== bookId) {
      publishedKey.current = null;
      setPublished(-1);
      return;
    }
    publish(state.positionMs);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state, bookId]);

  useEffect(() => {
    if (!state || state.bookId !== bookId || state.status !== "playing") return;
    const ask = readRef.current;
    if (!ask) return;
    let alive = true;
    const timer = window.setInterval(() => {
      void ask()
        .then((live) => {
          if (!alive || live.bookId !== bookId) return;
          publish(live.positionMs);
        })
        .catch(() => {
          // A failed read leaves the last known position in place; the next
          // tick tries again.
        });
    }, POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
    // `publish` and `readRef` are stable by construction.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state?.bookId, state?.status, bookId]);

  return published;
}

/**
 * The playhead Follow should read for this Book.
 *
 * The key is the map's own sentence, so the reader re-renders when the voice
 * crosses into a different sentence (or chapter), plus once a second so the
 * clock in the bar still moves.
 */
export function useFollowPosition(
  platform: Pick<Platform, "playbackState"> &
    Partial<Pick<Platform, "playbackPosition">>,
  state: PlaybackState | null,
  bookId: number,
  artifact: AlignmentArtifact | null | undefined,
): number {
  return usePlaybackPosition(
    state,
    bookId,
    (ms) => {
      const sentence = sentenceAt(artifact, ms);
      const chapter = artifact ? chapterAt(artifact, ms) : null;
      return `${sentence?.startMs ?? -1}:${chapter?.index ?? -1}:${
        ms >= 0 ? Math.floor(ms / 1_000) : -1
      }`;
    },
    () => (platform.playbackPosition ?? platform.playbackState).call(platform),
  );
}
