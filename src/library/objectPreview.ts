import type {
  ShelfObject,
  ShelfObjectDepth,
} from "../platform";
import {
  CASE_INTERIOR_MARGIN_PX,
  anchorAtX,
  clampToInteriorPx,
  pinBoardLeftPx,
  sizeOfObject,
  type InteriorBounds,
  type ObstacleInterval,
} from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";
import {
  topObjectBottomAtCentrePx,
  topObjectLeftPx,
  topObjectStoredXPx,
  topObjectTransformCss,
  type PileTopBand,
} from "./stackPose";
import type { ShelfSlotBox } from "./shelfObjectPlan";

/**
 * Where a moving shelf object will land, and where its box may stand on the
 * board — the preview maths shared by the object drag, kept out of
 * `ShelfObjects.tsx` so that file stays the gesture and the view. Every
 * answer here keeps the object's whole box inside the drawn case interior.
 *
 * The drag is free, as in the prototype: the preview follows the finger with
 * its grab offset preserved (the gesture carries `left`, the strip-relative
 * box edge under the finger), clamped only to the case interior, at every
 * depth. Anchors are decided at commit from that box — the book under its
 * centre for an anchored depth, that book's seam plus the free offset from
 * its seat for the board — so the preview a reader watches is the pose the
 * drop commits, pixel for pixel, and a depth flip never moves the box.
 */

/**
 * The drawn case interior, measured from the live case frame in
 * strip-relative px: the inner edges of the pilasters (`.v4-pil-l`'s right
 * edge, `.v4-pil-r`'s left edge). This is the ONLY limit a free object drag
 * or placement knows: at the measured frame edges (±0 px), never the
 * stylesheet's arithmetic. Falls back to the back panel (`.v4-back`) only
 * when a case has no pilasters to measure, then to the stylesheet margin.
 *
 * Why the frame, not the back panel: the thin gold line in the pixels IS
 * `.v4-back`'s own 1 px border (overlay + pixel peaks at both border
 * columns), and every depth already touched it — yet the owner still
 * judged objects stopped short, by the 13 px between that line and the
 * pilaster inner edge he reads as "inside the shelf" (the frame the
 * pilasters, crown and lip draw). Clamping to the panel alone stranded
 * every hard-left/right box 13 px inside the frame he sees. The pilaster
 * inner edges are that frame's own measured rects, so a box edge may
 * touch the frame without ever painting over a pilaster.
 */
export function interiorBoundsOf(strip: HTMLElement): InteriorBounds {
  const stripRect = strip.getBoundingClientRect();
  const cavity = strip.closest<HTMLElement>(".v4-cavity");
  const pilL = cavity?.querySelector<HTMLElement>(".v4-pil-l");
  const pilR = cavity?.querySelector<HTMLElement>(".v4-pil-r");
  if (pilL && pilR) {
    return {
      minLeft: pilL.getBoundingClientRect().right - stripRect.left,
      maxRight: pilR.getBoundingClientRect().left - stripRect.left,
    };
  }
  const back = cavity?.querySelector<HTMLElement>(".v4-back");
  if (!back) {
    return {
      minLeft: CASE_INTERIOR_MARGIN_PX,
      maxRight: stripRect.width - CASE_INTERIOR_MARGIN_PX,
    };
  }
  const backRect = back.getBoundingClientRect();
  return {
    minLeft: backRect.left - stripRect.left,
    maxRight: backRect.right - stripRect.left,
  };
}

/** One row item (a standing spine, or a pile addressed by its base book). */
export interface RowItemBox extends ShelfSlotBox {
  width: number;
  /** True when the item is a pile: the only anchor an `on-top` object seats on. */
  isPile: boolean;
  /** A pile's painted top face in strip px (0 for a lone spine). */
  topFace: number;
  /**
   * The lean margin after this item's border box: in the flex row the next
   * item stands marginRight + gap past `right`, and a board seat must
   * count it or it lands a margin short of the row's own layout.
   */
  marginRight: number;
}

