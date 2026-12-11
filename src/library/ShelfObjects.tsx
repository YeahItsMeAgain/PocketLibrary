import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";

import {
  isApiError,
  platform,
  type ShelfObject,
  type ShelfObjectDepth,
} from "../platform";

/** A committed object move or removal, so the wall can fold it into its list. */
export interface ShelfObjectChange {
  object: ShelfObject | null;
  removedId?: number;
}

import { createPortal } from "react-dom";

import {
  DEPTH_LABELS,
  DEPTH_LANE_LABELS,
  DEPTH_SUBTITLES,
  OBJECT_SIZES,
} from "./shelfObjectPlan";
import {
  boardSeatForItems,
  centreAnchorOf,
  clampBoardLeftForCandidate,
  commitPlanFor,
  followedLeftPx,
  landedDriftPx,
  previewFor,
  reserveWidthFor,
  rowItemsOf,
  snapshotOf,
  topSeatForItems,
  type DragSnapshot,
} from "./objectPreview";
import { ShelfObjectArt } from "./shelfObjectArt";
import type { PileTopBand } from "./stackPose";

export { anchorElement, clampBoardObjectPaint, useAnchorObjects } from "./shelfObjectAnchor";
export {
  BoardObjectSlot,
  ShelfObjectView,
  objectBoxStyle,
} from "./ShelfObjectView";

/** How far a finger may move before it counts as travel, not a still release. */
const MOVE_SLOP_PX = 8;

/** How far the followed box must travel vertically from its pickup seat
 * to change the board/front lane: up into the books is front, down back
 * to the board. */
const FRONT_LIFT_PX = 24;

interface ObjectGesture {
  object: ShelfObject;
  startX: number;
  startY: number;
  lifted: boolean;
  /**
   * The grab offset frozen at pickup: finger minus the object's painted
   * top-left, so the preview follows the finger 1:1 with the offset
   * preserved (the free prototype's carry) instead of leaping to centre
   * on the finger or snapping seat to seat.
   */
  grabOffsetX: number;
  grabOffsetY: number;
  /** The followed box's strip-relative top at pickup: the Y-rule's datum. */
  pickupTop: number;
  /** The finger-followed box's left edge, strip-relative, interior-clamped. */
  left: number;
  /** Raw finger-followed left before board pinning (`seamLeft` is its alias datum for the seam). */
  freeLeft: number;
  seamLeft: number;
  /** Board seam retained while pinning (`undefined` until first board move; kept across front excursions). */
  boardSeamAfterBookId?: number | null;
  pickupLeft: number;
  /** The finger's strip-relative x at the last report (the board seam's book). */
  fingerX: number;
  /** The book under the followed box's centre right now (the bar's readout). */
  anchorBookId: number | null;
  /**
   * The depth lane under the finger, latched like the prototype's bar.
   * Behind/on-top latch stickily; board/front follow the finger's height:
   * lifted into the books area is front, back at the floor is board.
   */
  depth: ShelfObjectDepth | null;
  /** A tap with no travel keeps the bar open as a selection: the reader can
   * then tap a lane or Take off instead of dragging to it. */
  pinned: boolean;
  /** The depths the shelf can honour, in the bar's lane order. */
  options: ShelfObjectDepth[];
  /** Why an option is withheld; said in the bar while it is open. */
  withheld: string | null;
  /** The depth bar's fixed box, in viewport coordinates. */
  bar: { left: number; top: number; width: number } | null;
  /** The layer's client origin, so a client-coordinate box lands on screen. */
  origin: { left: number; top: number };
  /** Drops the gesture's window-level listeners. */
  release: () => void;
  /** Where the object will land, in the layer's own coordinates. */
  preview: { left: number; top: number; width: number; height: number } | null;
  /** Each pile's painted top face, for a `top` object's seat. */
  stackTopFaces?: ReadonlyMap<number, number>;
  /** Each pile's host band, for an on-top drop's stored offset. */
  stackTopBands?: ReadonlyMap<number, PileTopBand>;
  /**
   * The pickup snapshot every pointermove reads instead of the DOM: the
   * strip rect, the measured case interior and the row items in their
   * post-commit layout. Re-measured only when the lane (and its lean
   * reserve) changes.
   */
  snapshot: DragSnapshot;
  /** The books strip, for the discrete re-snapshot and commit reads. */
  stripEl: HTMLElement;
  /** Every object on this shelf at pickup, for the board seat's neighbours. */
  objects: ShelfObject[];
}


