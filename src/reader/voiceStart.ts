/**
 * The reader's first page when there is no page place of its own.
 *
 * A Book that has only ever been listened to has no reader locator. The
 * alignment map is the only honest translation from the voice's millisecond to
 * a sentence, and that sentence's section is where the page opens. A percentage
 * of two differently paced timelines is not a place, which is why the old
 * shared-fraction seek is gone.
 */
import { platform, type AlignmentArtifact } from "../platform";
import { sentenceAt } from "./follow";
import { findSentenceCfi } from "./followDom";
import type { FoliateView } from "./foliate";

export async function resolveVoiceStart(
  view: FoliateView,
  bookId: number,
  positionMs: number,
  artifact: AlignmentArtifact | null,
): Promise<string | null> {
  if (positionMs < 0) return null;
  const map =
    artifact ?? (await platform.alignArtifact(bookId).catch(() => null));
  const sentence = sentenceAt(map, positionMs);
  if (!sentence) return null;
  return findSentenceCfi(view, sentence.text, {
    section: sentence.section,
    direction: "nearest",
  });
}
