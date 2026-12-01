/**
 * Which Book the ambient player is about, and where it stands.
 *
 * Two things want the same bar: the service (the Book actually moving) and the
 * page (the Book open in the reader, which may be a narration that is not
 * playing). The rule that keeps them from fighting:
 *
 * - A Book that is *playing* keeps the bar wherever the listener goes, even
 *   into another Book's reader, because that bar is the only pause button.
 * - Otherwise the book in front of the reader wins: its bar resumes from the
 *   Book's own listening position, and a paused player for another Book steps
 *   aside the same way it already does for another Book's Flip.
 * - With nothing playing and no reader, there is nothing to show.
 *
 * `ready` never autoplays. It is the transport waiting for a tap, not a
 * decision taken for the listener.
 */
import type { PlaybackState } from "../platform";

export type PlayerMode = "service" | "ready";

export interface PlayerTarget {
  bookId: number;
  mode: PlayerMode;
}

/** Statuses that are not a transport worth showing. */
const QUIET = new Set(["idle", "error"]);

/** A player the listener can pause right now. */
function isMoving(state: PlaybackState | null): boolean {
  return state?.status === "playing" || state?.status === "buffering";
}

export function playerTarget(
  state: PlaybackState | null,
  readerBookId: number | null,
): PlayerTarget | null {
  const serviceBook = state?.bookId ?? null;
  const serviceLive = state !== null && serviceBook !== null && !QUIET.has(state.status);
  if (serviceLive && (isMoving(state) || readerBookId === null || readerBookId === serviceBook)) {
    return { bookId: serviceBook, mode: "service" };
  }
  if (readerBookId !== null) {
    return { bookId: readerBookId, mode: "ready" };
  }
  if (serviceLive) {
    return { bookId: serviceBook, mode: "service" };
  }
  return null;
}

/**
 * Where listening will start for a Book that is not loaded.
 *
 * The shared Position carries the exact millisecond of the last listen in an
 * `audio:<ms>` locator; a Book only ever read has none, and playback starts at
 * zero for it. Showing a fraction converted from reading progress would name a
 * position the player would not use.
 */
export function listeningPosition(
  locator: string | null | undefined,
  durationMs: number,
): number {
  const match = /^audio:(\d+)$/.exec((locator ?? "").trim());
  if (!match) return 0;
  const position = Number(match[1]);
  if (!Number.isFinite(position) || position < 0) return 0;
  return durationMs > 0 ? Math.min(position, durationMs) : position;
}