/** The shelf's addressable row items, in layout order, from its books strip. */
export function rowItemsOf(strip: HTMLElement): RowItemBox[] {
  return Array.from(
    strip.querySelectorAll<HTMLElement>(
      ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
    ),
  ).map((item) => ({
    bookId: Number(item.dataset.bookId),
    left: item.offsetLeft,
    right: item.offsetLeft + item.offsetWidth,
    width: item.offsetWidth,
    isPile: item.classList.contains("v4-stack-item"),
    topFace: Number(item.dataset.stackTopFace ?? 0),
    marginRight: Number.parseFloat(getComputedStyle(item).marginRight) || 0,
  }));
}

/** The row item a strip x belongs to (its slot, else the nearest one). */
export function centreAnchorOf(
  items: readonly RowItemBox[],
  centreX: number,
): RowItemBox | null {
  const bookId = anchorAtX(items, centreX);
  return items.find((item) => item.bookId === bookId) ?? null;
}

/**
 * Row items as they will stand once `moving`'s own board slot (if any) is
 * gone: items after its seam shift left by its width plus the seam gap.
 * Every commit and seat computation runs in this post-commit layout, so a
 * board piece carried to a front drop — or to another seam — lands where
 * its preview stood instead of a slot-width away from it. The lean margins
 * in the snapshot already match the post-commit plan (the signed board
 * reserve, below); only the flex slot itself needs removing arithmetically.
 */
export function withoutBoardSlot(
  items: readonly RowItemBox[],
  moving: ShelfObject | null | undefined,
): RowItemBox[] {
  if (!moving || moving.depth !== "board") {
    return items.map((item) => ({ ...item }));
  }
  const slotPx = sizeOfObject(moving).width + SPINE_GAP_PX;
  const after = moving.afterBookId ?? null;
  const seamAt = items.findIndex((item) => item.bookId === after);
  // `afterBookId: null` (or a deleted anchor) is the row's end: no item
  // stands after the slot, so nothing shifts.
  const cut = after === null || seamAt < 0 ? items.length - 1 : seamAt;
  return items.map((item, index) =>
    index > cut
      ? { ...item, left: item.left - slotPx, right: item.right - slotPx }
      : { ...item },
  );
}

/**
 * The pile an `on-top` drop seats on and the height its painted top face
 * offers: the pile under the point when there is one, else the nearest
 * pile — a drop latched from the depth bar releases over the bar, not over
 * the pile, and the modelled seat is still that pile's top face. Pure over
 * already-measured items: this is the per-move form.
 */
export function topSeatForItems(
  items: readonly RowItemBox[],
  centreX: number,
  stackTopFaces?: ReadonlyMap<number, number>,
  stackTopBands?: ReadonlyMap<number, PileTopBand>,
): { baseBookId: number; seat: number } | null {
  const piles = items.filter((item) => item.isPile);
  const pile =
    piles.find((item) => centreX >= item.left && centreX <= item.right) ??
    piles.reduce<RowItemBox | null>((best, item) => {
      const distance =
        centreX < item.left
          ? item.left - centreX
          : centreX > item.right
            ? centreX - item.right
            : 0;
      const bestDistance = best
        ? centreX < best.left
          ? best.left - centreX
          : centreX > best.right
            ? centreX - best.right
            : 0
        : Number.POSITIVE_INFINITY;
      return distance < bestDistance ? item : best;
    }, null);
  if (!pile) return null;
  // With the host band the seat is the cover point under this centre
  // (inset, sloping with the turn, pad-corrected to the layer's bottom);
  // the scalar top face is the fallback when host geometry is absent
  // (a cross-shelf target measured from the DOM alone).
  const host = stackTopBands?.get(pile.bookId);
  return {
    baseBookId: pile.bookId,
    seat: host
      ? topObjectBottomAtCentrePx(centreX - pile.left, host)
      : (stackTopFaces?.get(pile.bookId) ?? pile.topFace),
  };
}

