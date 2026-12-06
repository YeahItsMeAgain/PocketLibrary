import { memo, useState } from "react";

import type { Shelf, ShelfObjectKind } from "../platform";
import { OBJECT_KINDS } from "./shelfObjectPlan";

const KIND_LABELS: Record<ShelfObjectKind, string> = {
  plant: "Plant",
  candle: "Candle",
  frame: "Frame",
  skull: "Skull",
  car: "Toy car",
};

interface ObjectTrayProps {
  shelves: Shelf[] | null;
  onAdd: (shelf: Shelf, kind: ShelfObjectKind) => void;
  notice: string | null;
}

/**
 * "Add an object": one row of little objects, and the shelf they go on.
 *
 * The object lands on the board of the chosen shelf, where it spends that
 * shelf's room — the honest refusal when the board is full comes back in
 * `notice` with the px it needed. A reader who wants an object in front or
 * behind instead places it here and drags it onto the book they mean.
 */
export const ObjectTray = memo(function ObjectTray({
  shelves,
  onAdd,
  notice,
}: ObjectTrayProps) {
  const [shelfId, setShelfId] = useState<number | null>(null);
  const target =
    shelves?.find((shelf) => shelf.id === shelfId) ?? shelves?.[0] ?? null;

  if (!shelves || shelves.length === 0) return null;

  return (
    <section className="object-tray" aria-label="Add an object">
      <div className="object-tray-row">
        <span className="object-tray-kicker">Add an object</span>
        {OBJECT_KINDS.map((kind) => (
          <button
            key={kind}
            type="button"
            className="object-tray-chip"
            data-testid={`add-object-${kind}`}
            aria-label={`Add a ${KIND_LABELS[kind]} to the shelf`}
            onClick={() => {
              if (target) onAdd(target, kind);
            }}
          >
            {KIND_LABELS[kind]}
          </button>
        ))}
        {shelves.length > 1 ? (
          <label className="object-tray-shelf">
            <span>Shelf</span>
            <select
              data-testid="add-object-shelf"
              value={target?.id ?? ""}
              onChange={(event) => setShelfId(Number(event.target.value))}
            >
              {shelves.map((shelf, index) => (
                <option key={shelf.id} value={shelf.id}>
                  {index + 1}
                </option>
              ))}
            </select>
          </label>
        ) : null}
      </div>
      {notice ? (
        <p className="object-tray-notice" role="status" data-testid="object-tray-notice">
          {notice}
        </p>
      ) : null}
    </section>
  );
});