interface UseShelfObjectDragArgs {
  objects: ShelfObject[];
  /** Objects move only in Edit mode; leaving it dismisses any pinned bar. */
  editMode?: boolean;
  /**
   * The base book ids of this shelf's piles. `on-top` is offered only for a
   * pile's base: a lone book has no painted top face to rest on.
   */
  stackBases?: readonly number[];
  /**
   * Each pile's painted top face, keyed by base book id, from `pileTopFaceOf`.
   * This is the seat for an `on-top` object, and the same number the pile
   * renders into `data-stack-top-face`; computing it here means the preview
   * and the committed seat agree without waiting for a DOM read.
   */
  stackTopFaces?: ReadonlyMap<number, number>;
  /** Each pile's host band, for an on-top drop's stored offset. */
  stackTopBands?: ReadonlyMap<number, PileTopBand>;
  onChanged: (change: ShelfObjectChange) => void;
  onNotice: (message: string | null) => void;
  /** Offer the committed move or removal to the wall's Undo ledger. */
  onCommitted?: (before: ShelfObject, after: ShelfObject | null) => void;
  /**
   * Simulate the lean room a lane change will spend or give back, so the row
   * the preview measures is the row the drop paints into. Called with the
   * object's width plus its seam when "Board" is chosen from an anchored
   * depth, with the negative of that when a board piece leaves for an
   * anchored depth, and with 0 when a gesture aborts. A successful commit
   * needs no release call: the shelf's own settle re-plans from the DOM.
   */
  onBoardReserve?: (widthPx: number) => void;
  /**
   * Open the Edit picture page for a `photo` object. Offered from the depth
   * bar, where a tap already selects the object; the drag itself is untouched.
   */
  onEditPicture?: (object: ShelfObject) => void;
}

export interface ShelfObjectDrag {
  /** Pointer handlers for one object's element. */
  bind: (object: ShelfObject) => {
    onPointerDown: (event: ReactPointerEvent<HTMLElement>) => void;
    onPointerMove: (event: ReactPointerEvent<HTMLElement>) => void;
    onPointerUp: (event: ReactPointerEvent<HTMLElement>) => void;
    onPointerCancel: (event: ReactPointerEvent<HTMLElement>) => void;
  };
  /** The lifted object's id, so the source can fade. */
  liftedId: number | null;
  /** A tap pinned the depth bar: it owns the dock until dismissed. */
  pinned: boolean;
  /** The depth bar while an object is lifted; the portal it draws into. */
  control: ReactNode;
  /** The landing preview, drawn inside the case's own layer. */
  preview: ReactNode;
  /** The honest refusal or explanation for the shelf's notice line. */
  notice: string | null;
}

/**
 * The depth control that moves one shelf object.
 *
 * The prototype's control sat in a strip above the case: 127–147 px from the
 * finger, 76×24 px, overlapped the books it described, and offered a
 * struck-through "On top" the reader could still travel to and tap for no
 * effect. This hook fixes those defects rather than copying them:
 *
 * - the fan's boxes are 44×44 and are placed within reach of the grab point
 *   (`planDepthFan`), beside the anchor and never over it;
 * - only depths the shelf can honestly honour are drawn, so no dead option
 *   is shown; a withheld option's reason is said once, inline;
 * - the preview follows the finger 1:1 with its grab offset preserved,
 *   clamped only to the measured case interior, painted by a direct
 *   transform from a pickup snapshot (no per-move React render, no
 *   per-move layout reads — the book ghost's motion model, and
 *   free.html's ghost); the anchor is decided at commit from that box
 *   (the book under its centre), so preview and drop agree at every
 *   depth — a board drop stores that seam plus the free offset from its
 *   seat to the previewed box, so flipping lanes never moves the box;
 * - the object lifts on the press itself, no hold: the fan is there before
 *   the finger settles, and a release with no travel puts the object back on
 *   its own depth without committing anything.
 */
