/**
 * The quiet transport that sits over the shelf and the reader.
 *
 * It is one global bar (never one per surface), hidden while the Listen view
 * is open and while a Flip covers the shelf: the Flip is another book's page,
 * and a paused bar for the last narration has no business on top of it. Its
 * position and status are the service's; the bar never animates a clock of its
 * own. While it is over the reader it also reserves the bottom of the reading
 * stage, so no line is permanently covered.
 *
 * A Book with a narration opens its bar when it is read: the bar stands for the
 * narration in front of the reader even before anything is playing, and one tap
 * resumes from that Book's own listening position. Putting the bar away is a
 * decision, so it is kept for the Book across launches, and it clears the
 * Book's reading mark (see ./dismissed and ./target).
 */
import { useEffect, useMemo, useState } from "react";

import {
  platform,
  type BookDetail,
  type Narration,
  type PlaybackStatus,
  type ReadingState,
} from "../platform";
import { chapterLabel, clampSeek, playbackClock } from "./format";
import { usePlayback } from "./PlaybackProvider";
import { listeningPosition, playerTarget } from "./target";

interface MiniBarProps {
  /** Only the library destination shows the bar; Search and Settings do not. */
  enabled: boolean;
}

function statusText(status: PlaybackStatus): string {
  if (status === "ended") return "Finished";
  if (status === "buffering") return "Buffering";
  if (status === "paused") return "Paused";
  return "Playing";
}

export function MiniBar({ enabled }: MiniBarProps) {
  const {
    state,
    pause,
    stop,
    play,
    seek,
    openListen,
    listen,
    readerOpen,
    readerBookId,
    clearReadingStatus,
    dismissed,
    dismissPlayer,
    restorePlayer,
  } = usePlayback();
  const [detail, setDetail] = useState<BookDetail | null>(null);
  const [narration, setNarration] = useState<Narration | null>(null);
  const [reading, setReading] = useState<ReadingState | null>(null);
  const [leaving, setLeaving] = useState(false);

  const target = useMemo(
    () => playerTarget(state, readerBookId),
    [state, readerBookId],
  );
  const bookId = target?.bookId ?? null;

  useEffect(() => {
    if (bookId === null) {
      setDetail(null);
      setNarration(null);
      setReading(null);
      return;
    }
    let alive = true;
    void Promise.all([
      platform.getBookDetail(bookId),
      platform.narration(bookId),
      platform.readingState(bookId).catch(() => null),
    ])
      .then(([nextDetail, nextNarration, nextReading]) => {
        if (!alive) return;
        setDetail(nextDetail);
        setNarration(nextNarration);
        setReading(nextReading);
      })
      .catch(() => {
        // The bar can still show the service's time without a cover.
      });
    return () => {
      alive = false;
    };
  }, [bookId]);

  const listeningMs =
    target?.mode === "service"
      ? (state?.positionMs ?? 0)
      : listeningPosition(reading?.audioPositionMs, narration?.durationMs ?? 0);
  const durationMs =
    target?.mode === "service"
      ? (state?.durationMs || narration?.durationMs || 0)
      : (narration?.durationMs ?? 0);

  // A ready bar only exists for a narration that is actually there: a missing
  // recording is the Flip's business (find it again), not a transport's.
  const ready = target?.mode === "ready" && narration !== null && !narration.missing;
  const playingState =
    target?.mode === "service" ? state : null;
  const showing =
    target !== null && (target.mode === "service" || ready);

  const visible =
    enabled &&
    listen === null &&
    showing &&
    bookId !== null &&
    !dismissed.includes(bookId);

  useEffect(() => {
    // A put-away bar is a decision about *this* pause; playing again (from the
    // room, the Flip or the bar itself) is a fresh request for it.
    if (state?.status !== "playing" || state.bookId === null) return;
    restorePlayer(state.bookId);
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
  if ((!visible && !leaving) || bookId === null || target === null) {
    return null;
  }

  const chapter = chapterLabel(narration?.chapters ?? [], listeningMs);
  const progress =
    durationMs > 0 ? Math.min(100, (listeningMs / durationMs) * 100) : 0;
  const playing =
    playingState?.status === "playing" || playingState?.status === "buffering";
  const title = detail?.title ?? "Now listening";
  const done = playingState?.status === "ended";

  const toggle = async () => {
    try {
      if (playing) {
        await pause();
        return;
      }
      const next = await play(bookId, done ? 0 : undefined);
      if (next.status !== "error") restorePlayer(bookId);
    } catch {
      // The service keeps its last state; the next event or focus read wins.
    }
  };

  const skip = async (deltaMs: number) => {
    if (playingState === null) return;
    try {
      await seek(clampSeek(listeningMs, deltaMs, durationMs));
    } catch {
      // Same rule as the transport: the service's last state stands.
    }
  };

  const putItAway = async () => {
    if (leaving) return;
    setLeaving(true);
    dismissPlayer(bookId);
    // Not a pause: the transport is put away, so the shade, the media session
    // and the wall's brass frame go with it. Stopping writes the Position, and
    // that write says "reading" — so the mark is cleared *after* it, or a red
    // ribbon would appear on a Book the listener has just set down.
    if (state?.bookId === bookId) {
      await stop().catch(() => {
        // The bar's decision stands even if the service cannot be stopped.
      });
    }
    await clearReadingStatus(bookId).catch(() => {
      // The mark is the core's; the bar is put away either way.
    });
  };

  return (
    <div
      className={`mini-bar${readerOpen ? " is-over-reader" : ""}${
        leaving ? " is-leaving" : ""
      }`}
      data-testid="mini-bar"
      data-status={playingState?.status ?? "ready"}
      data-mode={target.mode}
      onAnimationEnd={(event) => {
        if (!leaving || event.target !== event.currentTarget) return;
        setLeaving(false);
      }}
    >
      <button
        type="button"
        className="mini-bar-open"
        data-testid="mini-bar-open"
        aria-label={`Open the listening room for ${title}`}
        onClick={() => {
          restorePlayer(bookId);
          openListen(bookId, false);
        }}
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
              {playbackClock(listeningMs)}
            </span>
            <span className="mini-bar-dot" aria-hidden="true">·</span>
            <span data-testid="mini-bar-status">
              {playingState ? statusText(playingState.status) : "Not playing"}
            </span>
          </span>
        </span>
      </button>
      {playingState !== null ? (
        <>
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
        </>
      ) : null}
      <button
        type="button"
        className="mini-bar-toggle"
        data-testid="mini-toggle"
        aria-label={playing ? "Pause" : done ? "Play again" : "Play"}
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
        onClick={() => void putItAway()}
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
