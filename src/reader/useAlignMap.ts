/**
 * Keep the reader's alignment map current when the WebView may have missed the
 * event that produced it.
 *
 * A phone suspends the webview with the screen off while alignment keeps
 * running in the foreground service. On the way back the queue may have
 * finished a window, and the reader can still be holding the map from before
 * (or none at all) — the exact state where the bar says Follow is off "until
 * narration aligns" and never changes. Three cheap guards close that:
 *
 * 1. reload whenever the queue's completed counter moves (it is durable across
 *    missed intermediate ticks);
 * 2. poll slowly while Follow is not usable, and stop the moment it is;
 * 3. if the Book is playing with nothing queued and no map, queue the playhead
 *    once, because nothing else will.
 *
 * A deliberate Stop or Pause is respected: this only acts in the idle state.
 */
import { useEffect, useRef } from "react";

import { platform } from "../platform";
import type { AlignStatus, Narration, PlaybackState } from "../platform";
import type { FollowAvailability } from "./follow";

interface AlignMapOptions {
  bookId: number;
  narration: Narration | null;
  availability: FollowAvailability;
  status: AlignStatus | null;
  playback: PlaybackState | null;
  reload: (bookId: number) => Promise<unknown>;
}

export function useAlignMapRefresh({
  bookId,
  narration,
  availability,
  status,
  playback,
  reload,
}: AlignMapOptions): void {
  const completed = status?.queue.completed ?? 0;
  const autoStarted = useRef(false);

  useEffect(() => {
    void reload(bookId);
  }, [bookId, reload, completed]);

  useEffect(() => {
    if (!narration) return;
    if (availability.state === "ready" || availability.state === "mismatch") {
      return;
    }
    const timer = window.setInterval(() => {
      void reload(bookId);
    }, 10_000);
    return () => window.clearInterval(timer);
  }, [bookId, narration, availability.state, reload]);

  useEffect(() => {
    if (availability.state !== "none") {
      autoStarted.current = false;
      return;
    }
    if (!narration) return;
    const queue = status?.queue;
    const playing =
      playback?.bookId === bookId && playback.status === "playing";
    if (!playing || !queue) return;
    if (
      queue.stopped ||
      queue.paused ||
      queue.currentBookId !== null ||
      queue.pending > 0
    ) {
      return;
    }
    if (autoStarted.current) return;
    autoStarted.current = true;
    void platform.alignBook(bookId).catch(() => {
      autoStarted.current = false;
    });
  }, [availability.state, narration, status, playback, bookId]);
}
