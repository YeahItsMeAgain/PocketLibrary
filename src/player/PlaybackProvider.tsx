/**
 * The page's single subscription to the native playback service.
 *
 * The service owns the state and keeps reporting while the WebView is gone;
 * every surface (mini-bar, Listen view, Flip) reads this one context instead
 * of keeping a belief of its own. `finished` is published once per end so the
 * wall can reload the Book's gold ribbon.
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { platform, type PlaybackState } from "../platform";
import {
  dismissedBooks,
  dismissPlayer as rememberDismissal,
  restorePlayer as forgetDismissal,
} from "./dismissed";

export interface FinishedPlayback {
  bookId: number;
  /** Bumped on every end so a second listen reloads the wall again. */
  seq: number;
}

export interface ClearedReading {
  bookId: number;
  /** Bumped on every clear so the wall repaints again. */
  seq: number;
}

export interface ListenRequest {
  bookId: number;
  /** True when Listen in the Flip starts the audio; the mini-bar does not. */
  autoplay: boolean;
}

interface PlaybackContextValue {
  state: PlaybackState | null;
  play: (bookId: number, positionMs?: number) => Promise<PlaybackState>;
  pause: () => Promise<PlaybackState>;
  /** Stop and unload the transport, so nothing is "current" any more. */
  stop: () => Promise<PlaybackState>;
  seek: (positionMs: number) => Promise<PlaybackState>;
  setSpeed: (speed: number) => Promise<PlaybackState>;
  setSleepTimer: (minutes: number | null) => Promise<PlaybackState>;
  listen: ListenRequest | null;
  openListen: (bookId: number, autoplay?: boolean) => void;
  closeListen: () => void;
  /** True while a reader covers the wall. */
  readerOpen: boolean;
  /** The Book the reader has open, which owns the bar when nothing is playing. */
  readerBookId: number | null;
  setReaderBook: (bookId: number | null) => void;
  finished: FinishedPlayback | null;
  /** A Book whose reading status was cleared, for the wall to repaint. */
  cleared: ClearedReading | null;
  /** Forget this Book's reading mark: the player was put away. */
  clearReadingStatus: (bookId: number) => Promise<void>;
  /** Books whose player the listener has put away, remembered across launches. */
  dismissed: number[];
  dismissPlayer: (bookId: number) => void;
  restorePlayer: (bookId: number) => void;
}

const PlaybackContext = createContext<PlaybackContextValue | null>(null);

