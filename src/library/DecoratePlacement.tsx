import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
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
import {
  boardSeatForItems,
  clampBoardLeftForCandidate,
  interiorBoundsOf,
} from "./objectPreview";
import {
  DEPTH_LABELS,
  DEPTH_LANE_LABELS,
  DEPTH_SUBTITLES,
  OBJECT_SIZES,
  anchorAtX,
  clampToInteriorPx,
  depthPlan,
  type DepthPlan,
  type InteriorBounds,
} from "./shelfObjectPlan";
import { ShelfObjectArt } from "./shelfObjectArt";
import {
  topObjectBottomAtCentrePx,
  topObjectStoredXPx,
  topObjectTransformCss,
  type PileTopBand,
} from "./stackPose";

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
  /** Each pile's host band, for an on-top placement's stored offset. */
  stackTopBands?: ReadonlyMap<number, PileTopBand>;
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
  isPile: boolean;
  topFace: number;
  marginRight: number;
}

interface Spot {
  /** The book under the preview box's centre: an anchored lane's anchor. */
  anchorBookId: number | null;
  /** Centre-aligned offset for an anchored piece; 0 for a board piece. */
  x: number;
  /** The preview box's left edge, strip-relative and interior-clamped. */
  freeLeft: number;
  /**
   * The board lane's left edge: the finger-centred box pinned beside
   * the shelf's books and board pieces (statefully, from the last
   * board left on this case), so a board placement stops at a
   * neighbour's edge instead of settling over it. Front/behind use
   * `freeLeft` and stay free.
   */
  boardLeft: number;
  /** The seam the board lane's pin retained (committed verbatim). */
  boardSeamAfterBookId: number | null;
  /** The finger's strip-relative x (the board seam's book). */
  fingerX: number;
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
  /** The host band's plane for a `top` preview, appended to translates. */
  transformCss?: string;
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
  cavityRect: DOMRect;
}

/**
 * One measured case, cached at the press: every pointermove inside it is
 * pure arithmetic over this snapshot (no DOM reads, no re-render for
 * position — the same direct-follow motion as an object drag). A move
 * that leaves the cavity re-measures through `targetAt` instead.
 */
