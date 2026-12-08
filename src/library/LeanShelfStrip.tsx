import { useEffect, useState } from "react";

import type { Shelf } from "../platform";
import { shelfMark } from "./spine";

/** The one-time lean help, so the mode bar is quiet after the first entry. */
export const LEAN_HELP_KEY = "pocketlibrary.leanHelpSeen";

/**
 * The shelf's lean mode bar: discoverable, and no long press (complaint 8).
 *
 * A tap on a case's board plate enters the mode. Then the shelf itself is the
 * control: dragging a standing book left or right leans it live, and dragging
 * a lying band turns or staggers it, as the pile prototype does. The angle is
 * shown beside the finger by `lean-hud`; the row clamps every value, and the
 * release commits the angle it could actually render.
 *
 * The bar only names the mode and offers Done. The old ‹ Upright › buttons are
 * gone: they made the reader choose a book first and then step an angle, which
 * is the indirection the reader rejected.
 */
export function LeanShelfStrip({
  shelfLabel,
  onExit,
}: {
  /** The shelf's mark, so the bar says which case it poses. */
  shelfLabel: string;
  /** Leave lean mode and put the bar away. */
  onExit: () => void;
}) {
  // The prompt is a first-run lesson, not permanent chrome: it is read once,
  // when the mode is first entered, and the flag is written on that same
  // entry. Every later entry shows only the mode name and Done.
  const [showHelp] = useState(() => {
    try {
      return window.localStorage.getItem(LEAN_HELP_KEY) !== "1";
    } catch {
      return true;
    }
  });
  useEffect(() => {
    try {
      window.localStorage.setItem(LEAN_HELP_KEY, "1");
    } catch {
      // A private WebView may refuse storage; the prompt simply returns.
    }
  }, []);

  return (
    <div
      className="drag-hint lean-strip lean-shelf-strip"
      data-testid="lean-shelf-strip"
      role="group"
      aria-label={`Lean books on shelf ${shelfLabel}`}
    >
      <div className="lean-shelf-head">
        <span className="lean-strip-label">Lean · Shelf {shelfLabel}</span>
        <button
          type="button"
          className="lean-shelf-done"
          data-testid="lean-shelf-done"
          onClick={onExit}
        >
          Done
        </button>
      </div>
      {showHelp ? (
        <p className="lean-shelf-prompt" data-testid="lean-shelf-prompt">
          Drag a book left or right to lean it · drag a lying book to turn it.
        </p>
      ) : null}
    </div>
  );
}

/**
 * The wall's mount for the lean bar: resolves the case, and stays out of the
 * slot while a lift owns it.
 */
export function ShelfLeanPanel({
  shelfId,
  shelves,
  suspended,
  onExit,
}: {
  shelfId: number | null;
  shelves: readonly Shelf[];
  /** A lifted book owns the strip's slot; leave it to the drag strip. */
  suspended: boolean;
  onExit: () => void;
}) {
  if (shelfId === null || suspended) return null;
  const shelf = shelves.find((candidate) => candidate.id === shelfId) ?? null;
  return (
    <LeanShelfStrip
      shelfLabel={shelf ? shelfMark(shelf.ordinal) : ""}
      onExit={onExit}
    />
  );
}