/** The DOM form of `topSeatForItems`, for the discrete commit/preview reads. */
export function topSeatAt(
  strip: HTMLElement,
  centreX: number,
  stackTopFaces?: ReadonlyMap<number, number>,
  stackTopBands?: ReadonlyMap<number, PileTopBand>,
): { baseBookId: number; seat: number } | null {
  return topSeatForItems(rowItemsOf(strip), centreX, stackTopFaces, stackTopBands);
}

/**
 * Where a board piece's SEAT sits at `seamBookId`'s seam, in the layout whose
 * items are `items` (already without the moving piece's own slot): the seam
 * book's right edge (plus its lean margin), then the board pieces that
 * render before this one at the same seam, then the seam gap. The seat is
 * the flex slot the piece spends width at; its painted box is seat + the
 * stored free `x`, so the seat is a datum, not the pose — a board drag
 * follows the finger exactly like a front one and commits
 * `x = paintedLeft - rawLeft`. `left` is the same seat clamped into the
 * measured interior (the pose a stored `x` of 0 paints at).
 *
 * Peer order is the row's render order (the stored list's order): pass
 * `movingId` with the unfiltered list and only peers *before* the moving
 * piece count toward its seat — the flex row puts its slot there, whatever
 * peers follow it. A piece not in the list yet (a placement) renders after
 * every peer at the seam, so all of them count.
 */
export function boardSeatForItems(
  items: readonly RowItemBox[],
  objects: readonly ShelfObject[],
  candidateSize: { width: number },
  seamBookId: number | null,
  bounds: InteriorBounds,
  movingId?: number,
): { left: number; rawLeft: number; afterBookId: number | null } {
  const last = items[items.length - 1] ?? null;
  const seam =
    seamBookId === null
      ? null
      : (items.find((item) => item.bookId === seamBookId) ?? null);
  const atEnd = !seam || seam.bookId === last?.bookId;
  const afterBookId = atEnd ? null : seam.bookId;
  // The seam book's lean margin stands between its border box and the
  // next row item; the seat starts after it, exactly where the flex row
  // will put the slot.
  const base = seam && !atEnd ? seam : last;
  let seamRight = base ? base.right + base.marginRight : 0;
  const movingIndex =
    movingId === undefined
      ? -1
      : objects.findIndex((object) => object.id === movingId);
  for (const [index, object] of objects.entries()) {
    if (object.depth !== "board") continue;
    if (object.id === movingId) continue;
    if (movingIndex >= 0 && index > movingIndex) continue;
    const after = object.afterBookId ?? null;
    if (after !== afterBookId && !(atEnd && after === null)) continue;
    seamRight += SPINE_GAP_PX + sizeOfObject(object).width;
  }
  const rawLeft = seamRight + (items.length > 0 ? SPINE_GAP_PX : 0);
  return {
    left: clampToInteriorPx(rawLeft, candidateSize.width, bounds),
    rawLeft,
    afterBookId,
  };
}

/**
 * How much lean room a depth choice must simulate before the drop measures
 * its anchor. Joining the board spends the piece's width plus its seam gap
 * (positive); leaving it for an anchored depth gives that slot back
 * (negative), so the row the preview and the commit plan measure is the
 * row the drop will paint into — neighbours stop jumping at release.
 * `poseShelfLeans` reads a negative reserve as spend already removed.
 */
export function reserveWidthFor(
  object: ShelfObject,
  depth: ShelfObjectDepth | null,
): number {
  const width = sizeOfObject(object).width;
  if (depth === "board" && object.depth !== "board") return width;
  if (depth !== null && depth !== "board" && object.depth === "board") {
    return -(width + SPINE_GAP_PX);
  }
  return 0;
}