interface PlacementCache extends PlacementTarget {
  stripLeft: number;
  stripWidth: number;
  stripBottom: number;
  scrollY: number;
  items: RowItem[];
  bounds: InteriorBounds;
  /** The last board-clamped left on this case (the pinning datum). */
  boardPrevLeft?: number;
  /** The board seam retained across this case's moves. */
  boardSeamAfterBookId?: number | null;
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
      isPile: element.classList.contains("v4-stack-item"),
      topFace: Number(element.dataset.stackTopFace ?? 0),
      marginRight: Number.parseFloat(getComputedStyle(element).marginRight) || 0,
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
function spotFromItems(
  items: readonly RowItem[],
  stripLeft: number,
  bounds: InteriorBounds,
  clientX: number,
  kind: ShelfObjectKind,
): Spot {
  const fingerX = clientX - stripLeft;
  const width = OBJECT_SIZES[kind].width;
  if (items.length === 0) {
    const freeLeft = clampToInteriorPx(fingerX - width / 2, width, bounds);
    return {
      anchorBookId: null,
      x: 0,
      freeLeft,
      boardLeft: freeLeft,
      boardSeamAfterBookId: null,
      fingerX,
      seamBookId: null,
      preferred: "board",
      atEnd: true,
    };
  }
  // The piece follows the finger centred, clamped only to the measured
  // drawn-case interior — never snapped to a book or a seam. Its anchor
  // (for the front/behind lanes) is decided from that box: the book under
  // its centre, with the offset left free (negative is honest when the
  // piece is wider than that book). The board lane's seam is the book
  // under the finger itself.
  const freeLeft = clampToInteriorPx(fingerX - width / 2, width, bounds);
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
    boardLeft: freeLeft,
    boardSeamAfterBookId: null,
    fingerX,
    seamBookId: seam,
    preferred: inside || fingerX < items[0].left ? "front" : "board",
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
 * decided; a board box is the finger-followed box itself (its seam and free
 * seat offset are decided at the lane tap). On an empty shelf there is no
 * anchor, so the piece starts at the row's left edge. A `top` piece seats
 * its chin on the pile's painted top face, exactly as `useAnchorObjects`
 * does.
 */
function previewBoxFromCache(
  cache: PlacementCache,
  kind: ShelfObjectKind,
  depth: ShelfObjectDepth,
  spot: Spot,
  stackTopBands?: ReadonlyMap<number, PileTopBand>,
): Box {
  const size = OBJECT_SIZES[kind];
  if (depth === "board") {
    // The board preview is the finger-followed box pinned beside its
    // neighbours (see `Spot.boardLeft`) — it stops at a book's or a
    // piece's edge instead of painting over it. The lane tap commits
    // that seam plus the free offset from its seat to this box, so the
    // piece lands where the preview stood.
    return {
      left: cache.stripLeft + spot.boardLeft,
      top: cache.stripBottom - size.height,
      width: size.width,
      height: size.height,
    };
  }
  const anchorItem =
    spot.anchorBookId === null
      ? null
      : (cache.items.find((item) => item.bookId === spot.anchorBookId) ??
        null);
  const left =
    cache.stripLeft +
    clampToInteriorPx(
      (anchorItem ? anchorItem.left : 0) + spot.x,
      size.width,
      cache.bounds,
    );
  let seat = 0;
  let transformCss: string | undefined;
  if (depth === "top" && anchorItem?.isPile) {
    const host = stackTopBands?.get(anchorItem.bookId);
    if (host) {
      // The cover point under the previewed centre, exactly as settled.
      const centrePile =
        left - cache.stripLeft - anchorItem.left + size.width / 2;
      seat = topObjectBottomAtCentrePx(centrePile, host);
      transformCss = topObjectTransformCss(host);
    } else {
      seat = anchorItem.topFace;
    }
  }
  return {
    left,
    top: cache.stripBottom - size.height - seat,
    width: size.width,
    height: size.height,
    transformCss,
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
  stackTopBands,
  onPlace,
  onCancel,
}: DecoratePlacementProps) {
  const [draft, setDraft] = useState<PlacementDraft | null>(null);
  const [busy, setBusy] = useState(false);
  const dragRef = useRef<number | null>(null);
  // The measured case cache, the latest spot/box (position paints from
  // these by direct transform between discrete draft updates), and the
  // draft key (shelf + anchor + seam + preferred lane) that decides
  // whether a move needs React at all.
  const cacheRef = useRef<PlacementCache | null>(null);
  const spotRef = useRef<{ shelfId: number; spot: Spot } | null>(null);
  const draftKeyRef = useRef<string | null>(null);
  const liveBoxRef = useRef<Box | null>(null);
  const previewBaseRef = useRef({ left: 0, top: 0 });
  const previewRef = useRef<HTMLDivElement | null>(null);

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
          cavityRect: rect,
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

  /**
   * The pure draft computation over a cached case: spot, honest depth
   * plan and preview box, with no DOM reads. `measure` fills the cache
   * from the DOM once per press (and per case change); moves inside the
   * cached cavity run only this.
   */
  const computeDraft = useCallback(
    (cache: PlacementCache, clientX: number, clientY: number) => {
      const { shelf, items } = cache;
      void clientY;
      const rawSpot = spotFromItems(
        items,
        cache.stripLeft,
        cache.bounds,
        clientX,
        kind,
      );
      const objectsOnShelf = objects.filter(
        (object) => object.shelfId === shelf.id,
      );
      // The board lane's pinned left, stateful across this case's moves:
      // the tap's seam is fixed, the box slides along neighbours and
      // stops at their edges. Computed on every move (front included)
      // so tapping the Board lane commits the clamped pose the finger
      // actually reached, never a box over a neighbour.
      const tapSeat = boardSeatForItems(
        items,
        objectsOnShelf,
        OBJECT_SIZES[kind],
        rawSpot.seamBookId,
        cache.bounds,
      );
      const clamped = clampBoardLeftForCandidate({
        desired: rawSpot.freeLeft,
        prev: cache.boardPrevLeft ?? rawSpot.freeLeft,
        candidateWidth: OBJECT_SIZES[kind].width,
        items,
        objects: objectsOnShelf,
        moving: null,
        bounds: cache.bounds,
        fixedSeamAfterBookId: tapSeat.afterBookId,
        retainedSeamAfterBookId: cache.boardSeamAfterBookId,
      });
      const boardLeft = clamped.left;
      cache.boardPrevLeft = boardLeft;
      cache.boardSeamAfterBookId = clamped.seamAfterBookId;
      const spot: Spot = {
        ...rawSpot,
        boardLeft,
        boardSeamAfterBookId: clamped.seamAfterBookId,
      };
      const roomPx = Math.min(
        shelf.widthPx,
        cache.stripWidth > 0 ? cache.stripWidth : shelf.widthPx,
      );
      // The board lane fits when the previewed box itself fits the
      // measured interior (it is clamped there, so only a piece wider
      // than the interior can fail) and the row budget fits — the budget
      // is `depthPlan`'s own check below.
      const boardSeamFit =
        spot.freeLeft + OBJECT_SIZES[kind].width <= cache.bounds.maxRight;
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
          Math.min(cache.caseRect.bottom + 10, window.innerHeight - 156),
        ),
        width,
      };
      return {
        shelfId: shelf.id,
        spot,
        plan,
        depth,
        preview: depth
          ? previewBoxFromCache(cache, kind, depth, spot, stackTopBands)
          : null,
        bar,
      } satisfies PlacementDraft;
    },
    [kind, objects, stacks, stackTopBands],
  );

