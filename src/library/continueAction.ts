/**
 * The Flip offers one way on from a Book.
 *
 * A Book with a reading file opens the reader, whatever else it carries: the
 * narration is part of the reading, not a second destination. Only an
 * audio-only Book has no page to open, so its one action is Listen.
 */
import type {
  BookDetail,
  PlaybackState,
  ReadingStatus,
} from "../platform";

export type ContinueAction =
  | { kind: "read"; label: string }
  | { kind: "listen"; label: string };

export function continueAction(
  detail: Pick<BookDetail, "format" | "readingStatus">,
  playback: PlaybackState | null,
  bookId: number,
): ContinueAction {
  if (detail.format === "audio") {
    return { kind: "listen", label: listenLabel(playback, bookId) };
  }
  return { kind: "read", label: readLabel(detail.readingStatus) };
}

export function readLabel(status: ReadingStatus): string {
  if (status === "reading") return "Continue reading";
  if (status === "finished") return "Read again";
  return "Read";
}

export function listenLabel(
  playback: PlaybackState | null,
  bookId: number,
): string {
  if (playback?.bookId !== bookId) return "Listen";
  if (playback.status === "playing" || playback.status === "buffering") {
    return "Listening";
  }
  if (playback.status === "paused") return "Resume listening";
  if (playback.status === "ended") return "Listen again";
  return "Listen";
}