/**
 * Everything a drag's pointermove may read, measured ONCE at pickup (and
 * re-measured only when the depth lane — and with it the lean reserve —
 * changes): the strip's client rect, the measured interior, and the row
 * items in their post-commit layout. A move handler that reads none of
 * these from the DOM cannot force a reflow mid-drag.
 */
export interface DragSnapshot {
  stripLeft: number;
  stripTop: number;
  /** The wall's scroll position when measured: a carrying finger must
   * never be judged (depth-by-Y, floor) against another scroll position's
   * client rects, so a changed scrollY forces a re-snapshot. */
  scrollY: number;
  stripWidth: number;
  stripBottom: number;
  bounds: InteriorBounds;
  /** Row items in the post-commit layout (the moving slot removed). */
  items: RowItemBox[];
  /** Row items as painted on screen (the finger's seam lookup). */
  screenItems: RowItemBox[];
  origin: { left: number; top: number };
}

export function snapshotOf(
  strip: HTMLElement,
  origin: { left: number; top: number },
  moving?: ShelfObject | null,
): DragSnapshot {
  const rect = strip.getBoundingClientRect();
  const screenItems = rowItemsOf(strip);
  return {
    stripLeft: rect.left,
    stripTop: rect.top,
    scrollY: window.scrollY,
    stripWidth: rect.width,
    stripBottom: rect.bottom,
    bounds: interiorBoundsOf(strip),
    items: withoutBoardSlot(screenItems, moving),
    screenItems,
    origin,
  };
}

/** The followed box's left edge for a finger at `clientX`, interior-clamped. */
export function followedLeftPx(
  snapshot: DragSnapshot,
  clientX: number,
  grabOffsetX: number,
  width: number,
): number {
  return clampToInteriorPx(
    clientX - snapshot.stripLeft - grabOffsetX,
    width,
    snapshot.bounds,
  );
}

/**
 * The intervals a settled board box must not paint over, in the layout
 * the commit will paint into: the row items (books and piles) plus the
 * painted boxes of the other board pieces, with everything standing
 * after the candidate's own seam shifted right by the candidate's slot
 * (its width plus the seam gap) — the shift its flex slot makes on
 * commit. A mid-row board piece therefore fits exactly in the slot it
 * creates, with only the seam gaps as free play, while at the row's end
 * the whole tail of the case is free. Peer pieces paint at their seats
 * in the same unshifted layout, then shift with the row if they stand
 * after the candidate's insertion point (their seam group, then their
 * order within it; a placement-in-hand piece inserts after every peer).
 */
export function boardObstacleIntervals(args: {
  items: readonly RowItemBox[];
  /** Every object on the shelf (the moving one included when it exists). */
  objects: readonly ShelfObject[];
  moving: ShelfObject | null;
  /** The candidate's scaled width (its slot spends this on commit). */
  candidateWidth: number;
  seamAfterBookId: number | null;
  bounds: InteriorBounds;
}): ObstacleInterval[] {
  const { items, objects, moving, candidateWidth, seamAfterBookId, bounds } = args;
  const peers = objects.filter(
    (object) => object.depth === "board" && object.id !== moving?.id,
  );
  const shiftPx = candidateWidth + SPINE_GAP_PX;
  const itemIndexOf = (bookId: number | null | undefined): number => {
    if (bookId === null || bookId === undefined) return items.length;
    const index = items.findIndex((item) => item.bookId === bookId);
    return index < 0 ? items.length : index;
  };
  const candidateGroup = itemIndexOf(seamAfterBookId);
  let candidateOrder = Number.POSITIVE_INFINITY;
  if (moving) {
    // Order among seam peers is the full list's order (the seat datum
    // and the flex row both use it): a piece joining the board from
    // the front keeps its list place among the board peers before it,
    // even though it is not one of them yet.
    const movingIndex = objects.findIndex((object) => object.id === moving.id);
    candidateOrder =
      movingIndex < 0
        ? peers.length
        : peers.filter(
            (peer) => objects.findIndex((object) => object.id === peer.id) < movingIndex,
          ).length;
  }
  const obstacles: ObstacleInterval[] = items.map((item, index) => {
    const shift = index > candidateGroup ? shiftPx : 0;
    return { left: item.left + shift, right: item.right + shift };
  });
  for (const [peerIndex, peer] of peers.entries()) {
    const peerWidth = sizeOfObject(peer).width;
    const seat = boardSeatForItems(
      items,
      peers,
      sizeOfObject(peer),
      peer.afterBookId ?? null,
      bounds,
      peer.id,
    );
    const painted = clampToInteriorPx(seat.rawLeft + peer.x, peerWidth, bounds);
    const group = itemIndexOf(peer.afterBookId ?? null);
    const shift =
      group > candidateGroup ||
      (group === candidateGroup && peerIndex >= candidateOrder)
        ? shiftPx
        : 0;
    obstacles.push({ left: painted + shift, right: painted + shift + peerWidth });
  }
  return obstacles;
}

