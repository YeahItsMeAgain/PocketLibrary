/**
 * The browser mock's playback state, kept apart from the adapter's single
 * closure so `createMockPlatform` stays within its size allowlist.
 *
 * There is no clock: the native service owns a moving position, but Playwright
 * only needs the seam's transitions (play, pause, seek). A device proves the
 * rest.
 */
import type { Narration, PlaybackListener, PlaybackState } from "../types";

export interface MockPlayback {
  play(bookId: number, positionMs?: number): PlaybackState;
  pause(): PlaybackState;
  seek(positionMs: number): PlaybackState;
  state(): PlaybackState;
  subscribe(handler: PlaybackListener): () => void;
}

export function createMockPlayback(
  narrations: () => Map<number, Narration>,
): MockPlayback {
  let state: PlaybackState = {
    bookId: null,
    status: "idle",
    positionMs: 0,
    durationMs: 0,
    error: null,
  };
  const listeners = new Set<PlaybackListener>();

  const publish = (next: PlaybackState): PlaybackState => {
    state = next;
    for (const listener of [...listeners]) listener({ ...next });
    return { ...next };
  };

  return {
    play: (bookId, positionMs) => {
      const narration = narrations().get(bookId);
      if (!narration) {
        throw {
          code: "no_narration",
          message: "That Book has no narration to play.",
        };
      }
      const sameBook = state.bookId === bookId;
      return publish({
        bookId,
        status: "playing",
        positionMs: positionMs ?? (sameBook ? state.positionMs : 0),
        durationMs: narration.durationMs ?? 0,
        error: null,
      });
    },
    pause: () =>
      state.bookId === null
        ? { ...state }
        : publish({ ...state, status: "paused" }),
    seek: (positionMs) =>
      state.bookId === null
        ? { ...state }
        : publish({
            ...state,
            positionMs: Math.max(0, Math.round(positionMs)),
          }),
    state: () => ({ ...state }),
    subscribe: (handler) => {
      listeners.add(handler);
      return () => {
        listeners.delete(handler);
      };
    },
  };
}
