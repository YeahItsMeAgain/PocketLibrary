/**
 * Keep the screen awake while the listener reads along.
 *
 * The media service already keeps *playback* alive with the screen off, but a
 * listener following the page is not watching a static screen: Android's
 * display timeout locks it mid-sentence. This holds the window awake only while
 * this Book is actually playing in the foreground, and releases it on pause,
 * when a sheet is open, when the reader closes, and on unmount — so the display
 * is never held on behind the listener's back.
 *
 * The flag is `FLAG_KEEP_SCREEN_ON` on the activity's window, not a wake lock:
 * it dies with the foreground and needs no permission. A shell with no such
 * command simply never calls it.
 */
import { useEffect } from "react";

import type { PlaybackState, Platform } from "../platform";

export interface ScreenOnInput {
  platform: Pick<Platform, "playbackKeepScreenOn">;
  bookId: number;
  playback: PlaybackState | null;
  /** True while a reader sheet covers the page; the page is not being read. */
  covered: boolean;
}

/** Whether the page should hold the display awake right now. */
export function shouldKeepScreenOn(input: ScreenOnInput): boolean {
  return (
    input.playback !== null &&
    input.playback.bookId === input.bookId &&
    input.playback.status === "playing" &&
    !input.covered
  );
}

/** Ask the shell to hold or release the window, ignoring an absent command. */
export async function applyKeepScreenOn(input: ScreenOnInput): Promise<void> {
  const keep = input.platform.playbackKeepScreenOn;
  if (!keep) return;
  try {
    await keep.call(input.platform, shouldKeepScreenOn(input));
  } catch {
    // A window that cannot be flagged is only the platform's own timeout; the
    // reader still works, and the next state change tries again.
  }
}

/** Hold the display awake wherever this Book is the one playing. */
export function useKeepScreenOn(
  platform: Pick<Platform, "playbackKeepScreenOn">,
  bookId: number,
  playback: PlaybackState | null,
  covered: boolean,
): void {
  useEffect(() => {
    void applyKeepScreenOn({ platform, bookId, playback, covered });
    return () => {
      void applyKeepScreenOn({ platform, bookId, playback: null, covered: false });
    };
  }, [platform, bookId, playback, covered]);
}
