/**
 * The listening room: the prototype's chosen Listen view.
 *
 * Jacket, title, authors, chapter, scrubber with elapsed and remaining, and
 * the transport. Every number comes from the service's report; playing,
 * pausing, seeking and the end of the Book all follow it. The mini-bar is
 * hidden while this view is open.
 */
import { useCallback, useEffect, useRef, useState } from "react";

import {
  isApiError,
  platform,
  type BookDetail,
  type Narration,
  type PlaybackStatus,
} from "../platform";
import { useLayerExit } from "../navigation";
import {
  chapterAt,
  chapterLabel,
  clampSeek,
  playbackClock,
  remainingClock,
  speedLabel,
} from "./format";
import { usePlayback } from "./PlaybackProvider";

/** The speed steps the room offers. */
const SPEEDS = [0.75, 1, 1.25, 1.5, 1.75, 2] as const;
/** The sleep-timer lengths the room offers, in minutes. */
const SLEEP_MINUTES = [15, 30, 45, 60] as const;

interface ListenViewProps {
  bookId: number;
  /** Listen in the Flip starts the audio; the mini-bar only opens the room. */
  autoplay: boolean;
  onClose: () => void;
}

function statusText(status: PlaybackStatus | null): string {
  if (status === null) return "Ready";
  if (status === "playing") return "Playing";
  if (status === "buffering") return "Buffering";
  if (status === "paused") return "Paused";
  if (status === "ended") return "Finished";
  if (status === "error") return "Playback failed";
  return "Ready";
}

