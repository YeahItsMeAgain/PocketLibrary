/**
 * The browser mock's playback state, kept apart from the adapter's single
 * closure so `createMockPlatform` stays within its size allowlist.
 *
 * There is no wall clock. Playwright drives the service's clock through the
 * `__POCKETLIBRARY_PLAYBACK__` hook so a test can move the position, pause,
 * seek or finish without waiting. The real service owns a moving position and
 * a device proves it.
 *
 * The stored Position is the durable part: it is written to `localStorage` on
 * every transition, like the native service writing through Rust, so a page
 * reload (the browser's version of killing the app) reopens where it stopped.
 * Each Book keeps its own Position.
 */
import type {
  Narration,
  PlaybackListener,
  PlaybackState,
  ReadingStatus,
} from "../types";
import { readStored, writeStored } from "./fixtures";

export const MOCK_PLAYBACK_KEY = "pocketlibrary.mock.playback";

interface StoredPlayback {
  bookId: number | null;
  positionMs: number;
  positions: Record<string, number>;
  speed?: number;
  sleepTimerMinutes?: number | null;
  sleepTimerRemainingMs?: number | null;
}

/** The speeds the mock accepts, mirroring the shell's clamp. */
const MIN_SPEED = 0.5;
const MAX_SPEED = 3;
const MAX_SLEEP_MINUTES = 720;

function normalSpeed(value: number | undefined): number {
  if (value === undefined || !Number.isFinite(value)) return 1;
  return Math.min(MAX_SPEED, Math.max(MIN_SPEED, value));
}

function normalSleepMinutes(value: number | null | undefined): number | null {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return null;
  }
  if (value <= 0 || value > MAX_SLEEP_MINUTES) return null;
  return Math.round(value);
}

export interface MockPlaybackOptions {
  narrations: () => Map<number, Narration>;
  /** Every position the fake service takes, finished or not. */
  onPosition?: (
    bookId: number,
    positionMs: number,
    durationMs: number,
    finished: boolean,
  ) => void;
}

export interface MockPlayback {
  play(bookId: number, positionMs?: number): PlaybackState;
  pause(): PlaybackState;
  stop(): PlaybackState;
  seek(positionMs: number): PlaybackState;
  setSpeed(speed: number): PlaybackState;
  setSleepTimer(minutes: number | null): PlaybackState;
  state(): PlaybackState;
  subscribe(handler: PlaybackListener): () => void;
  /** Move the fake service's clock; `silent` models a suspended WebView. */
  advance(ms: number, silent?: boolean): PlaybackState;
  /** Jump to the current Book's last moment, as a real player would. */
  finish(): PlaybackState;
}

function clamp(value: number, durationMs: number): number {
  const lower = Math.max(0, Math.round(value));
  return durationMs > 0 ? Math.min(lower, durationMs) : lower;
}

