/**
 * Turning a Reader selection into a word lookup: one normalised word, or
 * nothing when the selection is a phrase. The core dictionary module does
 * the same normalisation for the wire word; this helper decides whether
 * the Define button is enabled and what snapshot the sheet opens with.
 */

/** The single word a quote can be looked up as, or null for a phrase. */
export function normaliseSelectionWord(quote: string): string | null {
  const cleaned = quote
    .replace(/[‘’]/g, "'")
    .trim()
    .replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "")
    .replace(/\s+/g, " ")
    .replace(/'s$/i, "")
    .trim()
    .toLowerCase();
  if (!cleaned || /\s/.test(cleaned)) return null;
  return cleaned;
}

/**
 * The sentence of `text` that contains `quote`, for the lookup sheet's
 * context line. Falls back to a window around the quote, then the start
 * of the text — always bounded so a whole chapter block cannot flood the
 * sheet.
 */
export function sentenceContaining(text: string, quote: string): string {
  const normalizedText = text.replace(/\s+/g, " ").trim();
  const needle = quote.replace(/\s+/g, " ").trim().toLowerCase();
  if (!needle) return normalizedText.slice(0, 320);
  const sentences =
    normalizedText.match(/[^.!?…]+[.!?…]+["')\]]*|[^.!?…]+$/g) ?? [normalizedText];
  const found = sentences
    .map((sentence) => sentence.trim())
    .find((sentence) => sentence.toLowerCase().includes(needle));
  if (found) return found.slice(0, 320);
  const index = normalizedText.toLowerCase().indexOf(needle);
  if (index >= 0) {
    const start = Math.max(0, index - 140);
    return normalizedText.slice(start, start + 320).trim();
  }
  return normalizedText.slice(0, 320);
}
