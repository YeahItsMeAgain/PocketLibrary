import { useCallback, useEffect, useState } from "react";

import { useLeanState } from "./useLeanState";

/**
 * The lean control a lifted hand reaches (complaint 8).
 *
 * While a book is lifted — the existing long-press drag, not a new gesture —
 * a small strip at the foot of the screen offers ‹ › steps and Upright. Each
 * step commits through `useLeanState`: the mounted row clamps, the store
 * keeps only the angle it renders, and the wall repaints before the drop.
 * The guarantee stays: a leaning book is never nudged — a reader-set lean
 * flows through the same planner clamp (`spine/shelfLeans.ts`) the panel
 * uses, and the pose is stored before the drop re-plans the row.
 *
 * The strip replaces the drag hint while the hand holds the book; on release
 * it goes with the ghost.
 *
 * The strip carries its own running angle: the drag layer's `book` is a
 * snapshot taken at lift time and does not follow the wall's state updates,
 * so the applied angle is folded in here after each commit.
 */
export function LeanDragStrip({
  book,
  onApplied,
}: {
  /** The lifted book, or null when no gesture holds one. */
  book: { id: number; leanDeg?: number } | null;
  /** Push the stored angle onto the wall's book list. */
  onApplied: (patch: { id: number; leanDeg: number }) => void;
}) {
  const bookId = book?.id ?? null;
  const baseLean = book?.leanDeg ?? 0;
  const [applied, setApplied] = useState<number | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const stored = applied ?? baseLean;
  const lean = useLeanState(
    bookId ?? 0,
    stored,
    useCallback(
      (angle: number) => {
        setApplied(angle);
        if (bookId !== null) onApplied({ id: bookId, leanDeg: angle });
      },
      [bookId, onApplied],
    ),
    setNotice,
  );
  const { step, commit, canLeft, canRight, busy } = lean;

  // A new lift starts from the row's fresh pose and notice: the previous
  // book's angle and refusal must not read as this book's answer.
  useEffect(() => {
    setApplied(null);
    setNotice(null);
  }, [bookId]);

  if (bookId === null) return null;

  return (
    <div className="drag-hint lean-strip" data-testid="lean-strip">
      <span className="lean-strip-label">Lean</span>
      <button
        type="button"
        className="lean-step"
        data-testid="lean-strip-left"
        aria-label="Lean the book left"
        disabled={busy || !canLeft}
        onClick={() => step(-1)}
      >
        ‹
      </button>
      <output
        className="lean-value"
        data-testid="lean-strip-value"
        aria-live="polite"
      >
        {stored === 0 ? "Upright" : `${stored > 0 ? "+" : "−"}${Math.abs(stored)}°`}
      </output>
      <button
        type="button"
        className="lean-step"
        data-testid="lean-strip-right"
        aria-label="Lean the book right"
        disabled={busy || !canRight}
        onClick={() => step(1)}
      >
        ›
      </button>
      <button
        type="button"
        className="lean-reset"
        data-testid="lean-strip-reset"
        disabled={busy || stored === 0}
        onClick={() => void commit(0)}
      >
        Upright
      </button>
      {notice ? (
        <p className="lean-strip-note" role="status" data-testid="lean-strip-note">
          {notice}
        </p>
      ) : null}
    </div>
  );
}
