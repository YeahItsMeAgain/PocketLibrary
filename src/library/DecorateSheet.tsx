import { useEffect, useRef, useState } from "react";

import type {
  ShelfObjectKind,
  ShelfPictureStyle,
  ShelfPrintVariant,
} from "../platform";
import { ShelfObjectArt } from "./shelfObjectArt";
import { DEFAULT_PICTURE_STYLE } from "./shelfPicture";

/** The eleven pieces' names, shared with the wall's own placement notices. */
export const KIND_LABELS: Record<ShelfObjectKind, string> = {
  plant: "Potted plant",
  candle: "Pillar candle",
  frame: "Framed cat print",
  skull: "Skull",
  car: "Toy car",
  lantern: "Lantern",
  hourglass: "Hourglass",
  alarmclock: "Alarm clock",
  globe: "Globe",
  owl: "Owl",
  photo: "Your picture",
};

/** What a card tap carries into the reader's hand. */
export interface DecorateSelection {
  printVariant?: ShelfPrintVariant;
  picture?: ShelfPictureStyle;
}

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
  /** Drawn with a New badge, for the pieces this catalogue has just gained. */
  isNew?: boolean;
}

/**
 * The whole catalogue, generated from the one registry the wall also reads:
 * every kind the shelf can draw has exactly one row here, so the market can
 * never list a piece the shelf cannot stand. The five originals keep their
 * order and captions; the new pieces follow in their categories. The cat
 * prints (A current, B profile, D asleep) are variants of the one `frame`
 * kind, picked on its card; packs are groupings only — each piece still
 * places through the same honest room rules, one tap of the shelf at a time.
 */
const CATALOGUE: readonly CatalogueEntry[] = [
  { kind: "plant", category: "plants", line: "Something alive in the room." },
  { kind: "candle", category: "light", line: "A flame for the late pages." },
  {
    kind: "lantern",
    category: "light",
    line: "A caged flame, flickering like the candle.",
    isNew: true,
  },
  { kind: "frame", category: "prints", line: "The cat, three ways." },
  {
    kind: "photo",
    category: "prints",
    line: "Your photo, matted and framed.",
    isNew: true,
  },
  { kind: "skull", category: "curiosities", line: "Memento mori, with a grin." },
  {
    kind: "hourglass",
    category: "curiosities",
    line: "Time, measured in gilt sand.",
    isNew: true,
  },
  {
    kind: "alarmclock",
    category: "curiosities",
    line: "For readers who lose the hour.",
    isNew: true,
  },
  {
    kind: "globe",
    category: "curiosities",
    line: "Everywhere else, on a stand.",
    isNew: true,
  },
  {
    kind: "owl",
    category: "curiosities",
    line: "Watching over the late pages.",
    isNew: true,
  },
  { kind: "car", category: "toys", line: "A small car for the shelf edge." },
];

/** Dressed shelves: groupings of catalogue pieces, added one placement at a time. */
export const DECORATE_PACKS: ReadonlyArray<{
  id: string;
  label: string;
  line: string;
  kinds: readonly ShelfObjectKind[];
}> = [
  {
    id: "late-night-light",
    label: "Late-night light",
    line: "Candle + Lantern",
    kinds: ["candle", "lantern"],
  },
  {
    id: "curio-cabinet",
    label: "Curio cabinet",
    line: "Skull + Hourglass + Owl",
    kinds: ["skull", "hourglass", "owl"],
  },
  {
    id: "around-the-shelf",
    label: "Around the shelf",
    line: "Clock + Globe + Car",
    kinds: ["alarmclock", "globe", "car"],
  },
];

const PRINTS: ReadonlyArray<{ id: ShelfPrintVariant; label: string }> = [
  { id: "current", label: "A" },
  { id: "profile", label: "B" },
  { id: "sleep", label: "D" },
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
  /** Kinds already standing somewhere on the wall, for the honest badge. */
  kindsOnWall: ReadonlySet<ShelfObjectKind>;
  /** A card was chosen: close the sheet and put that piece in hand. */
  onPick: (kind: ShelfObjectKind, selection?: DecorateSelection) => void;
  /** Done, the scrim or Escape: back to Edit without writing anything. */
  onClose: () => void;
  /** The photo card's "Make it yours": open the Edit picture page (draft). */
  onMakePicture?: () => void;
  /** A pack was chosen: its pieces go in hand one after another. */
  onAddPack?: (kinds: readonly ShelfObjectKind[]) => void;
}

/**
 * Decorate: the wall's catalogue, opened from Edit mode.
 *
 * It is a bottom sheet over the wall, not a store. Every card is a lit niche
 * with the app's real object art, the piece's name and one line; a piece that
 * already stands on a shelf keeps its card and says so. Tapping a card closes
 * the sheet and hands the piece to the placement layer, where the existing
 * depth/room rules decide where it can stand on whichever shelf the reader
 * taps. The cat frame's card carries its print picker; the photo card's
 * "Make it yours" opens the Edit picture page before anything is placed.
 */
