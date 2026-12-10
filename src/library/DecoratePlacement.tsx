import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { createPortal } from "react-dom";

import type {
  Shelf,
  ShelfObject,
  ShelfObjectDepth,
  ShelfObjectKind,
  ShelfPictureStyle,
  ShelfPrintVariant,
  ShelfStack,
} from "../platform";
import { KIND_LABELS } from "./DecorateSheet";
import { anchorElement } from "./ShelfObjects";
import {
  CASE_INTERIOR_MARGIN_PX,
  DEPTH_LABELS,
  DEPTH_LANE_LABELS,
  DEPTH_SUBTITLES,
  OBJECT_SIZES,
  anchorAtX,
  clampObjectLeftPx,
  depthPlan,
  type DepthPlan,
} from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";
import { ShelfObjectArt } from "./shelfObjectArt";

/** One object placement, in the platform's own vocabulary. */
export interface PlaceShelfObjectInput {
  shelfId: number;
  kind: ShelfObjectKind;
  depth: ShelfObjectDepth;
  anchorBookId: number | null;
  x: number;
  afterBookId: number | null;
  /** The previewed box's strip-relative left, for the landed-drift pass. */
  previewLeftStrip?: number;
  /** The cat print a `frame` carries, chosen on its catalogue card. */
  printVariant?: ShelfPrintVariant;
  /** The dressing a `photo` carries, from its Edit picture page. */
  picture?: ShelfPictureStyle;
}

interface DecoratePlacementProps {
  kind: ShelfObjectKind;
  /** Dressing for the preview, from the card that put this piece in hand. */
  printVariant?: ShelfPrintVariant;
  picture?: ShelfPictureStyle;
  /** Every case on the wall, so a tap can name any of them. */
  shelves: readonly Shelf[];
  /** Every object on the wall; the target shelf filters its own. */
  objects: readonly ShelfObject[];
  /** Every pile on the wall, for the same reason. */
  stacks: readonly ShelfStack[];
  /** Commit through the wall; true means the piece was written. */
  onPlace: (input: PlaceShelfObjectInput) => Promise<boolean>;
  /** Take the piece out of hand without writing anything. */
  onCancel: () => void;
}

interface RowItem {
  bookId: number;
  left: number;
  right: number;
  width: number;
}

interface Spot {
  /** The book under the preview box's centre: an anchored lane's anchor. */
  anchorBookId: number | null;
  /** Centre-aligned offset for an anchored piece; 0 for a board piece. */
  x: number;
  /** The preview box's left edge, strip-relative and interior-clamped. */
  freeLeft: number;
  /** The book the finger is over: the seam a board piece stands after. */
  seamBookId: number | null;
  /** A tap inside a book reads front; a tap in a seam reads board. */
  preferred: "front" | "board";
  /** The tap is past the last book: the board object stands at the row's end. */
  atEnd: boolean;
}

interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface PlacementDraft {
  /** The case this tap named; every commit writes to this shelf. */
  shelfId: number;
  spot: Spot;
  plan: DepthPlan;
  /** The lane the next tap will commit, and the preview's depth. */
  depth: ShelfObjectDepth | null;
  preview: Box | null;
  bar: { left: number; top: number; width: number } | null;
}

interface PlacementTarget {
  shelf: Shelf;
  strip: HTMLElement;
  caseRect: DOMRect;
}

/** The addressable row items, in layout order, from a case's books row. */
function rowItems(strip: HTMLElement): RowItem[] {
  return Array.from(
    strip.querySelectorAll<HTMLElement>(
      ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
    ),
  )
    .map((element) => ({
      bookId: Number(element.dataset.bookId),
      left: element.offsetLeft,
      right: element.offsetLeft + element.offsetWidth,
      width: element.offsetWidth,
    }))
    .sort((left, right) => left.left - right.left);
}

/**
 * The book, seam or row end a tap describes.
 *
 * Inside a spine or a pile, the piece is anchored to that book and stands in
 * front by default. In the gap after an item, the board seam follows that item;
 * past the last book it is the row's end. Before the first book there is no
 * board seam to name with `afterBookId`, so the first book is the anchor and
 * the front/behind lanes remain available. An empty shelf has no anchor at all:
 * its only honest lane is the board, at the row's end.
 */