export function useShelfObjectDrag({
  objects,
  editMode = false,
  stackBases = [],
  stackTopFaces,
  stackTopBands,
  onChanged,
  onNotice,
  onCommitted,
  onBoardReserve,
  onEditPicture,
}: UseShelfObjectDragArgs): ShelfObjectDrag {
  const gestureRef = useRef<ObjectGesture | null>(null);
  const [gesture, setGesture] = useState<ObjectGesture | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const busyRef = useRef(false);
  // The preview's DOM node and the box it was last rendered at: pointermove
  // paints position by direct transform against this base, so a move costs
  // one style write and no render. React state changes only when the lane
  // or the anchor book changes (the bar's readouts), never for position.
  const previewRef = useRef<HTMLDivElement | null>(null);
  const previewBaseRef = useRef({ left: 0, top: 0 });

  const say = useCallback(
    (message: string | null) => {
      setNotice(message);
      onNotice(message);
    },
    [onNotice],
  );

  const commit = useCallback(
    async (
      object: ShelfObject,
      depth: ShelfObjectDepth,
      anchorBookId: number | null,
      x: number,
      afterBookId: number | null = null,
      previewLeftStrip?: number,
    ) => {
      if (
        depth === object.depth &&
        anchorBookId === object.bookId &&
        x === object.x &&
        afterBookId === (object.afterBookId ?? null)
      ) {
        // Putting it back exactly where it stood is a legal no-op. Any
        // explanation shown at pickup (e.g. why `on-top` was withheld) has now
        // been answered by the reader's own choice, so clear it.
        say(null);
        return;
      }
      busyRef.current = true;
      try {
        let moved = await platform.moveShelfObject(
          object.id,
          depth,
          anchorBookId,
          x,
          afterBookId,
        );
        onChanged({ object: moved });
        // The row re-settles its lean margins around the change, which can
        // shift the anchor book under the freshly painted object. If the
        // landed box drifted from the previewed one, re-issue the move
        // with the offset corrected — still one Undo entry, from the
        // object as picked up to the object as landed.
        if (previewLeftStrip !== undefined) {
          // Two passes: a correction's re-settle can shift the anchor again.
          for (let pass = 0; pass < 2; pass += 1) {
            const drift = await landedDriftPx(
              moved.shelfId,
              moved.id,
              previewLeftStrip,
            );
            if (drift === 0) break;
            x += drift;
            moved = await platform.moveShelfObject(
              object.id,
              depth,
              anchorBookId,
              x,
              afterBookId,
            );
            onChanged({ object: moved });
          }
        }
        onCommitted?.(object, moved);
        say(null);
      } catch (error) {
        // The row was squeezed for a board drop that did not land; give the
        // leans their room back.
        onBoardReserve?.(0);
        say(
          isApiError(error)
            ? error.message
            : "That object could not be moved. It is unchanged.",
        );
        onChanged({ object });
      } finally {
        busyRef.current = false;
      }
    },
    [onBoardReserve, onChanged, onCommitted, say],
  );

  const takeOff = useCallback(
    async (object: ShelfObject) => {
      busyRef.current = true;
      gestureRef.current?.release();
      gestureRef.current = null;
      setGesture(null);
      onBoardReserve?.(0);
      try {
        await platform.removeShelfObject(object.id);
        onChanged({ object: null, removedId: object.id });
        onCommitted?.(object, null);
        say(null);
      } catch (error) {
        say(
          isApiError(error)
            ? error.message
            : "That object could not be taken off the shelf.",
        );
      } finally {
        busyRef.current = false;
      }
    },
    [onBoardReserve, onChanged, onCommitted, say],
  );

  const bind = useCallback(
    (object: ShelfObject) => ({
      onPointerDown: (event: ReactPointerEvent<HTMLElement>) => {
        if (busyRef.current) return;
        if (event.pointerType === "mouse" && event.button !== 0) return;
        const source = event.currentTarget;
        const cavity = source.closest<HTMLElement>(".v4-cavity");
        const strip = cavity?.querySelector<HTMLElement>(".v4-books");
        if (!cavity || !strip) return;
        const stripRect = strip.getBoundingClientRect();
        const sourceRect = source.getBoundingClientRect();

        // The grab offset is decided here, once, at the grab point. The
        // preview then follows the finger with that offset preserved, as
        // in the free prototype: no centre-snap at pickup, no seam steps
        // mid-drag. Anchors are decided at commit from the followed box.
        const grabOffsetX = event.clientX - sourceRect.left;
        const grabOffsetY = event.clientY - sourceRect.top;
        const left = sourceRect.left - stripRect.left;
        const items = rowItemsOf(strip);
        const size = OBJECT_SIZES[object.kind];
        // The move snapshot: measured once here (strip rect, measured case
        // interior, post-commit row items). Pointermove reads only this.
        const layer = cavity.querySelector<HTMLElement>(".v4-objects");
        const layerRect = layer?.getBoundingClientRect();
        const origin = {
          left: layerRect?.left ?? 0,
          top: layerRect?.top ?? 0,
        };
        const snapshot = snapshotOf(strip, origin, object);
        const shelfObjects = objects.filter(
          (entry) => entry.shelfId === object.shelfId,
        );

        // The lanes this shelf can honestly honour. Behind/front need a book
        // somewhere under the coming drop; the board is always offered and
        // refuses at commit (with its numbers) only when the row truly has
        // no room; on-top needs a pile on this shelf.
        const options: ShelfObjectDepth[] = [];
        let withheld: string | null = null;
        if (items.length > 0) options.push("behind");
        else withheld = "Behind and in front need a book to stand against.";
        options.push("board");
        if (items.length > 0) options.push("front");
        if (stackBases.length > 0) options.push("top");
        else if (!withheld) {
          withheld = "On top needs a stack: lay two books flat first.";
        }

        const next: ObjectGesture = {
          object,
          startX: event.clientX,
          startY: event.clientY,
          lifted: true,
          grabOffsetX,
          grabOffsetY,
          pickupTop: sourceRect.top - stripRect.top,
          left,
          freeLeft: left,
          seamLeft: left,
          boardSeamAfterBookId:
            object.depth === "board" ? (object.afterBookId ?? null) : undefined,
          pickupLeft: left,
          fingerX: event.clientX - stripRect.left,
          anchorBookId:
            centreAnchorOf(snapshot.items, left + size.width / 2)?.bookId ??
            null,
          depth: object.depth,
          pinned: false,
          options,
          withheld,
          bar: null,
          origin,
          release: () => {},
          preview: null,
          stackTopFaces,
          stackTopBands,
          snapshot,
          stripEl: strip,
          objects: shelfObjects,
        };
        gestureRef.current = next;

        // Keep the gesture's events on this element after the finger leaves
        // it for the control, and cancel the page scroll a downward move
        // would otherwise start once the object is lifted (touch-action is
        // fixed for the gesture when the finger lands, as on a spine).
        try {
          source.setPointerCapture?.(event.pointerId);
        } catch {
          // Capture is an enhancement; window listeners still see the events.
        }
        const onTouchMove = (nextEvent: TouchEvent) => {
          if (gestureRef.current?.lifted && nextEvent.cancelable) {
            nextEvent.preventDefault();
          }
        };
        window.addEventListener("touchmove", onTouchMove, { passive: false });
        document.documentElement.classList.add("is-object-dragging");
        const releaseTouchMove = () => {
          window.removeEventListener("touchmove", onTouchMove);
          document.documentElement.classList.remove("is-object-dragging");
        };
        next.release = releaseTouchMove;

        if (options.length === 0) {
          releaseTouchMove();
          // Nothing can be honoured, so no control appears at all.
          gestureRef.current = null;
          setGesture(null);
          say(withheld ?? "There is nowhere to stand this object.");
          return;
        }

        // Lift now: the control waits for no hold. The 380 ms wait was the
        // "laggy" complaint — a finger that did nothing before anything
        // happened. The bar is outside the case, where the object can never
        // cover it; a release with no travel puts the object back on its own
        // depth.
        // free.html's "Send it…" bar sits under the case: fixed, centred, and
        // clamped into the viewport. ~132 px is enough for the head, one row
        // of lanes and a one-line note; the browser may push it up further.
        const caseElement = cavity.closest<HTMLElement>(".v4-case") ?? cavity;
        const caseRect = caseElement.getBoundingClientRect();
        const width = Math.min(360, window.innerWidth - 24);
        const leftPos = Math.max(8, (window.innerWidth - width) / 2);
        const top = Math.max(
          8,
          Math.min(caseRect.bottom + 10, window.innerHeight - 132),
        );
        const liftedPreview = previewFor(next, object.depth, strip, origin);
        // The preview box is FROZEN at this base for the whole gesture:
        // position between renders is the direct transform against it,
        // so no concurrent render can re-base the box under a live
        // transform and spike it. The base is the object's own painted
        // box at pickup (its stored pose as painted, legacy poses
        // included), so the lift itself never re-seats it.
        const lifted: ObjectGesture = {
          ...next,
          origin,
          bar: { left: leftPos, top, width },
          preview: liftedPreview,
        };
        previewBaseRef.current = {
          left: liftedPreview.left,
          top: liftedPreview.top,
        };
        gestureRef.current = lifted;
        setGesture(lifted);
        say(withheld);
      },
      onPointerMove: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current?.bar) return;
        event.preventDefault();
        const size = OBJECT_SIZES[current.object.kind];
        // Everything below reads the pickup snapshot, never the DOM: the
        // strip rect, the measured interior and the row items were all
        // measured at the grab. Position is painted by direct transform
        // (the book ghost's and free.html's motion model) — one style
        // write per move, no React render, no forced reflow.
        const snap =
          current.snapshot.scrollY === window.scrollY
            ? current.snapshot
            : snapshotOf(current.stripEl, current.origin, current.object);
        const fingerX = event.clientX - snap.stripLeft;
        const freeLeft = followedLeftPx(
          snap,
          event.clientX,
          current.grabOffsetX,
          size.width,
        );

        // Depth follows the finger. Over the bar, a lane latches the moment
        // the finger is on it (as the prototype's guide does) — behind and
        // on-top then stay latched while the reader fine-tunes x back on
        // the shelf. Off the bar, board/front follow height: the followed
        // box lifted into the books area stands in front of them (over any
        // book, not just the pickup one); settled back at the floor it
        // stands on the board. The lane hit-test runs only inside the
        // bar's cached band, never on ordinary shelf moves.
        let laneDepth: ShelfObjectDepth | undefined;
        const bar = current.bar;
        if (
          event.clientY >= bar.top - 8 &&
          event.clientX >= bar.left - 8 &&
          event.clientX <= bar.left + bar.width + 8
        ) {
          const lane = document
            .elementFromPoint(event.clientX, event.clientY)
            ?.closest<HTMLElement>(".object-depth-lane");
          laneDepth = lane?.dataset.depth as ShelfObjectDepth | undefined;
        }
        let depth = current.depth;
        if (
          laneDepth &&
          laneDepth !== depth &&
          current.options.includes(laneDepth)
        ) {
          depth = laneDepth;
        } else if (!laneDepth && (depth === "board" || depth === "front")) {
          // Height is judged against the pickup seat, not the floor: a
          // front object carried sideways at its own height stays front,
          // a board object dragged up into the books stands in front, and
          // either dragged down past its seat stands on the board.
          const followTop =
            event.clientY - snap.stripTop - current.grabOffsetY;
          const dy = followTop - current.pickupTop;
          if (dy < -FRONT_LIFT_PX && current.options.includes("front")) {
            depth = "front";
          } else if (dy > FRONT_LIFT_PX) {
            depth = "board";
          }
        }
        // A lane change re-plans the leans (the signed reserve) and with
        // them the snapshot; this discrete re-measure is the only layout
        // read a drag ever makes after pickup.
        let activeSnap = snap;
        if (depth !== current.depth) {
          onBoardReserve?.(reserveWidthFor(current.object, depth));
          activeSnap = snapshotOf(
            current.stripEl,
            current.origin,
            current.object,
          );
        }
        // Pose to paint: front/behind/top follow the finger freely
        // (interior-clamped). On the board the box also pins beside its
        // neighbours (post-commit layout) and reversing brings it
        // straight back to the finger box, so the release lands on the
        // preview. A lane flip is the one step that may outrun the
        // finger: leaving the board rejoins the finger box; joining it
        // over a book exits to the nearest feasible edge.
        const seamAfterForLeft = (candidateLeft: number) =>
          boardSeatForItems(
            activeSnap.items,
            current.objects,
            current.object.kind,
            centreAnchorOf(activeSnap.items, candidateLeft + size.width / 2)
              ?.bookId ?? null,
            activeSnap.bounds,
            current.object.id,
          ).afterBookId;
        let displayLeft = freeLeft;
        let boardSeamAfterBookId = current.boardSeamAfterBookId;
        if (depth === "board") {
          const clamped = clampBoardLeftForCandidate({
            desired: freeLeft,
            prev: current.left,
            kind: current.object.kind,
            items: activeSnap.items,
            objects: current.objects,
            moving: current.object,
            bounds: activeSnap.bounds,
            seamForLeft: seamAfterForLeft,
            retainedSeamAfterBookId: current.boardSeamAfterBookId,
          });
          displayLeft = clamped.left;
          boardSeamAfterBookId = clamped.seamAfterBookId;
        }
        const nextFreeLeft = freeLeft;
        const centre = displayLeft + size.width / 2;
        const anchorBookId =
          centreAnchorOf(activeSnap.items, centre)?.bookId ?? null;
        const floorTop =
          activeSnap.stripBottom - activeSnap.origin.top - size.height;
        let desiredTop = floorTop;
        if (depth === "top") {
          desiredTop -=
            topSeatForItems(activeSnap.items, centre, current.stackTopFaces)
              ?.seat ?? 0;
        }
        const previewEl = previewRef.current;
        if (previewEl) {
          previewEl.style.transform =
            `translate3d(${displayLeft - previewBaseRef.current.left}px, ` +
            `${desiredTop - previewBaseRef.current.top}px, 0)`;
        }
        const next: ObjectGesture = {
          ...current,
          depth,
          left: displayLeft,
          freeLeft: nextFreeLeft,
          seamLeft: nextFreeLeft,
          boardSeamAfterBookId,
          fingerX,
          anchorBookId,
          snapshot: activeSnap,
        };
        gestureRef.current = next;
        // React hears about a move only when a readout changes (the lane
        // or the anchor book): the bar's label follows the finger, but
        // position itself never re-renders — and the preview box it
        // renders is the frozen lift base, untouched by the transform.
        if (
          depth !== current.depth ||
          anchorBookId !== current.anchorBookId
        ) {
          setGesture(next);
        }
      },
      onPointerUp: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current) return;
        event.preventDefault();
        current.release();
        // A release over the bar's Take off takes the object off; a release
        // over a lane chooses that lane even if no move event landed on it.
        const dropElement = document.elementFromPoint(
          event.clientX,
          event.clientY,
        );
        if (dropElement?.closest("[data-takeoff]")) {
          gestureRef.current = null;
          setGesture(null);
          onBoardReserve?.(0);
          void takeOff(current.object);
          return;
        }
        const lane = dropElement?.closest<HTMLElement>(".object-depth-lane");
        const released = lane?.dataset.depth as ShelfObjectDepth | undefined;
        const travelled =
          Math.abs(event.clientX - current.startX) > MOVE_SLOP_PX ||
          Math.abs(event.clientY - current.startY) > MOVE_SLOP_PX;
        if (!travelled) {
          // A tap selects: keep the bar and the object's preview on screen so
          // the reader can tap a lane or Take off with the next finger. This
          // is what makes a behind object removable without a drag.
          // A tap with no travel: the preview stays on the frozen base at
          // the object's own box (its transform is already ~zero), and
          // the lane choice is made by the next tap, not by a seat jump.
          const pinned: ObjectGesture = {
            ...current,
            pinned: true,
            depth: current.object.depth,
          };
          gestureRef.current = pinned;
          setGesture(pinned);
          onBoardReserve?.(0);
          return;
        }
        gestureRef.current = null;
        setGesture(null);
        const stripEl = current.stripEl;
        const depth =
          released && current.options.includes(released)
            ? released
            : (current.depth ?? current.object.depth);
        // Simulate the final lane's lean plan BEFORE measuring the drop
        // (a flick straight onto a lane never latched it on a move). The
        // plan then measures the layout the commit will paint into, so
        // the landed box is the previewed box on the first paint.
        if (depth !== current.depth) {
          onBoardReserve?.(reserveWidthFor(current.object, depth));
        }
        // The drop is decided from the followed box the preview showed —
        // the anchor book (or board seam) under its centre — never from a
        // seat frozen at pickup. An on-top drop with no pile under it
        // refuses here with its reason instead of committing a box that
        // paints over the frame; the board's room refusal is the core's,
        // with its numbers.
        const plan = commitPlanFor(
          {
            object: current.object,
            left: current.left,
            fingerX: current.fingerX,
            freeLeft: current.seamLeft,
            boardSeamAfterBookId: current.boardSeamAfterBookId,
            stackTopFaces: current.stackTopFaces,
            stackTopBands: current.stackTopBands,
          },
          depth,
          stripEl,
          objects,
        );
        if (!plan.ok) {
          onBoardReserve?.(0);
          say(plan.message);
          return;
        }
        // No reserve release on success: the commit render's lean settle
        // re-plans from the new DOM spend, which the simulation already
        // matches — releasing here would jump the neighbours twice.
        void commit(
          current.object,
          plan.depth,
          plan.anchorBookId,
          plan.x,
          plan.afterBookId,
          plan.left,
        );
      },
      onPointerCancel: () => {
        const current = gestureRef.current;
        if (!current) return;
        current.release();
        gestureRef.current = null;
        setGesture(null);
        onBoardReserve?.(0);
      },
    }),
    [
      commit,
      objects,
      onBoardReserve,
      say,
      stackBases,
      stackTopFaces,
      stackTopBands,
      takeOff,
    ],
  );

  // Leaving Edit mode dismisses any object gesture: outside Edit, objects
  // are inert scenery and no depth bar may outlive the mode that opened it.
  useEffect(() => {
    if (editMode) return;
    const current = gestureRef.current;
    if (!current) return;
    current.release();
    gestureRef.current = null;
    setGesture(null);
    onBoardReserve?.(0);
  }, [editMode, onBoardReserve]);

  // A pinned selection is dismissed by a press anywhere outside its bar.
  // Pressing another object or a book is outside, and starts its own gesture.
  useEffect(() => {
    if (!gesture?.pinned) return;
    const outside = (event: PointerEvent) => {
      if ((event.target as Element | null)?.closest(".object-depth-bar")) {
        return;
      }
      gestureRef.current?.release();
      gestureRef.current = null;
      setGesture(null);
      onBoardReserve?.(0);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [gesture, onBoardReserve]);

  // A gesture must not outlive a lost pointer.
  useEffect(() => {
    const cancel = () => {
      const current = gestureRef.current;
      if (!current) return;
      current.release();
      gestureRef.current = null;
      setGesture(null);
      onBoardReserve?.(0);
    };
    window.addEventListener("pointercancel", cancel);
    return () => {
      window.removeEventListener("pointercancel", cancel);
      cancel();
    };
  }, [onBoardReserve]);

  const pick = useCallback(
    (depth: ShelfObjectDepth) => {
      const current = gestureRef.current;
      if (!current || !current.lifted) return;
      current.release();
      gestureRef.current = null;
      setGesture(null);
      const stripEl = document.querySelector<HTMLElement>(
        `section[data-shelf-id="${current.object.shelfId}"] .v4-books`,
      );
      if (!stripEl) {
        onBoardReserve?.(0);
        return;
      }
      // Simulate the tapped lane's lean plan before measuring, exactly as
      // the pointer-up drop does; a pinned tap never latched it on a move.
      if (depth !== current.depth) {
        onBoardReserve?.(reserveWidthFor(current.object, depth));
      }
      // A tap with no travel re-derives its seam from the painted
      // centre; a travelled gesture commits its retained seam.
      const travelled =
        current.left !== current.pickupLeft ||
        current.seamLeft !== current.pickupLeft;
      const plan = commitPlanFor(
        {
          object: current.object,
          left: current.left,
          fingerX: current.fingerX,
          freeLeft: current.seamLeft,
          boardSeamAfterBookId: travelled
            ? current.boardSeamAfterBookId
            : undefined,
          stackTopFaces: current.stackTopFaces,
          stackTopBands: current.stackTopBands,
        },
        depth,
        stripEl,
        objects,
      );
      if (!plan.ok) {
        onBoardReserve?.(0);
        say(plan.message);
        return;
      }
      void commit(
        current.object,
        plan.depth,
        plan.anchorBookId,
        plan.x,
        plan.afterBookId,
        plan.left,
      );
    },
    [commit, objects, onBoardReserve, say],
  );

  // The landing preview stays inside the case, in the anchored layer's
  // coordinates; the bar is a portal under the case, so the object can never
  // sit on top of the control it is choosing from. Its box is the frozen
  // lift base and its style carries NO transform: React renders during a
  // drag (lane/anchor readouts, wall updates) therefore cannot move it —
  // position is only ever the direct transform pointermove paints
  // against that base.
  const preview =
    gesture?.lifted && gesture.preview ? (
      <div
        ref={previewRef}
        className={`object-preview ${gesture.depth ?? ""}`}
        data-testid="object-preview"
        data-depth={gesture.depth ?? undefined}
        aria-hidden="true"
        style={{
          left: gesture.preview.left,
          top: gesture.preview.top,
          width: gesture.preview.width,
          height: gesture.preview.height,
        }}
      >
        <ShelfObjectArt
          kind={gesture.object.kind}
          printVariant={gesture.object.printVariant}
          picture={gesture.object}
        />
      </div>
    ) : null;

  const control =
    gesture?.lifted && gesture.bar
      ? createPortal(
          <div
            className="object-depth-bar"
            data-testid="object-depth-control"
            data-anchor-book={gesture.anchorBookId ?? undefined}
            role="group"
            aria-label="Where does it go?"
            style={{
              left: gesture.bar.left,
              top: gesture.bar.top,
              width: gesture.bar.width,
            }}
          >
            <div className="object-depth-head">
              <span className="object-depth-label">Send it…</span>
              <span className="object-depth-selected">
                {gesture.object.kind} ·{" "}
                {DEPTH_LABELS[gesture.depth ?? gesture.object.depth].toLowerCase()}
              </span>
              <button
                type="button"
                className="object-depth-close"
                data-testid="object-depth-close"
                aria-label="Stop editing this object"
                onClick={() => {
                  gestureRef.current?.release();
                  gestureRef.current = null;
                  setGesture(null);
                  onBoardReserve?.(0);
                }}
              >
                ×
              </button>
            </div>
            <div className="object-depth-lanes">
              {gesture.options.map((depth) => (
                <button
                  key={depth}
                  type="button"
                  className={`object-depth-lane${
                    gesture.depth === depth ? " is-chosen" : ""
                  }`}
                  data-testid={`object-depth-${depth}`}
                  data-depth={depth}
                  aria-label={DEPTH_LABELS[depth]}
                  aria-pressed={gesture.depth === depth}
                  // The bar is hit-tested from the finger during a drag; a tap
                  // or a key press commits the lane. Preventing the pointerdown
                  // keeps the lane from becoming a second gesture.
                  onPointerDown={(event) => event.preventDefault()}
                  onClick={() => pick(depth)}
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
                data-testid="object-depth-remove"
                data-takeoff
                aria-label="Take it off the shelf"
                onPointerDown={(event) => event.preventDefault()}
                onClick={() => void takeOff(gesture.object)}
              >
                <span className="object-depth-name">Take off</span>
                <span className="object-depth-sub">remove from shelf</span>
              </button>
            </div>
            {gesture.object.kind === "photo" && onEditPicture ? (
              <button
                type="button"
                className="object-edit-picture-btn"
                data-testid="object-edit-picture"
                aria-label="Edit this picture"
                onPointerDown={(event) => event.preventDefault()}
                onClick={() => {
                  const object = gesture.object;
                  gestureRef.current?.release();
                  gestureRef.current = null;
                  setGesture(null);
                  onBoardReserve?.(0);
                  onEditPicture(object);
                }}
              >
                ✎ Edit picture
              </button>
            ) : null}
            {gesture.withheld ? (
              <p className="object-depth-note">{gesture.withheld}</p>
            ) : null}
          </div>,
          document.body,
        )
      : null;

  return {
    bind,
    liftedId: gesture?.lifted ? gesture.object.id : null,
    pinned: gesture?.pinned ?? false,
    control,
    preview,
    notice,
  };
}
