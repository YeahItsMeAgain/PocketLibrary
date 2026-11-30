/**
 * The quiet transport that sits over the shelf and the reader.
 *
 * It is one global bar (never one per surface), hidden while the Listen view
 * is open and while a Flip covers the shelf: the Flip is another book's page,
 * and a paused bar for the last narration has no business on top of it. Its
 * position and status are the service's; the bar never animates a clock of its
 * own. While it is over the reader it also reserves the bottom of the reading
 * stage, so no line is permanently covered.
 */
import { useEffect, useState } from "react";

import {
  platform,
  type BookDetail,
  type Narration,
  type PlaybackStatus,
} from "../platform";
import { chapterLabel, clampSeek, playbackClock } from "./format";
import { usePlayback } from "./PlaybackProvider";

interface MiniBarProps {
  /** Only the library destination shows the bar; Search and Settings do not. */
  enabled: boolean;
}

const QUIET: ReadonlySet<PlaybackStatus> = new Set<PlaybackStatus>([
  "idle",
  "error",
]);

function statusText(status: PlaybackStatus): string {
  if (status === "ended") return "Finished";
  if (status === "buffering") return "Buffering";
  if (status === "paused") return "Paused";
  return "Playing";
}

export function MiniBar({ enabled }: MiniBarProps) {
  const { state, pause, play, seek, openListen, readerOpen, listen } =
    usePlayback();
  const [detail, setDetail] = useState<BookDetail | null>(null);
  const [narration, setNarration] = useState<Narration | null>(null);
  // The bar can be put away; the next play brings it back. Without this it
  // followed every surface with no way out, including over the shelf.
  const [putAway, setPutAway] = useState(false);
  const [leaving, setLeaving] = useState(false);

  const bookId = state?.bookId ?? null;

  useEffect(() => {
    if (bookId === null) {
      setDetail(null);
      setNarration(null);
      return;
    }
    let alive = true;
    void Promise.all([
      platform.getBookDetail(bookId),
      platform.narration(bookId),
    ])
      .then(([nextDetail, nextNarration]) => {
        if (!alive) return;
        setDetail(nextDetail);
        setNarration(nextNarration);
      })
      .catch(() => {
        // The bar can still show the service's time without a cover.
      });
    return () => {
      alive = false;
    };
  }, [bookId]);

  const visible =
    enabled &&
    listen === null &&
    state !== null &&
    state.bookId !== null &&
    !QUIET.has(state.status) &&
    !putAway;

  useEffect(() => {
    // A put-away bar is a decision about *this* pause; playing again (from the
    // room, the Flip or the bar itself) is a fresh request for it.
    if (state?.status === "playing") setPutAway(false);
  }, [state?.status, state?.bookId]);

  useEffect(() => {
    const root = document.documentElement;
    if (!visible) return;
    root.dataset.miniBar = "on";
    return () => {
      delete root.dataset.miniBar;
    };
  }, [visible]);

  // Stay mounted for the exit animation; the bar leaves the layout only when
  // its slide-down has finished.
  if ((!visible && !leaving) || state === null || state.bookId === null) {
    return null;
  }

  const chapter = chapterLabel(
    narration?.chapters ?? [],
    state.positionMs,
  );
  const duration = state.durationMs || narration?.durationMs || 0;
  const progress =
    duration > 0 ? Math.min(100, (state.positionMs / duration) * 100) : 0;
  const playing =
    state.status === "playing" || state.status === "buffering";
  const title = detail?.title ?? "Now listening";

  const toggle = async () => {
    try {
      if (playing) {
        await pause();
      } else if (state.status === "ended") {
        await play(state.bookId as number, 0);
      } else {
        await play(state.bookId as number);
      }
    } catch {
      // The service keeps its last state; the next event or focus read wins.
    }
  };

  const skip = async (deltaMs: number) => {
    try {
      await seek(clampSeek(state.positionMs, deltaMs, duration));
    } catch {
      // Same rule as the transport: the service's last state stands.
    }
  };

  return (
    <div
      className={`mini-bar${readerOpen ? " is-over-reader" : ""}${
        leaving ? " is-leaving" : ""
      }`}
      data-testid="mini-bar"
      data-status={state.status}
      onAnimationEnd={(event) => {
        if (!leaving || event.target !== event.currentTarget) return;
        setLeaving(false);
        setPutAway(true);
      }}
    >
      <button
        type="button"
        className="mini-bar-open"
        data-testid="mini-bar-open"
        aria-label={`Open the listening room for ${title}`}
        onClick={() => openListen(state.bookId as number, false)}
      >
        <span className="mini-bar-thumb" aria-hidden="true">
          {detail?.coverDataUrl ? (
            <img src={detail.coverDataUrl} alt="" decoding="async" />
          ) : (
            <span className="mini-bar-thumb-fallback">❧</span>
          )}
        </span>
        <span className="mini-bar-meta">
          <span className="mini-bar-title" data-testid="mini-bar-title">
            {title}
          </span>
          <span className="mini-bar-line">
            <span data-testid="mini-bar-chapter">{chapter}</span>
            <span className="mini-bar-dot" aria-hidden="true">·</span>
            <span data-testid="mini-bar-time">
              {playbackClock(state.positionMs)}
            </span>
            <span className="mini-bar-dot" aria-hidden="true">·</span>
            <span data-testid="mini-bar-status">
              {statusText(state.status)}
            </span>
          </span>
        </span>
      </button>
      <button
        type="button"
        className="mini-bar-skip"
        data-testid="mini-back30"
        aria-label="Back 30 seconds"
        onClick={() => void skip(-30_000)}
      >
        <span aria-hidden="true">↺</span>
      </button>
      <button
        type="button"
        className="mini-bar-skip"
        data-testid="mini-forward30"
        aria-label="Forward 30 seconds"
        onClick={() => void skip(30_000)}
      >
        <span aria-hidden="true">↻</span>
      </button>
      <button
        type="button"
        className="mini-bar-toggle"
        data-testid="mini-toggle"
        aria-label={
          playing
            ? "Pause"
            : state.status === "ended"
              ? "Play again"
              : "Play"
        }
        onClick={() => void toggle()}
      >
        {playing ? (
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M4 3h3v10H4zM9 3h3v10H9z" fill="currentColor" />
          </svg>
        ) : (
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M4 2.5 13 8l-9 5.5z" fill="currentColor" />
          </svg>
        )}
      </button>
      <button
        type="button"
        className="mini-bar-dismiss"
        data-testid="mini-bar-dismiss"
        aria-label="Put the player away"
        onClick={() => {
          if (leaving) return;
          setLeaving(true);
          if (playing) void pause().catch(() => {});
        }}
      >
        <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
          <path
            d="M2 2l8 8M10 2l-8 8"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
            fill="none"
          />
        </svg>
      </button>
      <span className="mini-bar-hair" aria-hidden="true">
        <i style={{ width: `${progress}%` }} />
      </span>
    </div>
  );
}