/**
 * Pin a board candidate's painted left beside its neighbours (books and
 * board peers, in the post-commit layout), statefully from `prev` — see
 * `pinBoardLeftPx`. The seam is fixed before clamping — the book under
 * the finger-followed box's centre (`seamLeft`, in the pickup grab
 * frame) for a drag, the tap's book for placement — because the seam
 * is a stored datum the commit writes explicitly; the clamped box's
 * centre may sit in the next book's screen span without changing which
 * seam slot the piece spends. (Iterating the seam from the clamped
 * centre oscillates: each pin lands the centre in the next book, whose
 * layout pins further right, until a range runs empty.)
 *
 * Seam retention: a drag/placement carries the seam it last settled
 * under (`retainedSeamAfterBookId`) and keeps it while the previous
 * box stays feasible in that seam's layout — switching seams the
 * moment the finger crosses a book would shift every following
 * neighbour by a slot width and teleport the pinned box. The seam
 * adopts the finger's new seam only when both layouts pin to the same
 * left (the box is then free in both, so the switch is invisible), or
 * when the previous box is no longer feasible under the retained seam
 * (a lane flip onto the board from the front). The caller stores the
 * returned seam and commits it, so preview and commit spend one seam.
 * Front/behind/top never call this: their overlap stays free.
 */
export function clampBoardLeftForCandidate(args: {
  desired: number;
  prev: number;
  /** The candidate's scaled width. */
  candidateWidth: number;
  items: readonly RowItemBox[];
  objects: readonly ShelfObject[];
  moving: ShelfObject | null;
  bounds: InteriorBounds;
  /** The seam for a painted left (drag/commit form). */
  seamForLeft?: (left: number) => number | null;
  /** The finger-followed left the seam is derived from (drag form). */
  seamLeft?: number;
  /** A fixed seam (placement-in-hand's tap seam, already normalized). */
  fixedSeamAfterBookId?: number | null;
  /**
   * The seam retained from the previous move (`undefined` for none yet;
   * `null` is a real retained seam — the row's end).
   */
  retainedSeamAfterBookId?: number | null;
}): { left: number; seamAfterBookId: number | null } {
  const width = args.candidateWidth;
  const obstaclesFor = (seamAfterBookId: number | null) =>
    boardObstacleIntervals({
      items: args.items,
      objects: args.objects,
      moving: args.moving,
      candidateWidth: args.candidateWidth,
      seamAfterBookId,
      bounds: args.bounds,
    });
  const pinIn = (seamAfterBookId: number | null) =>
    pinBoardLeftPx(
      args.desired,
      args.prev,
      width,
      obstaclesFor(seamAfterBookId),
      args.bounds,
    );
  const desiredSeam = args.seamForLeft
    ? args.seamForLeft(args.seamLeft ?? args.desired)
    : (args.fixedSeamAfterBookId ?? null);
  const retained = args.retainedSeamAfterBookId;
  if (retained === undefined || retained === desiredSeam) {
    return { left: pinIn(desiredSeam), seamAfterBookId: desiredSeam };
  }
  const retainedLeft = pinIn(retained);
  const desiredLeft = pinIn(desiredSeam);
  if (retainedLeft === desiredLeft) {
    return { left: desiredLeft, seamAfterBookId: desiredSeam };
  }
  const prevClamped = clampToInteriorPx(args.prev, width, args.bounds);
  const prevFeasible = obstaclesFor(retained).every(
    (obstacle) =>
      Math.min(prevClamped + width, obstacle.right) -
        Math.max(prevClamped, obstacle.left) <=
      0,
  );
  if (prevFeasible) {
    return { left: retainedLeft, seamAfterBookId: retained };
  }
  return { left: desiredLeft, seamAfterBookId: desiredSeam };
}

