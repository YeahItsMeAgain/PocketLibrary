/**
 * The slim top bar a narrated Book gets over the reading page.
 *
 * It is chrome, not part of the page: the reader's stage begins below it, so
 * the text never scrolls under it and its width is unchanged. The centre
 * names the chapter the voice is in while this Book's audio is loaded, and
 * the page's chapter otherwise. The Follow pill writes the same per-Book
 * preference as the listening room, and is absent in a release that does not
 * ship Follow; the quiet line below it never becomes a card over the prose.
 */
import { useMemo } from "react";

import type { AlignmentArtifact, Narration } from "../platform";
import { chapterLabel } from "../player/format";
import { chapterAt, type FollowAvailability } from "./follow";
import { followShipped } from "./shipped";

interface ListenBarProps {
  bookTitle: string;
  narration: Narration;
  artifact: AlignmentArtifact | null;
  /** The Book's Position, or a negative number when another Book is loaded. */
  positionMs: number;
  /** The chapter the page is showing, when it has one. */
  pageChapter: string | undefined;
  availability: FollowAvailability;
  followReady: boolean;
  followEnabled: boolean;
  followMessage: string | null;
  followNotice: string | null;
  onClose: () => void;
  onToggleFollow: () => void;
  onUnpair: () => void;
}

export function ListenBar({
  bookTitle,
  narration,
  artifact,
  positionMs,
  pageChapter,
  availability,
  followReady,
  followEnabled,
  followMessage,
  followNotice,
  onClose,
  onToggleFollow,
  onUnpair,
}: ListenBarProps) {
  const chapter = useMemo(() => {
    if (positionMs >= 0) {
      const lined = artifact ? chapterAt(artifact, positionMs) : null;
      const title = lined?.title?.trim();
      if (title) return title;
      const label = chapterLabel(narration.chapters, positionMs).trim();
      if (label) return label;
    }
    return pageChapter?.trim() || bookTitle;
  }, [artifact, bookTitle, narration.chapters, pageChapter, positionMs]);

  const notice = followNotice ?? followMessage;

  return (
    <>
      <header className="reader-listen-bar" data-testid="reader-listen-bar">
        <button
          type="button"
          className="reader-listen-back"
          data-testid="reader-listen-back"
          aria-label="Back to the shelf"
          onClick={onClose}
        >
          <span aria-hidden="true">←</span>
          <span>Shelf</span>
        </button>
        <span
          className="reader-listen-chapter"
          data-testid="reader-listen-chapter"
          title={chapter}
        >
          {chapter}
        </span>
        {followShipped() ? (
          <button
            type="button"
            className="reader-listen-follow"
            data-testid="reader-follow-toggle"
            data-on={followReady && followEnabled ? "on" : "off"}
            data-ready={followReady ? "true" : "false"}
            aria-pressed={followReady ? followEnabled : false}
            aria-label={
              followReady
                ? `Follow ${followEnabled ? "on" : "off"}`
                : `Follow unavailable: ${
                    followMessage ?? followNotice ?? "alignment is not ready"
                  }`
            }
            title={
              followReady
                ? `Follow is ${followEnabled ? "on" : "off"}`
                : (followMessage ??
                  followNotice ??
                  "Follow is waiting for alignment")
            }
            disabled={!followReady}
            onClick={onToggleFollow}
          >
            <span className="reader-listen-follow-dot" aria-hidden="true" />
            Follow
          </button>
        ) : null}
      </header>

      {notice ? (
        <div
          className="reader-listen-notice"
          data-testid="reader-follow"
          data-state={availability.state}
          data-follow={followEnabled ? "on" : "off"}
          role="status"
          aria-live="polite"
        >
          {followNotice ? (
            <span
              className="reader-listen-notice-text"
              data-testid="reader-follow-notice"
            >
              {followNotice}
            </span>
          ) : (
            <span
              className="reader-listen-notice-text"
              data-testid="reader-follow-note"
            >
              {followMessage}
            </span>
          )}
          {availability.state === "mismatch" && !followNotice ? (
            <button
              type="button"
              className="reader-listen-notice-action"
              data-testid="reader-follow-unpair"
              onClick={onUnpair}
            >
              Unpair
            </button>
          ) : null}
        </div>
      ) : null}
    </>
  );
}