export function ListenView({ bookId, autoplay, onClose }: ListenViewProps) {
  const { state, play, pause, seek, setSpeed, setSleepTimer } = usePlayback();
  const [detail, setDetail] = useState<BookDetail | null>(null);
  const [narration, setNarration] = useState<Narration | null>(null);
  const [failed, setFailed] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const autoplayLeft = useRef(autoplay);
  const close = useLayerExit(true, onClose);

  useEffect(() => {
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
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [bookId]);

  const active = state?.bookId === bookId ? state : null;
  const playing =
    active?.status === "playing" || active?.status === "buffering";
  const duration = active?.durationMs || narration?.durationMs || 0;
  const position = Math.min(active?.positionMs ?? 0, duration || Infinity);

  useEffect(() => {
    if (!autoplayLeft.current || detail === null) return;
    autoplayLeft.current = false;
    if (playing) return;
    // A finished Book starts over; a paused one resumes where it stopped.
    const restart = active?.status === "ended";
    play(bookId, restart ? 0 : undefined).catch(() => {
      /* The status line reports the service's error state. */
    });
  }, [detail, playing, active?.status, bookId, play]);

  const toggle = useCallback(async () => {
    setNotice(null);
    try {
      if (playing) {
        await pause();
      } else if (active?.status === "ended") {
        await play(bookId, 0);
      } else {
        await play(bookId);
      }
    } catch (error) {
      setNotice(
        isApiError(error) ? error.message : "Playback could not be started.",
      );
    }
  }, [active?.status, bookId, pause, play, playing]);

  const seekTo = useCallback(
    async (positionMs: number) => {
      setNotice(null);
      try {
        if (active) await seek(positionMs);
        else await play(bookId, positionMs);
      } catch (error) {
        setNotice(
          isApiError(error) ? error.message : "That position could not be set.",
        );
      }
    },
    [active, bookId, play, seek],
  );

  const skip = useCallback(
    (deltaMs: number) => void seekTo(clampSeek(position, deltaMs, duration)),
    [duration, position, seekTo],
  );

  const changeSpeed = useCallback(
    async (next: number) => {
      setNotice(null);
      try {
        await setSpeed(next);
      } catch (error) {
        setNotice(
          isApiError(error) ? error.message : "The speed could not be changed.",
        );
      }
    },
    [setSpeed],
  );

  const chooseSleep = useCallback(
    async (minutes: number | null) => {
      setNotice(null);
      try {
        await setSleepTimer(minutes);
      } catch (error) {
        setNotice(
          isApiError(error)
            ? error.message
            : "The sleep timer could not be changed.",
        );
      }
    },
    [setSleepTimer],
  );

  const chapters = narration?.chapters ?? [];
  const currentChapter = chapterAt(chapters, position);
  const chapter = chapterLabel(chapters, position);
  const status = statusText(active?.status ?? null);
  const scrubMax = Math.max(1, duration);
  const speed = state?.speed ?? 1;
  const sleepMinutes = state?.sleepTimerMinutes ?? null;
  const sleepRemaining = state?.sleepTimerRemainingMs ?? null;

  return (
    <section
      className="listen-room"
      data-testid="listen-view"
      data-status={active?.status ?? "idle"}
      role="dialog"
      aria-modal="true"
      aria-label={
        detail ? `Listening to ${detail.title}` : "The listening room"
      }
    >
      <div className="listen-head">
        <button
          type="button"
          className="listen-back"
          data-testid="listen-back"
          aria-label="Back to the Flip"
          autoFocus
          onClick={close}
        >
          <span aria-hidden="true">←</span>
        </button>
        <span className="listen-kicker">Now listening</span>
        <span className="listen-head-space" aria-hidden="true" />
      </div>

      {failed ? (
        <div className="listen-loading" role="alert">
          <p className="kicker">The listening room is dark</p>
          <p>This Book could not be opened just now.</p>
          <button type="button" className="secondary-action" onClick={close}>
            Back to the Flip
          </button>
        </div>
      ) : (
        <>
          <div className="listen-art" data-testid="listen-art">
            {detail?.coverDataUrl ? (
              <img
                src={detail.coverDataUrl}
                alt={`Cover of ${detail.title}`}
                decoding="async"
              />
            ) : (
              <div className="cover cov-lg" aria-hidden="true">
                <span className="cov-frame" />
                <span className="cov-title">{detail?.title ?? "Audiobook"}</span>
                <span className="cov-orn">❦</span>
                <span className="cov-author">
                  {detail?.authors.join(" · ") || "Unknown"}
                </span>
                <span className="cov-imprint">Pocket Library</span>
              </div>
            )}
          </div>

          <h2 className="listen-title" data-testid="listen-title">
            {detail?.title ?? "Opening…"}
          </h2>
          <p className="listen-by" data-testid="listen-authors">
            {detail
              ? detail.authors.join(" · ") || "Unknown author"
              : "Unknown author"}
          </p>
          {/* A container with no chapter marks has nothing to name here; the
              row used to fall back to "Narration", and a stale set list named
              the file's ASIN. Both are noise over the cover. */}
          {chapters.length > 0 ? (
            <p className="listen-chapter" data-testid="listen-chapter">
              {chapter}
            </p>
          ) : null}

          <div className="listen-scrub">
            <span className="listen-track" aria-hidden="true">
              <i
                style={{
                  width: `${duration > 0 ? (position / duration) * 100 : 0}%`,
                }}
              />
              <span className="listen-ticks">
                {duration > 0
                  ? chapters.map((mark, index) => (
                      <b
                        key={`${mark.startMs}-${index}`}
                        data-testid="listen-tick"
                        style={{ left: `${(mark.startMs / duration) * 100}%` }}
                      />
                    ))
                  : null}
              </span>
            </span>
            <input
              type="range"
              className="listen-range"
              data-testid="listen-scrubber"
              aria-label="Playback position"
              min={0}
              max={scrubMax}
              step={1000}
              value={Math.min(Math.round(position), scrubMax)}
              onChange={(event) => void seekTo(Number(event.target.value))}
            />
            <div className="listen-times">
              <span data-testid="listen-elapsed">
                {playbackClock(position)}
              </span>
              <span data-testid="listen-remaining">
                {remainingClock(position, duration)}
              </span>
            </div>
          </div>

          <div className="listen-transport">
            <button
              type="button"
              className="listen-skip"
              data-testid="listen-back30"
              aria-label="Back 30 seconds"
              onClick={() => skip(-30_000)}
            >
              <span aria-hidden="true">↺</span>
              <small>30</small>
            </button>
            <button
              type="button"
              className="listen-toggle"
              data-testid="listen-toggle"
              aria-label={
                playing
                  ? "Pause"
                  : active?.status === "ended"
                    ? "Play again"
                    : "Play"
              }
              onClick={() => void toggle()}
            >
              {playing ? (
                <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true">
                  <path d="M5.5 4h4v14h-4zM12.5 4h4v14h-4z" fill="currentColor" />
                </svg>
              ) : (
                <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true">
                  <path d="M6 3.5 18 11 6 18.5z" fill="currentColor" />
                </svg>
              )}
            </button>
            <button
              type="button"
              className="listen-skip"
              data-testid="listen-forward30"
              aria-label="Forward 30 seconds"
              onClick={() => skip(30_000)}
            >
              <span aria-hidden="true">↻</span>
              <small>30</small>
            </button>
          </div>

          <div className="listen-options">
            <div className="listen-option" data-testid="listen-speed">
              <span className="listen-option-label">Speed</span>
              <div
                className="listen-chips"
                role="group"
                aria-label="Playback speed"
              >
                {SPEEDS.map((value) => (
                  <button
                    key={value}
                    type="button"
                    className="listen-chip"
                    data-testid={`listen-speed-${value}`}
                    aria-pressed={Math.abs(speed - value) < 0.001}
                    onClick={() => void changeSpeed(value)}
                  >
                    {speedLabel(value)}
                  </button>
                ))}
              </div>
            </div>

            <div className="listen-option" data-testid="listen-sleep">
              <span className="listen-option-label">
                Sleep
                {sleepRemaining !== null ? (
                  <em data-testid="listen-sleep-remaining">
                    {playbackClock(sleepRemaining)}
                  </em>
                ) : null}
              </span>
              <div
                className="listen-chips"
                role="group"
                aria-label="Sleep timer"
              >
                <button
                  type="button"
                  className="listen-chip"
                  data-testid="listen-sleep-off"
                  aria-pressed={sleepMinutes === null}
                  onClick={() => void chooseSleep(null)}
                >
                  Off
                </button>
                {SLEEP_MINUTES.map((minutes) => (
                  <button
                    key={minutes}
                    type="button"
                    className="listen-chip"
                    data-testid={`listen-sleep-${minutes}`}
                    aria-pressed={sleepMinutes === minutes}
                    onClick={() => void chooseSleep(minutes)}
                  >
                    {minutes}m
                  </button>
                ))}
              </div>
            </div>
          </div>

          {chapters.length > 0 ? (
            <section
              className="listen-chapters"
              aria-labelledby="listen-chapters-title"
              data-testid="listen-chapters"
            >
              <h3 id="listen-chapters-title" className="listen-chapters-title">
                Chapters
              </h3>
              <ol className="listen-chapter-list">
                {chapters.map((item, index) => (
                  <li key={`${item.startMs}-${index}`}>
                    <button
                      type="button"
                      className="listen-chapter-item"
                      data-testid={`listen-chapter-item-${index}`}
                      aria-current={
                        currentChapter?.index === index ? "true" : undefined
                      }
                      onClick={() => void seekTo(item.startMs)}
                    >
                      <span className="listen-chapter-name">
                        {item.title.trim() || `Chapter ${index + 1}`}
                      </span>
                      <span className="listen-chapter-time">
                        {playbackClock(item.durationMs)}
                      </span>
                    </button>
                  </li>
                ))}
              </ol>
            </section>
          ) : null}

          <p className="listen-state" data-testid="listen-status" role="status">
            {status}
          </p>
          {notice ? (
            <p className="listen-notice" data-testid="listen-notice">
              {notice}
            </p>
          ) : null}
        </>
      )}
    </section>
  );
}