export type CommitPlan =
  | {
      ok: true;
      depth: ShelfObjectDepth;
      anchorBookId: number | null;
      x: number;
      afterBookId: number | null;
      /**
       * The strip-relative left the commit paints at — for a board drop
       * the neighbour-clamped left, so the landed-drift pass corrects
       * toward the clamped preview and never back over a neighbour.
       */
      left: number;
    }
  | { ok: false; message: string };

/**
 * The commit a free drag makes for `depth`, from the followed box: the book
 * under the box's centre anchors a front/behind drop (its stored `x` may go
 * negative when the object is wider than that book — the paint clamp and
 * this box agree, so the drop lands where the preview stood); a board drop
 * stands after that same centre book, its stored `x` the free offset from
 * that seam's seat to the previewed box — the painted box is seat + `x`,
 * so the drop lands where the preview stood at every depth, with no seat
 * teleport at the flip or the release. The board's room refusal is the
 * row budget's (the core's `shelf_full`), never the interior's: the
 * previewed box is already clamped inside it. `on-top` needs the centre
 * over a pile.
 */
export function commitPlanFor(
  gesture: {
    object: ShelfObject;
    left: number;
    fingerX: number;
    /**
     * The raw finger-followed left before board neighbour pinning: the
     * board seam is derived from its centre, exactly as the drag's
     * preview clamp derived it, so preview and commit spend the same
     * seam (the clamped box's own centre may sit in the next book).
     */
    freeLeft?: number;
    /**
     * The seam the drag preview retained while pinning; when present
     * the commit spends it verbatim instead of re-deriving a seam the
     * preview never clamped in.
     */
    boardSeamAfterBookId?: number | null;
    stackTopFaces?: ReadonlyMap<number, number>;
    /** Each pile's host band, for an on-top drop's stored offset. */
    stackTopBands?: ReadonlyMap<number, PileTopBand>;
  },
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  objects: readonly ShelfObject[],
): CommitPlan {
  const size = sizeOfObject(gesture.object);
  const bounds = interiorBoundsOf(strip);
  const left = clampToInteriorPx(gesture.left, size.width, bounds);
  const centre = left + size.width / 2;
  // Post-commit layout: without the moving piece's own board slot, under
  // the lean plan the signed reserve already simulated. Measuring here is
  // what makes the drop land on the previewed box with no settle jump.
  const screenItems = rowItemsOf(strip);
  const items = withoutBoardSlot(screenItems, gesture.object);
  if (depth === "board") {
    // A settled board box never paints over a book or a neighbouring
    // piece: clamp the previewed left beside them in the post-commit
    // layout (a no-op when the drag preview already stood clamped, so
    // the common release has no jump; a lane flick straight onto Board
    // clamps from the painted box itself). The seam stays the book
    // under the previewed box's centre — the same datum the finger-
    // followed box itself reports, never the raw finger (whose grab
    // offset would seat a wide piece a book away from where it was
    // carried) — and the stored offset carries the box from that seam's
    // seat to exactly the clamped left. The seam is not re-derived
    // from the clamped centre: it is the slot this commit spends.
    const seamCentre = (gesture.freeLeft ?? left) + size.width / 2;
    const seamBookId =
      gesture.boardSeamAfterBookId !== undefined
        ? gesture.boardSeamAfterBookId
        : (centreAnchorOf(items, seamCentre)?.bookId ?? null);
    const seat = boardSeatForItems(
      items,
      objects,
      size,
      seamBookId,
      bounds,
      gesture.object.id,
    );
    const boardLeft = clampBoardLeftForCandidate({
      desired: left,
      prev: left,
      candidateWidth: size.width,
      items,
      objects,
      moving: gesture.object,
      bounds,
      fixedSeamAfterBookId: seat.afterBookId,
    }).left;
    return {
      ok: true,
      depth,
      anchorBookId: null,
      x: Math.round(boardLeft - seat.rawLeft),
      afterBookId: seat.afterBookId,
      left: boardLeft,
    };
  }
  if (depth === "top") {
    const seat = topSeatForItems(
      items,
      centre,
      gesture.stackTopFaces,
      gesture.stackTopBands,
    );
    const pile = seat
      ? items.find((item) => item.bookId === seat.baseBookId)
      : undefined;
    if (!seat || !pile) {
      return {
        ok: false,
        message: "On top needs a stack: lay two books flat first.",
      };
    }
    // The stored offset is measured at the pile's reference yaw (see
    // `topObjectLeftPx`): convert the previewed centre — in pile
    // coordinates, the pile item's left edge being the pile-coord
    // origin — through the host band's current turn, so the settled
    // paint lands exactly on the previewed box and then rides the band.
    const host = gesture.stackTopBands?.get(seat.baseBookId);
    let x = host
      ? topObjectStoredXPx(left - pile.left + size.width / 2, size.width, host)
      : left - pile.left;
    let landedLeft = left;
    if (host) {
      // A drop released from the depth bar carries the finger's box at
      // the bar, not over the pile: pin beside settled peers inside the
      // surface extent, so choosing "On top" seats the piece on the
      // cover (as the board lane pins beside neighbours) instead of
      // refusing for the finger's x. A surface with no free run still
      // refuses at the service with the numbers.
      const peers = objects
        .filter(
          (object) =>
            object.depth === "top" &&
            object.bookId === seat.baseBookId &&
            object.id !== gesture.object.id,
        )
        .map((object) => ({
          left: object.x,
          right: object.x + sizeOfObject(object).width,
        }));
      x = pinBoardLeftPx(x, x, size.width, peers, {
        minLeft: host.extentLeftPx,
        maxRight: host.extentRightPx,
      });
      landedLeft = pile.left + topObjectLeftPx(x, size.width, host);
    }
    return {
      ok: true,
      depth,
      anchorBookId: seat.baseBookId,
      x: Math.round(x),
      afterBookId: null,
      left: landedLeft,
    };
  }
  const anchor = centreAnchorOf(items, centre);
  if (!anchor) {
    // No book anywhere under the centre (an empty shelf): the board is the
    // only honest seat, exactly as the depth plan withholds front there.
    return commitPlanFor(gesture, "board", strip, objects);
  }
  return {
    ok: true,
    depth,
    anchorBookId: anchor.bookId,
    x: Math.round(left - anchor.left),
    afterBookId: null,
    left,
  };
}