  const applyDraft = useCallback((next: PlacementDraft) => {
    spotRef.current = { shelfId: next.shelfId, spot: next.spot };
    liveBoxRef.current = next.preview;
    draftKeyRef.current = [
      next.shelfId,
      next.spot.anchorBookId,
      next.spot.seamBookId,
      next.spot.preferred,
      next.spot.atEnd,
      next.depth,
      next.plan.options.join(","),
    ].join("|");
    setDraft(next);
  }, []);

  /** Full measure: resolve the case under the point and cache it. */
  const measure = useCallback(
    (clientX: number, clientY: number) => {
      const target = targetAt(clientX, clientY);
      if (!target) return;
      const stripRect = target.strip.getBoundingClientRect();
      const cache: PlacementCache = {
        ...target,
        stripLeft: stripRect.left,
        stripWidth: stripRect.width,
        stripBottom: stripRect.bottom,
        scrollY: window.scrollY,
        items: rowItems(target.strip),
        bounds: interiorBoundsOf(target.strip),
      };
      cacheRef.current = cache;
      applyDraft(computeDraft(cache, clientX, clientY));
    },
    [applyDraft, computeDraft, targetAt],
  );

  /**
   * A move: inside the cached cavity it is pure arithmetic plus one
   * direct-transform write — React hears about it only when the anchor,
   * seam or preferred lane changes (the bar's readouts). Leaving the
   * cavity re-measures, so the piece can cross to another case.
   */
  const moveWithin = useCallback(
    (clientX: number, clientY: number) => {
      const cache = cacheRef.current;
      // A wall scroll under the carrying finger stale-dates the cached
      // case rects: re-measure, exactly as leaving the cavity does.
      if (cache && window.scrollY !== cache.scrollY) {
        measure(clientX, clientY);
        return;
      }
      if (
        !cache ||
        clientX < cache.cavityRect.left ||
        clientX > cache.cavityRect.right ||
        clientY < cache.cavityRect.top ||
        clientY > cache.cavityRect.bottom
      ) {
        measure(clientX, clientY);
        return;
      }
      const next = computeDraft(cache, clientX, clientY);
      spotRef.current = { shelfId: next.shelfId, spot: next.spot };
      liveBoxRef.current = next.preview;
      const key = [
        next.shelfId,
        next.spot.anchorBookId,
        next.spot.seamBookId,
        next.spot.preferred,
        next.spot.atEnd,
        next.depth,
        next.plan.options.join(","),
      ].join("|");
      if (key !== draftKeyRef.current) {
        applyDraft(next);
        return;
      }
      const el = previewRef.current;
      if (el && next.preview) {
        el.style.transform =
          `translate3d(${next.preview.left - previewBaseRef.current.left}px, ` +
          `${next.preview.top - previewBaseRef.current.top}px, 0)` +
          (next.preview.transformCss ? ` ${next.preview.transformCss}` : "");
      }
    },
    [applyDraft, computeDraft, measure],
  );

