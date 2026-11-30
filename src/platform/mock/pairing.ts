import type { Narration, NarrationCandidate, TextCandidate } from "../narration";
import type { Book } from "../types";

/** An audio-only Book the Flip may offer, including its missing-file state. */
export function mockNarrationCandidates(
  books: Book[],
  bookId: number,
  narrations: Map<number, Narration>,
  hasPosition: (book: Book) => boolean,
): NarrationCandidate[] {
  return books
    .filter(
      (book) =>
        book.format === "audio" && book.id !== bookId && narrations.has(book.id),
    )
    .map((book) => {
      const narration = narrations.get(book.id);
      return {
        bookId: book.id,
        title: book.title,
        authors: [...book.authors],
        durationMs: narration?.durationMs ?? null,
        missing: narration?.missing ?? false,
        needsConfirmation: book.labels.length > 0 || hasPosition(book),
      };
    });
}

/** The other direction: unpaired text Books an audiobook may join. */
export function mockTextCandidates(
  books: Book[],
  narrationBookId: number,
  narrations: Map<number, Narration>,
): TextCandidate[] {
  const source = books.find((book) => book.id === narrationBookId);
  if (!source || source.format !== "audio" || !narrations.has(narrationBookId)) {
    return [];
  }
  return books
    .filter(
      (book) =>
        book.format === "epub" &&
        book.id !== narrationBookId &&
        !narrations.has(book.id),
    )
    .map((book) => ({
      bookId: book.id,
      title: book.title,
      authors: [...book.authors],
    }));
}

/** Return 1 when the fake library found the book's missing narration. */
export function mockRelinkNarration(
  narrations: Map<number, Narration>,
  bookId: number,
  relinkable: Set<number>,
): number {
  const narration = narrations.get(bookId);
  if (!narration?.missing || !relinkable.has(bookId)) return 0;
  narrations.set(bookId, { ...narration, missing: false, missingFiles: [] });
  return 1;
}
