import { memo, useEffect, useRef, useState } from "react";

import type { Shelf, ShelfObjectKind } from "../platform";
import { OBJECT_KINDS } from "./shelfObjectPlan";

export const KIND_LABELS: Record<ShelfObjectKind, string> = {
  plant: "Potted plant",
  candle: "Pillar candle",
  frame: "Framed print",
  skull: "Skull",
  car: "Toy car",
};

interface ObjectTrayProps {
  shelves: Shelf[] | null;
  onAdd: (shelf: Shelf, kind: ShelfObjectKind) => void;
  notice: string | null;
}

/**
 * "Add an object": the prototype's add control, not a chip row.
 *
 * A single brass button opens a menu of the five kinds (free.html's #addBtn +
 * `role="menu"`); each item is the prototype's icon-styled menuitem. The
 * object lands on the board of the chosen shelf, where it spends that shelf's
 * room — the honest refusal when the board is full comes back in `notice`
 * with the px it needed. A reader who wants an object in front or behind
 * instead places it here and drags it onto the book they mean.
 */
export const ObjectTray = memo(function ObjectTray({
  shelves,
  onAdd,
  notice,
}: ObjectTrayProps) {
  const [open, setOpen] = useState(false);
  const [shelfId, setShelfId] = useState<number | null>(null);
  const rootRef = useRef<HTMLElement>(null);
  const target =
    shelves?.find((shelf) => shelf.id === shelfId) ?? shelves?.[0] ?? null;

  // Outside presses and Escape close the menu, as the prototype's document
  // click handler does; focus staying inside the case is a keyboard path, so
  // Escape folds it too.
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  if (!shelves || shelves.length === 0) return null;

  return (
    <section className="object-tray" aria-label="Add an object" ref={rootRef}>
      <div className="object-tray-row">
        <div className="object-tray-menu">
          <button
            type="button"
            className="object-tray-button"
            data-testid="add-object-button"
            aria-expanded={open}
            aria-controls="addObjectMenu"
            onClick={() => setOpen((was) => !was)}
          >
            Add object <span className="object-tray-caret">▾</span>
          </button>
          {open ? (
            <div
              className="object-tray-menu-panel"
              id="addObjectMenu"
              role="menu"
              aria-label="Which object?"
            >
              {OBJECT_KINDS.map((kind) => (
                <button
                  key={kind}
                  type="button"
                  className="object-tray-item"
                  role="menuitem"
                  data-testid={`add-object-${kind}`}
                  aria-label={`Add a ${KIND_LABELS[kind]} to the shelf`}
                  onClick={() => {
                    setOpen(false);
                    if (target) onAdd(target, kind);
                  }}
                >
                  <i aria-hidden="true" />
                  {KIND_LABELS[kind]}
                </button>
              ))}
            </div>
          ) : null}
        </div>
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
        <p
          className="object-tray-notice"
          role="status"
          data-testid="object-tray-notice"
        >
          {notice}
        </p>
      ) : null}
    </section>
  );
});