function spotAt(
  strip: HTMLElement,
  clientX: number,
  kind: ShelfObjectKind,
): Spot | null {
  const items = rowItems(strip);
  if (items.length === 0) {
    return {
      anchorBookId: null,
      x: 0,
      freeLeft: 0,
      seamBookId: null,
      preferred: "board",
      atEnd: true,
    };
  }
  const stripRect = strip.getBoundingClientRect();
  const fingerX = clientX - stripRect.left;
  const width = OBJECT_SIZES[kind].width;
  // The piece follows the finger centred, clamped only to the drawn-case
  // interior — never snapped to a book or a seam. Its anchor (for the
  // front/behind lanes) is decided from that box: the book under its
  // centre, with the offset left free (negative is honest when the piece
  // is wider than that book). The board lane's seam is the book under
  // the finger itself.
  const freeLeft = clampObjectLeftPx(
    fingerX - width / 2,
    width,
    stripRect.width,
  );
  const centre = freeLeft + width / 2;
  const anchorBookId = anchorAtX(items, centre);
  const anchorItem = items.find((item) => item.bookId === anchorBookId);
  const inside = items.find(
    (item) => fingerX >= item.left && fingerX <= item.right,
  );
  let seam = items[0].bookId;
  for (const item of items) {
    if (item.left <= fingerX) seam = item.bookId;
  }
  const atEnd = seam === items[items.length - 1].bookId;
  return {
    anchorBookId,
    x: anchorItem ? Math.round(freeLeft - anchorItem.left) : 0,
    freeLeft,
    seamBookId: seam,
    preferred:
      inside || fingerX < items[0].left ? "front" : "board",
    atEnd,
  };
}

/** The first offered lane, preferring the one the tap's shape implies. */
function defaultDepth(
  options: readonly ShelfObjectDepth[],
  preferred: "front" | "board",
): ShelfObjectDepth | null {
  if (options.includes(preferred)) return preferred;
  if (options.includes("front")) return "front";
  return options[0] ?? null;
}

/**
 * Where the piece will land, in viewport coordinates.
 *
 * An anchored box is its anchor's laid-out left edge plus the offset the tap
 * decided; a board box is the seam's right edge plus one hand-placed gap. Board
 * objects already at the same seam are counted first, because they are earlier
 * row items and the new one lands after them. On an empty shelf there is no
 * anchor and no seam before the first item, so the piece starts at the row's
 * left edge. A `top` piece seats its chin on the pile's painted top face,
 * exactly as `useAnchorObjects` does.
 */
function previewBox(
  kind: ShelfObjectKind,
  depth: ShelfObjectDepth,
  spot: Spot,
  strip: HTMLElement,
  objects: readonly ShelfObject[],
): Box {
  const size = OBJECT_SIZES[kind];
  const stripRect = strip.getBoundingClientRect();
  const anchor =
    spot.anchorBookId === null
      ? null
      : anchorElement(strip, spot.anchorBookId);
  if (depth === "board") {
    const items = rowItems(strip);
    const atEnd =
      items.length === 0 ||
      items[items.length - 1].bookId === spot.seamBookId;
    const seamAnchor =
      spot.seamBookId === null
        ? null
        : anchorElement(strip, spot.seamBookId);
    let right = seamAnchor
      ? seamAnchor.element.offsetLeft + seamAnchor.element.offsetWidth
      : 0;
    for (const object of objects) {
      if (object.depth !== "board") continue;
      const after = object.afterBookId ?? null;
      // `afterBookId: null` is the row's end, which is the same seam as the
      // last book's id; count either spelling so the preview cannot overlap.
      if (after !== spot.seamBookId && !(atEnd && after === null)) continue;
      right += SPINE_GAP_PX + OBJECT_SIZES[object.kind].width;
    }
    return {
      // The whole box stays inside the drawn case interior, even at the
      // row's end on a nearly full shelf.
      left:
        stripRect.left +
        clampObjectLeftPx(
          right + (items.length > 0 ? SPINE_GAP_PX : 0),
          size.width,
          stripRect.width,
        ),
      top: stripRect.bottom - size.height,
      width: size.width,
      height: size.height,
    };
  }
  let seat = 0;
  if (depth === "top") {
    seat = Number(anchor?.pile?.dataset.stackTopFace ?? 0);
  }
  return {
    left:
      stripRect.left +
      clampObjectLeftPx(
        (anchor ? anchor.element.offsetLeft : 0) + spot.x,
        size.width,
        stripRect.width,
      ),
    top: stripRect.bottom - size.height - seat,
    width: size.width,
    height: size.height,
  };
}

/**
 * The "in hand" half of Decorate, now wall-wide: a transparent layer over the
 * wall while a catalogue piece is waiting to be placed.
 *
 * A tap or a sideways drag picks the shelf and then the book under the finger
 * (a seam or the row's end when the finger is between books, the board's end on
 * an empty shelf). The same honest depth plan as the object bar decides which
 * lanes exist for that shelf, and the piece is only written when the reader
 * taps a lane. Cancel, Escape or the header's × discards it: nothing is
 * persisted until `onPlace` succeeds.
 */
