import { useCallback, useState } from "react";

import { isApiError, platform, type BookDetail } from "../platform";
import { affordableLean } from "./spine/shelfLeans";

/** The fixed maximum the store accepts, mirrored from the core service. */
export const MAX_LEAN = 10;

interface LeanControlProps {
  detail: BookDetail;
  /** Push the saved lean onto the wall's book list. */
  onLeanChanged: (leanDeg: number) => void;
}

/**
 * A small per-book lean control: the reader decides, the row clamps.
 *
 * Each tap asks the mounted row for the largest angle it can render, and only
 * that angle is stored. So the value in the store is always the value on the
 * shelf — never an angle the row quietly shrank — and a refusal says how much
 * room the row could afford. The write carries no transition: the row
 * re-plans before paint.
 */
export function LeanControl({ detail, onLeanChanged }: LeanControlProps) {
  const stored = detail.leanDeg ?? 0;
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const commit = useCallback(
    async (wanted: number) => {
      if (busy) return;
      const bounded = Math.max(-MAX_LEAN, Math.min(MAX_LEAN, wanted));
      const room = affordableLean(detail.id, bounded);
      if (!room) {
        setNotice(
          "This shelf is not on screen just now. Open the shelf and lean the book there.",
        );
        return;
      }
      const applied = room.appliedDeg;
      setBusy(true);
      setNotice(null);
      try {
        await platform.setBookLean(detail.id, applied);
        onLeanChanged(applied);
        if (Math.abs(applied) + 1e-6 < Math.abs(bounded)) {
          // Honest refusal: the row could not afford the asked angle, and the
          // reader learns the number it could.
          setNotice(
            `The row can afford ${Math.abs(applied).toFixed(1)}°, not ${Math.abs(
              bounded,
            ).toFixed(0)}°. It needs ${room.needPx}px and has ${room.freePx}px — move a book or make room.`,
          );
        }
      } catch (error) {
        setNotice(
          isApiError(error)
            ? error.message
            : "The lean could not be saved just now. The book is unchanged.",
        );
      } finally {
        setBusy(false);
      }
    },
    [busy, detail.id, onLeanChanged],
  );

  const step = (delta: number) => commit(stored + delta);
  const canLeft = !busy && stored > -MAX_LEAN;
  const canRight = !busy && stored < MAX_LEAN;

  return (
    <div className="detail-lean" data-testid="detail-lean">
      <span className="lean-label" id="detail-lean-label">
        Lean
      </span>
      <div
        className="lean-controls"
        role="group"
        aria-labelledby="detail-lean-label"
      >
        <button
          type="button"
          className="lean-step"
          data-testid="detail-lean-left"
          aria-label="Lean the book left"
          disabled={!canLeft}
          onClick={() => void step(-1)}
        >
          ‹
        </button>
        <output
          className="lean-value"
          data-testid="detail-lean-value"
          aria-live="polite"
        >
          {stored === 0 ? "Upright" : `${stored > 0 ? "+" : "−"}${Math.abs(stored)}°`}
        </output>
        <button
          type="button"
          className="lean-step"
          data-testid="detail-lean-right"
          aria-label="Lean the book right"
          disabled={!canRight}
          onClick={() => void step(1)}
        >
          ›
        </button>
        <button
          type="button"
          className="lean-reset"
          data-testid="detail-lean-reset"
          disabled={busy || stored === 0}
          onClick={() => void commit(0)}
        >
          Upright
        </button>
      </div>
      {notice ? (
        <p className="detail-note" role="status" data-testid="detail-lean-note">
          {notice}
        </p>
      ) : null}
    </div>
  );
}