/**
 * How far the painted object landed from the previewed strip-relative left,
 * once the row has re-settled. Leaving or joining the board re-plans the
 * lean margins, which can shift the anchor book's layout offset by a few
 * dozen px after the drop; the stored offset was computed against the
 * pre-commit layout, so the paint would sit drifted from the finger. The
 * commit paths measure the drift once the paint is stable and re-issue the
 * move with the offset corrected, so the object stands where the preview
 * stood — on screen now and after a reload.
 */
export async function landedDriftPx(
  shelfId: number,
  objectId: number,
  expectedLeftStrip: number,
): Promise<number> {
  const frame = () =>
    new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  let last: number | null = null;
  let stable = 0;
  for (let attempt = 0; attempt < 40; attempt += 1) {
    await frame();
    const section = document.querySelector(
      `section[data-shelf-id="${shelfId}"]`,
    );
    const strip =
      section?.querySelector<HTMLElement>(".v4-books") ?? null;
    const element =
      section?.querySelector<HTMLElement>(`[data-object-id="${objectId}"]`) ??
      null;
    if (!strip || !element) continue;
    const rect = element.getBoundingClientRect();
    // A `top` object paints skewed about its base centre: its bbox left
    // is the painted (foreshortened) left, not the layout left the
    // preview committed. Compare centres — the bbox centre x is the
    // painted centre x under any yaw — so the correction re-issues the
    // same centre instead of chasing the foreshortening.
    const landed =
      element.dataset.depth === "top"
        ? rect.left -
          strip.getBoundingClientRect().left +
          rect.width / 2 -
          element.offsetWidth / 2
        : rect.left - strip.getBoundingClientRect().left;
    const drift = Math.round(expectedLeftStrip - landed);
    if (drift === last) {
      stable += 1;
      // Four equal frames: the row's resize-observer settle lands a frame
      // or two after the first paint, and correcting against the
      // intermediate layout would leave a few px of drift behind.
      if (stable >= 4) return drift;
    } else {
      stable = 0;
      last = drift;
    }
  }
  return last ?? 0;
}

