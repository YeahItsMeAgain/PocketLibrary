import {
  useCallback,
  useEffect,
  useLayoutEffect,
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
} from "../platform";
import { KIND_LABELS } from "./DecorateSheet";
import { anchorElement } from "./ShelfObjects";
import {
  DEPTH_LABELS,
  DEPTH_LANE_LABELS,
  DEPTH_SUBTITLES,
  OBJECT_SIZES,
  depthPlan,
  objectXAtPoint,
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
}

interface DecoratePlacementProps {
  shelf: Shelf;
  kind: ShelfObjectKind;
  /** Every object already on this shelf, for the depth/room plan. */
  objects: readonly ShelfObject[];
  /** The base book ids of this shelf's piles, so `top` is honest. */
  stackBases: readonly number[];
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
  /** The book under the finger; a board seam follows this row item. */
  anchorBookId: number;
  /** Centre-aligned offset for an anchored piece; 0 for a board piece. */
  x: number;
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
  spot: Spot;
  plan: DepthPlan;
  /** The lane the next tap will commit, and the preview's depth. */
  depth: ShelfObjectDepth | null;
  preview: Box | null;
  bar: { left: number; top: number; width: number } | null;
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
 * the front/behind lanes remain available.
 */
function spotAt(
  strip: HTMLElement,
  clientX: number,
  kind: ShelfObjectKind,
): Spot | null {
  const items = rowItems(strip);
  if (items.length === 0) return null;
  const stripRect = strip.getBoundingClientRect();
  const x = clientX - stripRect.left;
  const inside = items.find((item) => x >= item.left && x <= item.right);
  if (inside) {
    return {
      anchorBookId: inside.bookId,
      x: objectXAtPoint(
        clientX,
        OBJECT_SIZES[kind].width,
        stripRect.left + inside.left,
        stripRect.width,
      ),
      preferred: "front",
      atEnd: false,
    };
  }
  if (x < items[0].left) {
    return {
      anchorBookId: items[0].bookId,
      x: objectXAtPoint(
        clientX,
        OBJECT_SIZES[kind].width,
        stripRect.left + items[0].left,
        stripRect.width,
      ),
      preferred: "front",
      atEnd: false,
    };
  }
  let seam = items[0].bookId;
  for (const item of items) {
    if (item.left <= x) seam = item.bookId;
  }
  return {
    anchorBookId: seam,
    x: 0,
    preferred: "board",
    atEnd: seam === items[items.length - 1].bookId,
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
 * Where the piece will land, in the cavity's own coordinates.
 *
 * An anchored box is its anchor's laid-out left edge plus the offset the tap
 * decided; a board box is the seam's right edge plus one hand-placed gap. Board
 * objects already at the same seam are counted first, because they are earlier
 * row items and the new one lands after them. A `top` piece seats its chin on
 * the pile's painted top face, exactly as `useAnchorObjects` does.
 */
function previewBox(
  kind: ShelfObjectKind,
  depth: ShelfObjectDepth,
  spot: Spot,
  strip: HTMLElement,
  cavity: HTMLElement,
  objects: readonly ShelfObject[],
): Box {
  const size = OBJECT_SIZES[kind];
  const stripRect = strip.getBoundingClientRect();
  const cavityRect = cavity.getBoundingClientRect();
  const anchor = anchorElement(strip, spot.anchorBookId);
  if (depth === "board") {
    const items = rowItems(strip);
    const atEnd =
      items.length > 0 && items[items.length - 1].bookId === spot.anchorBookId;
    let right = anchor
      ? anchor.element.offsetLeft + anchor.element.offsetWidth
      : items.reduce((end, item) => Math.max(end, item.right), 0);
    for (const object of objects) {
      if (object.depth !== "board") continue;
      const after = object.afterBookId ?? null;
      // `afterBookId: null` is the row's end, which is the same seam as the
      // last book's id; count either spelling so the preview cannot overlap.
      if (after !== spot.anchorBookId && !(atEnd && after === null)) continue;
      right += SPINE_GAP_PX + OBJECT_SIZES[object.kind].width;
    }
    return {
      left: stripRect.left - cavityRect.left + right + SPINE_GAP_PX,
      top: stripRect.bottom - cavityRect.top - size.height,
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
      stripRect.left -
      cavityRect.left +
      (anchor ? anchor.element.offsetLeft : 0) +
      spot.x,
    top: stripRect.bottom - cavityRect.top - size.height - seat,
    width: size.width,
    height: size.height,
  };
}

/**
 * The "in hand" half of Decorate: a transparent layer over the case while a
 * catalogue piece is waiting to be placed.
 *
 * A tap or a sideways drag picks the book under the finger (a seam or the row's
 * end when the finger is between books). The same honest depth plan as the
 * object bar decides which lanes exist, and the piece is only written when the
 * reader taps a lane. Cancel, Escape or the header's × discards it: nothing is
 * persisted until `onPlace` succeeds.
 */
export function DecoratePlacement({
  shelf,
  kind,
  objects,
  stackBases,
  onPlace,
  onCancel,
}: DecoratePlacementProps) {
  const [target, setTarget] = useState<HTMLElement | null>(null);
  const [draft, setDraft] = useState<PlacementDraft | null>(null);
  const [busy, setBusy] = useState(false);
  const dragRef = useRef<number | null>(null);

  // The overlay and the ghost are portalled into the case's own cavity, so a
  // page scroll cannot separate the preview from the shelf it describes.
  useLayoutEffect(() => {
    let frame = 0;
    const find = () => {
      const node = document.querySelector<HTMLElement>(
        `section[data-shelf-id="${shelf.id}"] .v4-cavity`,
      );
      if (node) {
        setTarget(node);
        return;
      }
      frame = window.requestAnimationFrame(find);
    };
    find();
    return () => {
      if (frame !== 0) window.cancelAnimationFrame(frame);
    };
  }, [shelf.id]);

  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      onCancel();
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [onCancel]);

  const measure = useCallback(
    (clientX: number) => {
      if (!target) return;
      const strip = target.querySelector<HTMLElement>(".v4-books");
      if (!strip) return;
      const spot = spotAt(strip, clientX, kind);
      if (!spot) return;
      const items = rowItems(strip);
      const roomPx = Math.min(
        shelf.widthPx,
        strip.clientWidth > 0 ? strip.clientWidth : shelf.widthPx,
      );
      const plan = depthPlan({
        objects,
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
        stackBases,
      });
      const depth = defaultDepth(plan.options, spot.preferred);
      const caseElement = target.closest<HTMLElement>(".v4-case") ?? target;
      const caseRect = caseElement.getBoundingClientRect();
      const width = Math.min(360, window.innerWidth - 24);
      const bar = {
        left: Math.max(8, (window.innerWidth - width) / 2),
        // The bar sits under the case, clear of the piece it describes. Room
        // for the head, one lane row and the one-line refusal, as the object
        // bar does.
        top: Math.max(
          8,
          Math.min(caseRect.bottom + 10, window.innerHeight - 156),
        ),
        width,
      };
      setDraft({
        spot,
        plan,
        depth,
        preview: depth
          ? previewBox(kind, depth, spot, strip, target, objects)
          : null,
        bar,
      });
    },
    [kind, objects, shelf.id, shelf.widthPx, stackBases, target],
  );

  const commit = useCallback(
    async (depth: ShelfObjectDepth) => {
      if (!draft || busy) return;
      setBusy(true);
      const board = depth === "board";
      const written = await onPlace({
        shelfId: shelf.id,
        kind,
        depth,
        anchorBookId: board ? null : draft.spot.anchorBookId,
        x: board ? 0 : draft.spot.x,
        afterBookId: board
          ? draft.spot.atEnd
            ? null
            : draft.spot.anchorBookId
          : null,
      });
      setBusy(false);
      if (written) setDraft(null);
    },
    [busy, draft, kind, onPlace, shelf.id],
  );

  if (!target) return null;

  const label = KIND_LABELS[kind].toLowerCase();
  const chosen = draft?.depth ?? null;

  return (
    <>
      {createPortal(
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
              // Capture is an enhancement; the portal still gets the events.
            }
            measure(event.clientX);
          }}
          onPointerMove={(event) => {
            if (dragRef.current !== event.pointerId) return;
            event.preventDefault();
            measure(event.clientX);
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
              <ShelfObjectArt kind={kind} />
            </div>
          ) : null}
          <p className="decorate-place-hint" data-testid="decorate-place-hint">
            {draft
              ? "Drag to move it · choose where it stands below"
              : `Tap a book to place the ${label}`}
          </p>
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
        </div>,
        target,
      )}
      {draft
        ? createPortal(
            <div
              className="object-depth-bar decorate-depth-bar"
              data-testid="decorate-depth-control"
              data-anchor-book={draft.spot.anchorBookId}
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
