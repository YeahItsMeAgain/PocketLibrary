import { useCallback, useRef, useState } from "react";

import { isApiError, platform } from "../platform";
import { affordableLean, type LeanRoom } from "./spine/shelfLeans";

/** The fixed maximum the store accepts, mirrored from the core service. */
export const MAX_LEAN = 10;

/** The refusal text the row gives for an angle it cannot render. */
function leanRefusal(room: LeanRoom, wanted: number): string {
  return `The row can afford ${Math.abs(room.appliedDeg).toFixed(1)}°, not ${Math.abs(wanted).toFixed(0)}°. It needs ${room.needPx}px and has ${room.freePx}px — move a book or make room.`;
}

/** The refusal text when the book's shelf is not mounted. */
export const LEAN_UNMOUNTED =
  "This shelf is not on screen just now. Open the shelf and lean the book there.";

/**
 * The lean logic the panel form wraps (complaint 8): lean belongs in the
 * shelf view too, decided while the book is already in the hand.
 *
 * The row clamps: each commit asks the mounted row for the largest angle it
 * can render, and only that angle is stored. So the value in the store is
 * always the value on the shelf — never an angle the row quietly shrank — and
 * a refusal says how much room the row could afford. The write carries no
 * transition: the row re-plans before paint.
 *
 * `onApplied` fires only after the write succeeds, with the angle actually
 * stored; `onNotice` carries the honest refusal or the failure text.
 */
export function useLeanState(
  bookId: number,
  storedDeg: number,
  onApplied: (leanDeg: number) => void,
  onNotice: (notice: string | null) => void,
) {
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const storedRef = useRef(storedDeg);
  storedRef.current = storedDeg;

  const commit = useCallback(
    async (wanted: number) => {
      if (busyRef.current) return;
      const bounded = Math.max(-MAX_LEAN, Math.min(MAX_LEAN, wanted));
      const room = affordableLean(bookId, bounded);
      if (!room) {
        onNotice(LEAN_UNMOUNTED);
        return;
      }
      const applied = room.appliedDeg;
      busyRef.current = true;
      setBusy(true);
      onNotice(null);
      try {
        await platform.setBookLean(bookId, applied);
        onApplied(applied);
        if (Math.abs(applied) + 1e-6 < Math.abs(bounded)) {
          // Honest refusal: the row could not afford the asked angle, and the
          // reader learns the number it could.
          onNotice(leanRefusal(room, bounded));
        }
      } catch (error) {
        onNotice(
          isApiError(error)
            ? error.message
            : "The lean could not be saved just now. The book is unchanged.",
        );
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [bookId, onApplied, onNotice],
  );

  const step = useCallback(
    (delta: number) => {
      void commit(storedRef.current + delta);
    },
    [commit],
  );

  return {
    busy,
    commit,
    step,
    canLeft: !busy && storedDeg > -MAX_LEAN,
    canRight: !busy && storedDeg < MAX_LEAN,
  };
}