/** The gesture facts the preview maths reads. */
export interface ObjectPreviewGesture {
  object: ShelfObject;
  /** The finger-followed box's left edge, strip-relative (layer-relative). */
  left: number;
  /** The finger's strip-relative x (kept for callers that track it). */
  fingerX?: number;
  /** Every object on the shelf (kept for callers that track peers). */
  objects?: readonly ShelfObject[];
  stackTopFaces?: ReadonlyMap<number, number>;
  /** Each pile's host band, for an on-top preview's seat and plane. */
  stackTopBands?: ReadonlyMap<number, PileTopBand>;
}

/**
 * Where the object will land, in the layer's own coordinates. Every depth
 * shows the finger-followed box itself, clamped only to the measured
 * interior — the board included: its seam seat is a datum the stored
 * free `x` offsets from, never a snap the preview jumps to, so a depth
 * flip changes the z-order and the stored seam, never the painted x.
 * Seated on the strip floor (or on the pile's painted top face for
 * `on-top`). Discrete form (lift, lane change, pin): the per-move form
 * paints the same numbers imperatively from the pickup snapshot.
 */
export function previewFor(
  gesture: ObjectPreviewGesture,
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  origin: { left: number; top: number },
): {
  left: number;
  top: number;
  width: number;
  height: number;
  transformCss?: string;
} {
  const size = sizeOfObject(gesture.object);
  const stripRect = strip.getBoundingClientRect();
  const bounds = interiorBoundsOf(strip);
  const screenItems = rowItemsOf(strip);
  const items = withoutBoardSlot(screenItems, gesture.object);
  const left = clampToInteriorPx(gesture.left, size.width, bounds);
  let seat = 0;
  let transformCss: string | undefined;
  if (depth === "top") {
    const seatInfo = topSeatForItems(
      items,
      left + size.width / 2,
      gesture.stackTopFaces,
      gesture.stackTopBands,
    );
    seat = seatInfo?.seat ?? 0;
    const host = seatInfo
      ? gesture.stackTopBands?.get(seatInfo.baseBookId)
      : undefined;
    transformCss = host ? topObjectTransformCss(host) : undefined;
  }
  return {
    left,
    top: stripRect.bottom - origin.top - size.height - seat,
    width: size.width,
    height: size.height,
    transformCss,
  };
}