export function DecorateSheet({
  kindsOnWall,
  onPick,
  onClose,
  onMakePicture,
  onAddPack,
}: DecorateSheetProps) {
  const [filter, setFilter] = useState<CatalogueCategory>("all");
  const [print, setPrint] = useState<ShelfPrintVariant>("current");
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

  const pick = (kind: ShelfObjectKind) => {
    if (kind === "frame") onPick(kind, { printVariant: print });
    else if (kind === "photo")
      onPick(kind, { picture: DEFAULT_PICTURE_STYLE });
    else onPick(kind);
  };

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
        aria-label="Decorate"
        tabIndex={-1}
      >
        <header className="decorate-sheet-head">
          <div className="decorate-sheet-title">
            <p className="decorate-kicker">
              Catalogue · {kindsOnWall.size} of {CATALOGUE.length} on the wall
            </p>
            <h2>Decorate</h2>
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
            whole catalogue, so a category never pretends it is bigger. */}
        <div className="decorate-chips" role="group" aria-label="Categories">
          {CHIPS.map((chip) => (
            <button
              key={chip.key}
              type="button"
              className={`decorate-chip${
                filter === chip.key ? " is-active" : ""
              }`}
              data-testid={`decorate-chip-${chip.key}`}
              data-category={chip.key}
              aria-pressed={filter === chip.key}
              onClick={() => setFilter(chip.key)}
            >
              {chip.label}
            </button>
          ))}
        </div>

        <div className="decorate-scroll" data-testid="decorate-scroll">
          <p className="decorate-intro">
            {CATALOGUE.length} small pieces for the shelves. Tap one and the
            catalogue closes so you can place it on any shelf.
          </p>

          {filter === "all" ? (
            <div className="decorate-packs" data-testid="decorate-packs">
              <p className="decorate-packs-title">Shelves, dressed</p>
              {DECORATE_PACKS.map((pack) => (
                <button
                  key={pack.id}
                  type="button"
                  className="decorate-pack"
                  data-testid={`decorate-pack-${pack.id}`}
                  aria-label={`Add the ${pack.label} pack: ${pack.line}`}
                  onClick={() => onAddPack?.(pack.kinds)}
                >
                  <span>
                    <span className="decorate-pack-name">{pack.label}</span>
                    <span className="decorate-pack-line">{pack.line}</span>
                  </span>
                  <span aria-hidden="true">Add pack +</span>
                </button>
              ))}
            </div>
          ) : null}

          <div className="decorate-grid">
            {visible.map((entry) => {
              const onShelf = kindsOnWall.has(entry.kind);
              return (
                <div
                  key={entry.kind}
                  className={`decorate-card${onShelf ? " is-on-shelf" : ""}`}
                  data-kind={entry.kind}
                >
                  <button
                    type="button"
                    className="decorate-card-main"
                    data-testid={`decorate-card-${entry.kind}`}
                    data-kind={entry.kind}
                    aria-label={
                      onShelf
                        ? `${KIND_LABELS[entry.kind]} is on a shelf; add another`
                        : `Add ${KIND_LABELS[entry.kind]} and place it on a shelf`
                    }
                    onClick={() => pick(entry.kind)}
                  >
                    <span className="decorate-card-art" aria-hidden="true">
                      <ShelfObjectArt
                        kind={entry.kind}
                        printVariant={print}
                        picture={DEFAULT_PICTURE_STYLE}
                      />
                      {entry.isNew ? (
                        <span className="decorate-new-badge">New</span>
                      ) : null}
                      {onShelf ? (
                        <span
                          className="decorate-badge"
                          data-testid={`decorate-on-shelf-${entry.kind}`}
                        >
                          <span className="decorate-badge-dot" aria-hidden="true" />
                          On the wall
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
                  {entry.kind === "frame" ? (
                    <div
                      className="decorate-print-picker"
                      role="group"
                      aria-label="Cat print"
                    >
                      {PRINTS.map((option) => (
                        <button
                          key={option.id}
                          type="button"
                          className="decorate-print-btn"
                          data-testid={`decorate-print-${option.id}`}
                          aria-pressed={print === option.id}
                          aria-label={`Cat print ${option.label}`}
                          onClick={() => setPrint(option.id)}
                        >
                          {option.label}
                        </button>
                      ))}
                      <span className="decorate-print-name">
                        {PRINTS.find((option) => option.id === print)?.label ===
                        "A"
                          ? "Current"
                          : print === "profile"
                            ? "Sitting profile"
                            : "Asleep"}
                      </span>
                    </div>
                  ) : null}
                  {entry.kind === "photo" && onMakePicture ? (
                    <button
                      type="button"
                      className="decorate-make-yours"
                      data-testid="decorate-make-yours"
                      onClick={onMakePicture}
                    >
                      Make it yours
                    </button>
                  ) : null}
                </div>
              );
            })}
          </div>
          <p className="decorate-end" data-testid="decorate-end">
            That’s all {CATALOGUE.length} · the whole catalogue
          </p>
        </div>
      </section>
    </>
  );
}
