import { useState } from "react";

import { measuredBoardWidthPx, revealLastShelf } from "./window";

/**
 * The in-flow "+ Add shelf" button under the wall's last case, shown only in
 * Edit mode (the wall mounts it only then). One tap appends a shelf at the
 * drawn board's measured width, scrolls the new case into view and stays in
 * Edit; the Undo toast above the dock is the only receipt. The button always
 * sits after the final case, so it moves below each new last shelf instead
 * of multiplying per shelf. Add errors surface as the wall's library notice.
 */
export function AddShelfButton({
  busy,
  onAddShelf,
}: {
  /** The wall is already creating a shelf elsewhere; the button waits. */
  busy: boolean;
  /** Append a shelf of this stored width; resolves to an error or null. */
  onAddShelf: (widthPx: number) => Promise<string | null>;
}) {
  const [adding, setAdding] = useState(false);

  const addShelf = async () => {
    if (adding || busy) return;
    setAdding(true);
    const error = await onAddShelf(measuredBoardWidthPx());
    setAdding(false);
    if (!error) revealLastShelf();
  };

  return (
    <div className="add-shelf-row">
      <button
        type="button"
        className="add-shelf-button"
        data-testid="add-shelf"
        aria-label="Add shelf"
        disabled={adding || busy}
        onClick={() => void addShelf()}
      >
        + Add shelf
      </button>
    </div>
  );
}
