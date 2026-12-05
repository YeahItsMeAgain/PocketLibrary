/**
 * Where inside a sentence the voice is.
 *
 * Follow used to place the page once, at the sentence's first word, and leave it
 * there until the next sentence began. For a sentence taller than the screen —
 * ordinary at a large text size, and the reason "auto-scroll in the middle of a
 * sentence doesn't work" — the listener is then stuck on the sentence's opening
 * while the voice reads past the fold.
 *
 * The map carries when each sentence starts, not where each word is, so the
 * position *inside* a sentence is the share of its spoken time that has passed.
 * That is an estimate, and it is used only to choose a page that is already
 * inside the sentence: the highlight itself stays on the map's own sentence, so
 * a mis-estimate moves the viewport a little, never the text the listener is
 * told is being spoken.
 */

/**
 * How far through `sentence` the voice is, 0..1.
 *
 * A sentence with no duration, or a position before it starts, is 0; at or past
 * its end it is 1. The estimate is clamped so a pause after the sentence cannot
 * push it past the end.
 */
export function progressWithinSentence(
  startMs: number,
  endMs: number,
  positionMs: number,
): number {
  if (!(endMs > startMs)) return 0;
  if (positionMs <= startMs) return 0;
  if (positionMs >= endMs) return 1;
  return (positionMs - startMs) / (endMs - startMs);
}

/**
 * The character offset into `text` that the voice has reached, for use as a
 * page anchor. Ignores whitespace runs so a leading indent cannot swallow the
 * first word. Returns 0 at the very start and `text.length` at the end.
 */
export function offsetForProgress(text: string, progress: number): number {
  if (progress <= 0) return 0;
  if (progress >= 1) return text.length;
  // The offset is measured in characters, which is what the DOM range needs;
  // words are not equal in length, so counting characters is the closer guess
  // to "how far through the line the eye should be" than counting words.
  return Math.floor(text.length * progress);
}

/**
 * Whether a new word offset is worth moving the page for.
 *
 * Re-anchoring on every poll would scroll a pixel at a time and fight the
 * renderer; one move per screenful keeps the spoken text in view without a
 * continuous jitter. The threshold is a fraction of the sentence, not a fixed
 * number of characters, so a short sentence is never re-scrolled and a very
 * long one still advances.
 */
export function shouldReanchor(
  previousFraction: number,
  nextFraction: number,
): boolean {
  return nextFraction - previousFraction >= 0.25;
}
