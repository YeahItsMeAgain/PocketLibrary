import { useEffect, useRef, useState } from "react";

import type { ShelfObjectKind } from "../platform";
import { ShelfObjectArt } from "./shelfObjectArt";

/** The five pieces' names, shared with the wall's own placement notices. */
export const KIND_LABELS: Record<ShelfObjectKind, string> = {
  plant: "Potted plant",
  candle: "Pillar candle",
  frame: "Framed print",
  skull: "Skull",
  car: "Toy car",
};

type CatalogueCategory =
  | "all"
  | "plants"
  | "light"
  | "prints"
  | "curiosities"
  | "toys";

interface CatalogueEntry {
  kind: ShelfObjectKind;
  category: Exclude<CatalogueCategory, "all">;
  /** One caption, in the room's voice; never a sales line. */
  line: string;
}

/**
 * The whole catalogue: five pieces, in the prototype's order.
 *
 * The row is the prototype's `CATALOGUE` (plant, candle, frame, skull, car).
 * There is deliberately no price, stock, search or cart: this is the reader's
 * own shelf furniture, not a shop. Kinds map one-to-one to `ShelfObjectKind`,
 * so the art and the platform command already exist.
 */
const CATALOGUE: readonly CatalogueEntry[] = [
  { kind: "plant", category: "plants", line: "Something alive in the room." },
  { kind: "candle", category: "light", line: "A flame for the late pages." },
  { kind: "frame", category: "prints", line: "A cat, matted and hung low." },
  { kind: "skull", category: "curiosities", line: "Memento mori, with a grin." },
  { kind: "car", category: "toys", line: "A small car for the shelf edge." },
];

const CHIPS: ReadonlyArray<{ key: CatalogueCategory; label: string }> = [
  { key: "all", label: "All" },
  { key: "plants", label: "Plants" },
  { key: "light", label: "Light" },
  { key: "prints", label: "Prints" },
  { key: "curiosities", label: "Curiosities" },
  { key: "toys", label: "Toys" },
];

interface DecorateSheetProps {
  /** The case's mark, so the title says which shelf is being dressed. */
  shelfLabel: string;
  /** Kinds already standing on this shelf, for the honest "On the shelf". */
  kindsOnShelf: ReadonlySet<ShelfObjectKind>;
  /** A card was chosen: close the sheet and put that piece in hand. */
  onPick: (kind: ShelfObjectKind) => void;
  /** Done, the scrim or Escape: back to Edit without writing anything. */
  onClose: () => void;
}

/**
 * Decorate: the shelf's catalogue, opened from Edit mode.
 *
 * It is a bottom sheet over the wall, not a store. Every card is a lit niche
 * with the app's real object art, the piece's name and one line; a piece that
 * already stands on this shelf keeps its card and says so. Tapping a card
 * closes the sheet and hands the piece to the placement layer, where the
 * existing depth/room rules decide where it can stand.
 */
export function DecorateSheet({
  shelfLabel,
  kindsOnShelf,
  onPick,
  onClose,
}: DecorateSheetProps) {
  const [filter, setFilter] = useState<CatalogueCategory>("all");
  const sheetRef = useRef<HTMLElement>(null);

  // The sheet is modal: Escape closes it, and the wall behind does not scroll
  // while the catalogue is up. Edit mode itself is untouched underneath.
  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      onClose();
    };
    document.addEventListener("keydown", escape);
    document.body.classList.add("decorate-open");
    sheetRef.current?.focus({ preventScroll: true });
    return () => {
      document.removeEventListener("keydown", escape);
      document.body.classList.remove("decorate-open");
    };
  }, [onClose]);

  const visible =
    filter === "all"
      ? CATALOGUE
      : CATALOGUE.filter((entry) => entry.category === filter);

  return (
    <>
      <div
        className="decorate-scrim"
        data-testid="decorate-scrim"
        aria-hidden="true"
        onClick={onClose}
      />
      <section
        ref={sheetRef}
        className="decorate-sheet"
        data-testid="decorate-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={`Decorate Shelf ${shelfLabel}`}
        tabIndex={-1}
      >
        <header className="decorate-sheet-head">
          <div className="decorate-sheet-title">
            <p className="decorate-kicker">
              Catalogue · {kindsOnShelf.size} of {CATALOGUE.length} on the shelf
            </p>
            <h2>Decorate · Shelf {shelfLabel}</h2>
          </div>
          <button
            type="button"
            className="decorate-done"
            data-testid="decorate-done"
            onClick={onClose}
          >
            Done
          </button>
        </header>

        {/* Chips narrow the view; "All" is the default and always carries the
            whole five, so a category never pretends the catalogue is bigger. */}
        <div className="decorate-chips" role="group" aria-label="Categories">
          {CHIPS.map((chip) => (
            <button
              key={chip.key}
              type="button"
              className={`decorate-chip${
                filter === chip.key ? " is-active" : ""
              }`}
              data-testid={`decorate-chip-${chip.key}`}
              aria-pressed={filter === chip.key}
              onClick={() => setFilter(chip.key)}
            >
              {chip.label}
            </button>
          ))}
        </div>

        <div className="decorate-scroll" data-testid="decorate-scroll">
          <p className="decorate-intro">
            Five small pieces for this shelf. Tap one and the catalogue closes
            so you can place it on the wall.
          </p>
          <div className="decorate-grid">
            {visible.map((entry) => {
              const onShelf = kindsOnShelf.has(entry.kind);
              return (
                <button
                  key={entry.kind}
                  type="button"
                  className={`decorate-card${onShelf ? " is-on-shelf" : ""}`}
                  data-testid={`decorate-card-${entry.kind}`}
                  data-kind={entry.kind}
                  aria-label={
                    onShelf
                      ? `${KIND_LABELS[entry.kind]} is on the shelf; add another`
                      : `Add ${KIND_LABELS[entry.kind]} and place it on the shelf`
                  }
                  onClick={() => onPick(entry.kind)}
                >
                  <span className="decorate-card-art" aria-hidden="true">
                    <ShelfObjectArt kind={entry.kind} />
                    {onShelf ? (
                      <span
                        className="decorate-badge"
                        data-testid={`decorate-on-shelf-${entry.kind}`}
                      >
                        <span className="decorate-badge-dot" aria-hidden="true" />
                        On the shelf
                      </span>
                    ) : null}
                  </span>
                  <span className="decorate-card-body">
                    <span className="decorate-card-name">
                      {KIND_LABELS[entry.kind]}
                    </span>
                    <span className="decorate-card-line">{entry.line}</span>
                  </span>
                </button>
              );
            })}
          </div>
          <p className="decorate-end" data-testid="decorate-end">
            That’s all five · the whole catalogue
          </p>
        </div>
      </section>
    </>
  );
}
