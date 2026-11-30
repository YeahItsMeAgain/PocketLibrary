/**
 * Small formatting helpers shared by the mini-bar and the Listen view.
 *
 * Times are always read from the service's `PlaybackState`; nothing here
 * advances a clock of its own.
 */
import type { NarrationChapter } from "../platform";

/** `m:ss`, or `h:mm:ss` once the recording passes an hour. */
export function playbackClock(positionMs: number): string {
  const total = Math.max(0, Math.floor(positionMs / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(seconds)}`
    : `${minutes}:${pad(seconds)}`;
}

/** What is left, in the player's `-h:mm:ss` shape. */
export function remainingClock(positionMs: number, durationMs: number): string {
  return `-${playbackClock(Math.max(0, durationMs - positionMs))}`;
}

export interface ChapterAt {
  index: number;
  title: string;
}

/** The chapter the Position falls in, or `null` when no marks are known. */
export function chapterAt(
  chapters: ReadonlyArray<NarrationChapter>,
  positionMs: number,
): ChapterAt | null {
  if (chapters.length === 0) return null;
  let index = 0;
  for (let i = 0; i < chapters.length; i += 1) {
    if (chapters[i].startMs <= positionMs) index = i;
    else break;
  }
  return { index, title: chapters[index].title };
}

/** A compact chapter label for the mini-bar. */
export function chapterLabel(
  chapters: ReadonlyArray<NarrationChapter>,
  positionMs: number,
): string {
  const chapter = chapterAt(chapters, positionMs);
  if (!chapter) return "Narration";
  const title = chapter.title.trim();
  if (!title) return `Chapter ${chapter.index + 1}`;
  return title;
}

/**
 * The listening room's chapter line: "Chapter 7 · The Stapletons of Merripit
 * House". A title that already numbers itself is left alone rather than
 * becoming "Chapter 7 · Chapter 7".
 */
export function chapterHeading(
  chapters: ReadonlyArray<NarrationChapter>,
  positionMs: number,
): string | null {
  const chapter = chapterAt(chapters, positionMs);
  if (!chapter) return null;
  const title = chapter.title.trim();
  const number = chapter.index + 1;
  if (!title) return `Chapter ${number}`;
  if (/^chapter\b/i.test(title)) return title;
  return `Chapter ${number} · ${title}`;
}

/**
 * A seek that stays inside the narration: skip back stops at zero, skip
 * forward stops at the end. A zero duration means "end unknown".
 */
export function clampSeek(
  positionMs: number,
  deltaMs: number,
  durationMs: number,
): number {
  const target = Math.round(positionMs + deltaMs);
  const upper = durationMs > 0 ? durationMs : Number.MAX_SAFE_INTEGER;
  return Math.max(0, Math.min(upper, target));
}

/** `1×`, `1.25×`, `1.5×` for the speed control. */
export function speedLabel(speed: number): string {
  const value = Number.isInteger(speed)
    ? speed.toFixed(0)
    : speed.toFixed(2).replace(/0$/, "");
  return `${value}×`;
}

/** `0:42` style status for the transport's accessible label. */
export function transportLabel(status: string, positionMs: number): string {
  if (status === "playing") return `Pause at ${playbackClock(positionMs)}`;
  if (status === "buffering") return "Pause while buffering";
  if (status === "paused") return `Resume at ${playbackClock(positionMs)}`;
  return "Play";
}
