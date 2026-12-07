import { useCallback, useEffect, useState } from "react";

import type { Book, Shelf } from "../platform";
import { shelfMark } from "./spine";
import { useLeanState } from "./LeanControl";

/**
 * The shelf's own lean control: discoverable, and no long press (complaint 8).
 *
 * A tap on a case's board plate puts that shelf into lean mode; the next tap
 * chooses a book, and ‹ Upright › set the angle. Each step commits through
 * `useLeanState` — the same mounted-row clamp the lift strip and the detail
 * panel use — so what the store keeps is the angle the row can render, and a
 * refusal names the room the row had.
 *
 * Nothing here lifts a book: a spine tap selects it, and the existing drag
 * still moves or stacks it. The strip keeps the drag hint's fixed slot and
 * brass palette, and its controls are thumb-sized.
 */
export function LeanShelfStrip({
  book,
  shelfLabel,
  onApplied,
  onExit,
}: {
  /** The chosen book, or null while the reader is still choosing one. */
  book: { id: number; title: string; leanDeg?: number } | null;
  /** The shelf's mark, so the strip says which case it will pose. */
  shelfLabel: string;
  /** Push the stored angle onto the wall's book list. */
  onApplied: (patch: { id: number; leanDeg: number }) => void;
  /** Leave lean mode and put the strip away. */
  onExit: () => void;
}) {
  const bookId = book?.id ?? null;
  const baseLean = book?.leanDeg ?? 0;
  // The applied angle remembers which book it belongs to: a freshly chosen
  // book must read its own stored pose on the first paint, not the previous
  // book's last step while the reset effect catches up.
  const [applied, setApplied] = useState<{
    bookId: number;
    lean: number;
  } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const stored =
    applied && applied.bookId === bookId ? applied.lean : baseLean;
  const lean = useLeanState(
    bookId ?? 0,
    stored,
    useCallback(
      (angle: number) => {
        setApplied({ bookId: bookId ?? 0, lean: angle });
        if (bookId !== null) onApplied({ id: bookId, leanDeg: angle });
      },
      [bookId, onApplied],
    ),
    setNotice,
  );
  const { step, commit, canLeft, canRight, busy } = lean;

  // A new choice starts from that book's fresh notice: the last book's
  // refusal must not read as this book's answer.
  useEffect(() => {
    setApplied(null);
    setNotice(null);
  }, [bookId]);

  return (
    <div
      className="drag-hint lean-strip lean-shelf-strip"
      data-testid="lean-shelf-strip"
      role="group"
      aria-label={`Lean books on shelf ${shelfLabel}`}
    >
      <div className="lean-shelf-head">
        <span className="lean-strip-label">Lean · Shelf {shelfLabel}</span>
        {book ? (
          <span className="lean-shelf-book" data-testid="lean-shelf-book">
            {book.title}
          </span>
        ) : null}
        <button
          type="button"
          className="lean-shelf-done"
          data-testid="lean-shelf-done"
          onClick={onExit}
        >
          Done
        </button>
      </div>
      {book ? (
        <div className="lean-shelf-controls">
          <button
            type="button"
            className="lean-step"
            data-testid="lean-shelf-left"
            aria-label="Lean the book left"
            disabled={busy || !canLeft}
            onClick={() => step(-1)}
          >
            ‹
          </button>
          <output
            className="lean-value"
            data-testid="lean-shelf-value"
            aria-live="polite"
          >
            {stored === 0
              ? "Upright"
              : `${stored > 0 ? "+" : "−"}${Math.abs(stored)}°`}
          </output>
          <button
            type="button"
            className="lean-step"
            data-testid="lean-shelf-right"
            aria-label="Lean the book right"
            disabled={busy || !canRight}
            onClick={() => step(1)}
          >
            ›
          </button>
          <button
            type="button"
            className="lean-reset"
            data-testid="lean-shelf-reset"
            disabled={busy || stored === 0}
            onClick={() => void commit(0)}
          >
            Upright
          </button>
        </div>
      ) : (
        <p className="lean-shelf-prompt" data-testid="lean-shelf-prompt">
          Tap a book on this shelf to set its angle.
        </p>
      )}
      {notice ? (
        <p
          className="lean-strip-note"
          role="status"
          data-testid="lean-shelf-note"
        >
          {notice}
        </p>
      ) : null}
    </div>
  );
}

/**
 * The wall's mount for the shelf lean strip: resolves the chosen case and book
 * from the wall's lists, and stays out of the slot while a lift owns it (the
 * drag strip is the same slot).
 */
export function ShelfLeanPanel({
  shelfId,
  bookId,
  shelves,
  books,
  suspended,
  onApplied,
  onExit,
}: {
  shelfId: number | null;
  bookId: number | null;
  shelves: readonly Shelf[];
  books: readonly Book[];
  /** A lifted book owns the strip's slot; leave it to the drag strip. */
  suspended: boolean;
  onApplied: (patch: { id: number; leanDeg: number }) => void;
  onExit: () => void;
}) {
  if (shelfId === null || suspended) return null;
  const shelf = shelves.find((candidate) => candidate.id === shelfId) ?? null;
  const book =
    bookId === null
      ? null
      : books.find((candidate) => candidate.id === bookId) ?? null;
  return (
    <LeanShelfStrip
      book={
        book
          ? { id: book.id, title: book.title, leanDeg: book.leanDeg }
          : null
      }
      shelfLabel={shelf ? shelfMark(shelf.ordinal) : ""}
      onApplied={onApplied}
      onExit={onExit}
    />
  );
}