export function createMockPlayback({
  narrations,
  onPosition,
}: MockPlaybackOptions): MockPlayback {
  const stored = readStored<StoredPlayback | null>(MOCK_PLAYBACK_KEY, null);
  const positions = new Map<number, number>(
    Object.entries(stored?.positions ?? {}).map(([id, value]) => [
      Number(id),
      value,
    ]),
  );
  let state: PlaybackState = {
    bookId: null,
    status: "idle",
    positionMs: 0,
    durationMs: 0,
    error: null,
    speed: normalSpeed(stored?.speed),
    sleepTimerMinutes: normalSleepMinutes(stored?.sleepTimerMinutes),
    sleepTimerRemainingMs:
      stored?.sleepTimerRemainingMs === null ||
      stored?.sleepTimerRemainingMs === undefined
        ? null
        : Math.max(0, stored.sleepTimerRemainingMs),
  };

  // A page reload is the browser's app kill: the service is gone, but the
  // Position it wrote is not. Reopen paused (or finished) at that Position.
  if (stored?.bookId !== null && stored?.bookId !== undefined) {
    const narration = narrations().get(stored.bookId);
    if (narration) {
      const durationMs = narration.durationMs ?? 0;
      const positionMs = clamp(stored.positionMs, durationMs);
      state = {
        ...state,
        bookId: stored.bookId,
        status:
          durationMs > 0 && positionMs >= durationMs ? "ended" : "paused",
        positionMs,
        durationMs,
      };
      positions.set(stored.bookId, positionMs);
    }
  }

  const listeners = new Set<PlaybackListener>();

  const persist = (next: PlaybackState) => {
    if (next.bookId !== null) positions.set(next.bookId, next.positionMs);
    writeStored(MOCK_PLAYBACK_KEY, {
      bookId: next.bookId,
      positionMs: next.positionMs,
      positions: Object.fromEntries(positions),
      speed: next.speed,
      sleepTimerMinutes: next.sleepTimerMinutes,
      sleepTimerRemainingMs: next.sleepTimerRemainingMs,
    });
  };

  const publish = (
    next: PlaybackState,
    silent = false,
    finished = false,
  ): PlaybackState => {
    state = next;
    persist(next);
    if (next.bookId !== null) {
      onPosition?.(
        next.bookId,
        next.positionMs,
        next.durationMs,
        finished || next.status === "ended",
      );
    }
    if (!silent) {
      for (const listener of [...listeners]) listener({ ...next });
    }
    return { ...next };
  };

  const currentBook = (): Narration | null => {
    const bookId = state.bookId;
    return bookId === null ? null : (narrations().get(bookId) ?? null);
  };

  const mock: MockPlayback = {
    play: (bookId, positionMs) => {
      const narration = narrations().get(bookId);
      if (!narration) {
        throw {
          code: "no_narration",
          message: "That Book has no narration to play.",
        };
      }
      const durationMs = narration.durationMs ?? 0;
      const sameBook = state.bookId === bookId;
      const resume =
        positionMs ??
        (sameBook ? state.positionMs : (positions.get(bookId) ?? 0));
      // A finished Book starts over when the listener presses Listen again.
      const atEnd = durationMs > 0 && resume >= durationMs - 1000;
      return publish({
        ...state,
        bookId,
        status: "playing",
        positionMs: atEnd ? 0 : clamp(resume, durationMs),
        durationMs,
        error: null,
      });
    },
    pause: () =>
      state.bookId === null || state.status === "ended"
        ? { ...state }
        : publish({ ...state, status: "paused" }),
    // Putting the transport away unloads the Book: the Position stays in the
    // stored map, but nothing is "current" any more.
    stop: () =>
      publish({
        ...state,
        bookId: null,
        status: "idle",
        positionMs: 0,
        durationMs: 0,
        error: null,
      }),
    seek: (positionMs) => {
      if (state.bookId === null) return { ...state };
      const next = clamp(positionMs, state.durationMs);
      if (state.durationMs > 0 && next >= state.durationMs) {
        return publish(
          { ...state, positionMs: next, status: "ended" },
          false,
          true,
        );
      }
      // Seeking back from the end arms the transport again, as a real player
      // does; otherwise the service keeps doing what it was doing.
      return publish({
        ...state,
        positionMs: next,
        status: state.status === "ended" ? "paused" : state.status,
      });
    },
    setSpeed: (speed) =>
      publish({ ...state, speed: normalSpeed(speed) }),
    setSleepTimer: (minutes) => {
      const chosen = normalSleepMinutes(minutes);
      return publish({
        ...state,
        sleepTimerMinutes: chosen,
        sleepTimerRemainingMs:
          chosen === null ? null : Math.round(chosen * 60_000),
      });
    },
    state: () => ({ ...state }),
    subscribe: (handler) => {
      listeners.add(handler);
      return () => {
        listeners.delete(handler);
      };
    },
    advance: (ms, silent = false) => {
      if (state.status !== "playing" && state.status !== "buffering") {
        return { ...state };
      }
      const real = Math.max(0, ms);
      // The service's clock is real time; a 2× rate moves the narration
      // twice as far. The sleep timer always counts real seconds.
      const next = clamp(
        state.positionMs + Math.round(real * state.speed),
        state.durationMs,
      );
      let remaining = state.sleepTimerRemainingMs;
      if (remaining !== null) {
        remaining = Math.max(0, remaining - real);
      }
      if (remaining === 0) {
        return publish(
          {
            ...state,
            positionMs: next,
            status: "paused",
            sleepTimerMinutes: null,
            sleepTimerRemainingMs: null,
          },
          silent,
        );
      }
      if (state.durationMs > 0 && next >= state.durationMs) {
        return publish(
          {
            ...state,
            positionMs: next,
            status: "ended",
            sleepTimerMinutes: null,
            sleepTimerRemainingMs: null,
          },
          silent,
          true,
        );
      }
      return publish(
        { ...state, positionMs: next, sleepTimerRemainingMs: remaining },
        silent,
      );
    },
    finish: () => {
      const narration = currentBook();
      const durationMs = narration?.durationMs ?? state.durationMs;
      if (state.bookId === null || durationMs <= 0) return { ...state };
      return publish(
        {
          ...state,
          positionMs: durationMs,
          status: "ended",
          sleepTimerMinutes: null,
          sleepTimerRemainingMs: null,
        },
        false,
        true,
      );
    },
  };
  installTestClock(mock);
  return mock;
}

/** What one listening tick writes to the Book's reading row. */
export interface ListeningReadingState {
  status: ReadingStatus;
  statusSource: "auto" | "manual";
  progress: number;
  locator: string | null;
  audioPositionMs: number;
}

export function listeningReadingState(
  current: { status: ReadingStatus; statusSource: "auto" | "manual"; locator?: string | null } | undefined,
  positionMs: number,
  durationMs: number,
  finished: boolean,
): ListeningReadingState {
  const position = Math.max(0, Math.round(positionMs));
  const progress = finished
    ? 1
    : durationMs > 0
      ? Math.min(0.97, position / durationMs)
      : 0;
  const status: ReadingStatus = finished
    ? "finished"
    : current?.statusSource === "manual"
      ? current.status
      : current?.status === "finished"
        ? "finished"
        : "reading";
  return {
    status,
    statusSource: current?.statusSource ?? "auto",
    progress,
    // The page stays exactly where the reader left it; only the voice's own
    // place moves.
    locator: current?.locator ?? null,
    audioPositionMs: finished ? Math.max(position, durationMs) : position,
  };
}

function installTestClock(mock: MockPlayback) {
  if (typeof window === "undefined") return;
  (
    window as unknown as {
      __POCKETLIBRARY_PLAYBACK__?: {
        advance: (ms: number, silent?: boolean) => unknown;
        finish: () => unknown;
        seek: (ms: number) => unknown;
        state: () => unknown;
      };
    }
  ).__POCKETLIBRARY_PLAYBACK__ = {
    advance: (ms, silent) => mock.advance(ms, silent),
    finish: () => mock.finish(),
    seek: (ms) => mock.seek(ms),
    state: () => mock.state(),
  };
}

/**
 * The mock's window flag: there is no activity to flag, so the last request is
 * recorded for a test to read. Writing it here keeps the mock's command table
 * inside its size budget, and it is the one place a test looks.
 */
export async function mockKeepScreenOn(on: boolean): Promise<void> {
  if (typeof window === "undefined") return;
  (
    window as unknown as { __POCKETLIBRARY_SCREEN_ON__?: boolean }
  ).__POCKETLIBRARY_SCREEN_ON__ = on;
}