export function DecoratePlacement({
  kind,
  printVariant,
  picture,
  shelves,
  objects,
  stacks,
  onPlace,
  onCancel,
}: DecoratePlacementProps) {
  const [draft, setDraft] = useState<PlacementDraft | null>(null);
  const [busy, setBusy] = useState(false);
  const dragRef = useRef<number | null>(null);

  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      onCancel();
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [onCancel]);

  /**
   * The case under a point. The placement layer is above the wall, so the
   * element under the finger is the layer itself; the cases are found from
   * their own drawn rectangles instead.
   */
  const targetAt = useCallback(
    (clientX: number, clientY: number): PlacementTarget | null => {
      const sections = document.querySelectorAll<HTMLElement>(
        "section[data-shelf-id]",
      );
      for (const section of sections) {
        const cavity = section.querySelector<HTMLElement>(".v4-cavity");
        if (!cavity) continue;
        const rect = cavity.getBoundingClientRect();
        if (
          clientX < rect.left ||
          clientX > rect.right ||
          clientY < rect.top ||
          clientY > rect.bottom
        ) {
          continue;
        }
        const shelfId = Number(section.dataset.shelfId);
        const shelf = shelves.find((candidate) => candidate.id === shelfId);
        const strip = cavity.querySelector<HTMLElement>(".v4-books");
        if (!shelf || !strip) continue;
        return {
          shelf,
          strip,
          caseRect:
            section
              .querySelector<HTMLElement>(".v4-case")
              ?.getBoundingClientRect() ?? section.getBoundingClientRect(),
        };
      }
      return null;
    },
    [shelves],
  );

  const measure = useCallback(
    (clientX: number, clientY: number) => {
      const target = targetAt(clientX, clientY);
      if (!target) return;
      const { shelf, strip, caseRect } = target;
      const spot = spotAt(strip, clientX, kind);
      if (!spot) return;
      const objectsOnShelf = objects.filter(
        (object) => object.shelfId === shelf.id,
      );
      const items = rowItems(strip);
      const roomPx = Math.min(
        shelf.widthPx,
        strip.clientWidth > 0 ? strip.clientWidth : shelf.widthPx,
      );
      // The board lane is seam-aware: the piece's whole box must fit the
      // interior at this seam (existing board pieces at the seam paint
      // first), wherever the whole row stands.
      const anchorItem =
        spot.seamBookId === null
          ? undefined
          : items.find((item) => item.bookId === spot.seamBookId);
      const atEnd =
        items.length === 0 ||
        items[items.length - 1].bookId === spot.seamBookId;
      let seamRight = anchorItem ? anchorItem.right : 0;
      for (const object of objectsOnShelf) {
        if (object.depth !== "board") continue;
        const after = object.afterBookId ?? null;
        if (after !== spot.seamBookId && !(atEnd && after === null)) continue;
        seamRight += SPINE_GAP_PX + OBJECT_SIZES[object.kind].width;
      }
      const seamLeft =
        seamRight + (items.length > 0 ? SPINE_GAP_PX : 0);
      const boardSeamFit =
        strip.clientWidth > 0 &&
        seamLeft + OBJECT_SIZES[kind].width <=
          strip.clientWidth - CASE_INTERIOR_MARGIN_PX;
      const plan = depthPlan({
        objects: objectsOnShelf,
        boardSeamFit,
        // The draft has no id yet; `depthPlan` only uses the kind and ignores
        // the moving id when counting the row, so a sentinel is honest here.
        moving: {
          id: -1,
          shelfId: shelf.id,
          kind,
          depth: spot.preferred,
          bookId: spot.anchorBookId,
          x: spot.x,
        },
        anchorBookId: spot.anchorBookId,
        roomPx,
        bookWidths: items.map((item) => item.width),
        stackBases: stacks
          .filter((stack) => stack.shelfId === shelf.id)
          .map((stack) => stack.stackId),
      });
      const depth = defaultDepth(plan.options, spot.preferred);
      const width = Math.min(360, window.innerWidth - 24);
      const bar = {
        left: Math.max(8, (window.innerWidth - width) / 2),
        // The bar sits under the tapped case, clear of the piece it describes.
        // Room for the head, one lane row and the one-line refusal, as the
        // object bar does.
        top: Math.max(
          8,
          Math.min(caseRect.bottom + 10, window.innerHeight - 156),
        ),
        width,
      };
      setDraft({
        shelfId: shelf.id,
        spot,
        plan,
        depth,
        preview: depth
          ? previewBox(kind, depth, spot, strip, objectsOnShelf)
          : null,
        bar,
      });
    },
    [kind, objects, stacks, targetAt],
  );

  const commit = useCallback(
    async (depth: ShelfObjectDepth) => {
      if (!draft || busy) return;
      setBusy(true);
      const board = depth === "board";
      const written = await onPlace({
        shelfId: draft.shelfId,
        kind,
        depth,
        anchorBookId: board ? null : draft.spot.anchorBookId,
        x: board ? 0 : draft.spot.x,
        afterBookId: board
          ? draft.spot.atEnd
            ? null
            : draft.spot.seamBookId
          : null,
        previewLeftStrip: board ? undefined : draft.spot.freeLeft,
        printVariant,
        picture,
      });
      setBusy(false);
      if (written) setDraft(null);
    },
    [busy, draft, kind, onPlace, picture, printVariant],
  );

  const label = KIND_LABELS[kind].toLowerCase();
  const chosen = draft?.depth ?? null;

  return (
    <>
      <div
        className="decorate-placement-layer"
        data-testid="decorate-placement"
        data-kind={kind}
        role="group"
        aria-label={`Place the ${label}`}
        onPointerDown={(event: ReactPointerEvent<HTMLDivElement>) => {
          if (busy) return;
          event.preventDefault();
          dragRef.current = event.pointerId;
          try {
            event.currentTarget.setPointerCapture?.(event.pointerId);
          } catch {
            // Capture is an enhancement; the layer still gets the events.
          }
          measure(event.clientX, event.clientY);
        }}
        onPointerMove={(event) => {
          if (dragRef.current !== event.pointerId) return;
          event.preventDefault();
          measure(event.clientX, event.clientY);
        }}
        onPointerUp={() => {
          dragRef.current = null;
        }}
        onPointerCancel={() => {
          dragRef.current = null;
        }}
      >
        {draft?.preview && chosen ? (
          <div
            className={`object-preview decorate-preview ${chosen}`}
            data-testid="decorate-preview"
            data-depth={chosen}
            aria-hidden="true"
            style={{
              left: draft.preview.left,
              top: draft.preview.top,
              width: draft.preview.width,
              height: draft.preview.height,
            }}
          >
            <ShelfObjectArt kind={kind} printVariant={printVariant} picture={picture} />
          </div>
        ) : null}
        <button
          type="button"
          className="decorate-place-cancel"
          data-testid="decorate-place-cancel"
          aria-label="Cancel placing the piece"
          onPointerDown={(event) => {
            // A press on Cancel is not a shelf tap: it must not pick a spot
            // on its way to discarding the draft.
            event.stopPropagation();
          }}
          onClick={onCancel}
        >
          Cancel
        </button>
      </div>
      {draft
        ? createPortal(
            <div
              className="object-depth-bar decorate-depth-bar"
              data-testid="decorate-depth-control"
              data-anchor-book={draft.spot.anchorBookId ?? undefined}
              data-shelf-id={draft.shelfId}
              role="group"
              aria-label="Where does it stand?"
              style={{
                left: draft.bar?.left,
                top: draft.bar?.top,
                width: draft.bar?.width,
              }}
            >
              <div className="object-depth-head">
                <span className="object-depth-label">
                  Placing · {KIND_LABELS[kind]}
                </span>
                <span className="object-depth-selected">
                  {chosen ? DEPTH_LABELS[chosen].toLowerCase() : "no room"}
                </span>
                <button
                  type="button"
                  className="object-depth-close"
                  data-testid="decorate-depth-close"
                  aria-label="Cancel placing"
                  onClick={onCancel}
                >
                  ×
                </button>
              </div>
              <div className="object-depth-lanes">
                {draft.plan.options.map((depth) => (
                  <button
                    key={depth}
                    type="button"
                    className={`object-depth-lane${
                      chosen === depth ? " is-chosen" : ""
                    }`}
                    data-testid={`decorate-depth-${depth}`}
                    data-depth={depth}
                    aria-label={DEPTH_LANE_LABELS[depth]}
                    aria-pressed={chosen === depth}
                    disabled={busy}
                    onPointerDown={(event) => event.preventDefault()}
                    onClick={() => void commit(depth)}
                  >
                    <span className="object-depth-name">
                      {DEPTH_LANE_LABELS[depth]}
                    </span>
                    <span className="object-depth-sub">
                      {DEPTH_SUBTITLES[depth]}
                    </span>
                  </button>
                ))}
                <button
                  type="button"
                  className="object-depth-lane is-takeoff"
                  data-testid="decorate-cancel"
                  aria-label="Cancel placing the piece"
                  onPointerDown={(event) => event.preventDefault()}
                  onClick={onCancel}
                >
                  <span className="object-depth-name">Cancel</span>
                  <span className="object-depth-sub">nothing placed</span>
                </button>
              </div>
              {draft.plan.withheld ? (
                <p className="object-depth-note">{draft.plan.withheld}</p>
              ) : null}
            </div>,
            document.body,
          )
        : null}
    </>
  );
}