  const commit = useCallback(
    async (depth: ShelfObjectDepth) => {
      // The spot ref is the latest finger position even when the last
      // moves painted by transform alone and never re-rendered the draft.
      const latest = spotRef.current;
      if (!draft || !latest || busy) return;
      setBusy(true);
      const board = depth === "board";
      // A board piece stores its seam (the book the tap stands over —
      // the placement datum the spot already carries) plus the free
      // offset from that seam's seat to the previewed box, so it lands
      // exactly where the preview stood. The cached case is the one the
      // draft was measured on; without it the seat offset is 0 and the
      // landed-drift pass still corrects the paint.
      let boardX = 0;
      let boardAfter: number | null = latest.spot.atEnd
        ? null
        : latest.spot.seamBookId;
      if (board) {
        const cache = cacheRef.current;
        if (cache && cache.shelf.id === latest.shelfId) {
          const seat = boardSeatForItems(
            cache.items,
            objects.filter((object) => object.shelfId === latest.shelfId),
            OBJECT_SIZES[kind],
            latest.spot.boardSeamAfterBookId,
            cache.bounds,
          );
          boardX = Math.round(latest.spot.boardLeft - seat.rawLeft);
          boardAfter = seat.afterBookId;
        }
      }
      // An on-top piece stores its offset measured at the pile's
      // reference yaw, through its host band's current turn (see
      // `topObjectLeftPx`), so it lands on the previewed box and then
      // rides the band. The spot's x is the pile-coord left edge (the
      // pile item's left is the pile-coord origin), so its centre is
      // x + width/2.
      let placedX = latest.spot.x;
      if (depth === "top" && latest.spot.anchorBookId !== null) {
        const host = stackTopBands?.get(latest.spot.anchorBookId);
        if (host) {
          const width = OBJECT_SIZES[kind].width;
          placedX = Math.round(
            topObjectStoredXPx(latest.spot.x + width / 2, width, host),
          );
        }
      }
      const written = await onPlace({
        shelfId: latest.shelfId,
        kind,
        depth,
        anchorBookId: board ? null : latest.spot.anchorBookId,
        x: board ? boardX : placedX,
        afterBookId: board ? boardAfter : null,
        previewLeftStrip: board ? latest.spot.boardLeft : latest.spot.freeLeft,
        printVariant,
        picture,
      });
      setBusy(false);
      if (written) {
        setDraft(null);
        spotRef.current = null;
        liveBoxRef.current = null;
        draftKeyRef.current = null;
      }
    },
    [busy, draft, kind, objects, onPlace, picture, printVariant, stackTopBands],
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
          moveWithin(event.clientX, event.clientY);
        }}
        onPointerUp={() => {
          dragRef.current = null;
        }}
        onPointerCancel={() => {
          dragRef.current = null;
        }}
      >
        {draft?.preview && chosen ? (
          <PreviewBox
            chosen={chosen}
            preview={draft.preview}
            liveBox={liveBoxRef.current ?? draft.preview}
            previewRef={previewRef}
            baseRef={previewBaseRef}
            kind={kind}
            printVariant={printVariant}
            picture={picture}
          />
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

/**
 * The in-hand preview: its box is the last discrete draft's, and position
 * is only ever the direct transform `moveWithin` writes against that
 * base. The base is published in a layout effect AFTER the commit that
 * paints it, so a move can never race a half-rendered base (the spike a
 * render-phase assignment caused in the object drag's first cut).
 */
function PreviewBox({
  chosen,
  preview,
  liveBox,
  previewRef,
  baseRef,
  kind,
  printVariant,
  picture,
}: {
  chosen: ShelfObjectDepth;
  preview: Box;
  liveBox: Box;
  previewRef: RefObject<HTMLDivElement | null>;
  baseRef: { current: { left: number; top: number } };
  kind: ShelfObjectKind;
  printVariant?: ShelfPrintVariant;
  picture?: ShelfPictureStyle;
}) {
  useLayoutEffect(() => {
    baseRef.current = { left: preview.left, top: preview.top };
    const el = previewRef.current;
    if (el) {
      el.style.transform =
        `translate3d(${liveBox.left - preview.left}px, ${liveBox.top - preview.top}px, 0)` +
        (preview.transformCss ? ` ${preview.transformCss}` : "");
    }
    // Only a new discrete draft re-bases; liveBox moves between drafts
    // are painted imperatively by the parent.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [preview]);
  return (
    <div
      ref={previewRef}
      className={`object-preview decorate-preview ${chosen}`}
      data-testid="decorate-preview"
      data-depth={chosen}
      aria-hidden="true"
      style={{
        left: preview.left,
        top: preview.top,
        width: preview.width,
        height: preview.height,
      }}
    >
      <ShelfObjectArt kind={kind} printVariant={printVariant} picture={picture} />
    </div>
  );
}
