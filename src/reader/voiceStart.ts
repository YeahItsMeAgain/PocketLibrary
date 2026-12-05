/**
 * The reader's first page when there is no page place of its own.
 *
 * A Book that has only ever been listened to has no reader locator. The
 * alignment map is the only honest translation from the voice's millisecond to
 * a sentence, and that sentence's section is where the page opens. A percentage
 * of two differently paced timelines is not a place, which is why the old
 * shared-fraction seek is gone.
 */
import { platform, type AlignmentArtifact, type PlaybackState } from "../platform";
import { nearestSentenceAt } from "./follow";
import { findSentenceCfi } from "./followDom";
import type { FoliateView } from "./foliate";
import { voiceAnchorMs } from "./voiceAnchor";

export async function resolveVoiceStart(
  view: FoliateView,
  bookId: number,
  positionMs: number,
  artifact: AlignmentArtifact | null,
): Promise<string | null> {
  if (positionMs < 0) return null;
  const map =
    artifact ?? (await platform.alignArtifact(bookId).catch(() => null));
  const sentence = nearestSentenceAt(map, positionMs);
  if (!sentence) return null;
  return findSentenceCfi(view, sentence.text, {
    section: sentence.section,
    direction: "nearest",
  });
}

/**
 * The reader's first page for the Book's narration, from the best place known.
 *
 * The live player wins when it is on this Book, except for the state a freshly
 * started service reports: 0 while it buffers. With no player at all — Read
 * pressed from the shelf — the millisecond the last listen saved is the place.
 */
export async function resolveVoiceStartAtPlayhead(
  view: FoliateView,
  bookId: number,
  playback: PlaybackState | null,
  artifact: AlignmentArtifact | null,
): Promise<string | null> {
  const live =
    playback?.bookId === bookId && playback.positionMs >= 0
      ? playback.positionMs
      : null;
  // Only ask for the saved millisecond when the live one cannot answer: a
  // playing Book already knows its place and should not pay another read.
  let saved: number | null = null;
  if (live === null || live === 0) {
    saved = await platform
      .readingState(bookId)
      .then((state) => state.audioPositionMs)
      .catch(() => null);
  }
  const voiceMs = voiceAnchorMs(live, saved);
  if (voiceMs === null) return null;
  return resolveVoiceStart(view, bookId, voiceMs, artifact);
}