export function PlaybackProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<PlaybackState | null>(null);
  const [listen, setListen] = useState<ListenRequest | null>(null);
  const [readerBookId, setReaderBook] = useState<number | null>(null);
  const [finished, setFinished] = useState<FinishedPlayback | null>(null);
  const [cleared, setCleared] = useState<ClearedReading | null>(null);
  const [dismissed, setDismissed] = useState<number[]>(() => dismissedBooks());
  const previous = useRef<PlaybackState | null>(null);

  const apply = useCallback((next: PlaybackState) => {
    const was = previous.current;
    previous.current = next;
    // A focus read or a repeated JNI tick often says exactly what the page
    // already knows; committing it would re-render the whole shell mid-gesture.
    if (
      was !== null &&
      was.bookId === next.bookId &&
      was.status === next.status &&
      was.positionMs === next.positionMs &&
      was.durationMs === next.durationMs &&
      was.error === next.error &&
      was.speed === next.speed &&
      was.sleepTimerMinutes === next.sleepTimerMinutes &&
      was.sleepTimerRemainingMs === next.sleepTimerRemainingMs
    ) {
      return;
    }
    setState(next);
    if (
      next.status === "ended" &&
      next.bookId !== null &&
      was?.status !== "ended"
    ) {
      setFinished((current) => ({
        bookId: next.bookId as number,
        seq: (current?.seq ?? 0) + 1,
      }));
    }
  }, []);

  useEffect(() => {
    let alive = true;
    const unsubscribe = platform.onPlayback((next) => {
      if (alive) apply(next);
    });
    platform
      .playbackState()
      .then((next) => {
        if (alive) apply(next);
      })
      .catch(() => {});
    return () => {
      alive = false;
      void unsubscribe.then((off) => off());
    };
  }, [apply]);

  useEffect(() => {
    // A suspended WebView misses JNI ticks; on return, ask the service what it
    // is doing now instead of trusting the last event the page saw.
    const refresh = () => {
      if (document.visibilityState !== "visible") return;
      platform
        .playbackState()
        .then((next) => apply(next))
        .catch(() => {});
    };
    document.addEventListener("visibilitychange", refresh);
    window.addEventListener("focus", refresh);
    window.addEventListener("pageshow", refresh);
    return () => {
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("focus", refresh);
      window.removeEventListener("pageshow", refresh);
    };
  }, [apply]);

  const play = useCallback(
    async (bookId: number, positionMs?: number) => {
      const next = await platform.playbackPlay(bookId, positionMs);
      apply(next);
      return next;
    },
    [apply],
  );

  const pause = useCallback(async () => {
    const next = await platform.playbackPause();
    apply(next);
    return next;
  }, [apply]);

  const stop = useCallback(async () => {
    const next = await platform.playbackStop();
    apply(next);
    return next;
  }, [apply]);

  const seek = useCallback(
    async (positionMs: number) => {
      const next = await platform.playbackSeek(positionMs);
      apply(next);
      return next;
    },
    [apply],
  );

  const setSpeed = useCallback(
    async (speed: number) => {
      const next = await platform.playbackSetSpeed(speed);
      apply(next);
      return next;
    },
    [apply],
  );

  const setSleepTimer = useCallback(
    async (minutes: number | null) => {
      const next = await platform.playbackSetSleepTimer(minutes);
      apply(next);
      return next;
    },
    [apply],
  );

  const openListen = useCallback((bookId: number, autoplay = true) => {
    setListen({ bookId, autoplay });
  }, []);

  const dismissPlayer = useCallback((bookId: number) => {
    setDismissed((current) =>
      current.includes(bookId) ? current : [...current, bookId],
    );
    rememberDismissal(bookId);
  }, []);

  const restorePlayer = useCallback((bookId: number) => {
    setDismissed((current) =>
      current.includes(bookId)
        ? current.filter((id) => id !== bookId)
        : current,
    );
    forgetDismissal(bookId);
  }, []);

  const clearReadingStatus = useCallback(async (bookId: number) => {
    // The mark is the core's, so a relaunch agrees with the shelf. Publishing
    // it lets the wall drop the ribbon without waiting for a full reload.
    await platform.setReadingStatus(bookId, "unread");
    setCleared((current) => ({ bookId, seq: (current?.seq ?? 0) + 1 }));
  }, []);

  const closeListen = useCallback(() => setListen(null), []);

  const value = useMemo(
    () => ({
      state,
      play,
      pause,
      stop,
      seek,
      setSpeed,
      setSleepTimer,
      listen,
      openListen,
      closeListen,
      readerOpen: readerBookId !== null,
      readerBookId,
      setReaderBook,
      finished,
      cleared,
      clearReadingStatus,
      dismissed,
      dismissPlayer,
      restorePlayer,
    }),
    [
      state,
      play,
      pause,
      stop,
      seek,
      setSpeed,
      setSleepTimer,
      listen,
      openListen,
      closeListen,
      readerBookId,
      finished,
      cleared,
      clearReadingStatus,
      dismissed,
      dismissPlayer,
      restorePlayer,
    ],
  );

  return (
    <PlaybackContext.Provider value={value}>{children}</PlaybackContext.Provider>
  );
}

export function usePlayback(): PlaybackContextValue {
  const value = useContext(PlaybackContext);
  if (!value) {
    throw new Error("usePlayback needs a PlaybackProvider above it.");
  }
  return value;
}
