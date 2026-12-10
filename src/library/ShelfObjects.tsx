import {
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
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
  clampObjectLeftPx,
} from "./shelfObjectPlan";
import {
  centreAnchorOf,
  commitPlanFor,
  landedDriftPx,
  previewFor,
  rowItemsOf,
} from "./objectPreview";
import { ShelfObjectArt } from "./shelfObjectArt";

export { anchorElement, useAnchorObjects } from "./shelfObjectAnchor";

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
  onChanged: (change: ShelfObjectChange) => void;
  onNotice: (message: string | null) => void;
  /** Offer the committed move or removal to the wall's Undo ledger. */
  onCommitted?: (before: ShelfObject, after: ShelfObject | null) => void;
  /**
   * Reserve (or release) the lean room a board object will spend, so the row
   * makes room while the preview is shown. Called with the object's width when
   * "Board" is chosen, and with 0 when the choice leaves the board or aborts.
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
 *   clamped only to the case interior; the anchor is decided at commit
 *   from that box (the book under its centre), so preview and drop agree;
 * - the object lifts on the press itself, no hold: the fan is there before
 *   the finger settles, and a release with no travel puts the object back on
 *   its own depth without committing anything.
 */
export function useShelfObjectDrag({
  objects,
  editMode = false,
  stackBases = [],
  stackTopFaces,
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
        if (previewLeftStrip !== undefined && depth !== "board") {
          const drift = await landedDriftPx(
            moved.shelfId,
            moved.id,
            previewLeftStrip,
          );
          if (drift !== 0) {
            moved = await platform.moveShelfObject(
              object.id,
              depth,
              anchorBookId,
              x + drift,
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
          fingerX: event.clientX - stripRect.left,
          anchorBookId:
            centreAnchorOf(items, left + size.width / 2)?.bookId ?? null,
          depth: object.depth,
          pinned: false,
          options,
          withheld,
          bar: null,
          origin: { left: 0, top: 0 },
          release: () => {},
          preview: null,
          stackTopFaces,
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
        const releaseTouchMove = () => {
          window.removeEventListener("touchmove", onTouchMove);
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
        const layer = cavity.querySelector<HTMLElement>(".v4-objects");
        const layerRect = layer?.getBoundingClientRect();
        const origin = {
          left: layerRect?.left ?? 0,
          top: layerRect?.top ?? 0,
        };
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
        const lifted: ObjectGesture = {
          ...next,
          origin,
          bar: { left: leftPos, top, width },
          preview: previewFor(next, object.depth, strip, origin),
        };
        gestureRef.current = lifted;
        setGesture(lifted);
        say(withheld);
      },
      onPointerMove: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current) return;
        event.preventDefault();
        if (!current.bar) return;
        const strip = event.currentTarget
          .closest<HTMLElement>(".v4-cavity")
          ?.querySelector<HTMLElement>(".v4-books");
        if (!strip) return;
        const rect = strip.getBoundingClientRect();
        const size = OBJECT_SIZES[current.object.kind];

        // The followed box: finger 1:1 with the grab offset preserved,
        // clamped only to the drawn-case interior. Nothing quantizes it to
        // a book, a seam or a lane mid-drag.
        const left = clampObjectLeftPx(
          event.clientX - rect.left - current.grabOffsetX,
          size.width,
          rect.width,
        );
        const fingerX = event.clientX - rect.left;

        // Depth follows the finger. Over the bar, a lane latches the moment
        // the finger is on it (as the prototype's guide does) — behind and
        // on-top then stay latched while the reader fine-tunes x back on
        // the shelf. Off the bar, board/front follow height: the followed
        // box lifted into the books area stands in front of them (over any
        // book, not just the pickup one); settled back at the floor it
        // stands on the board.
        const lane = document
          .elementFromPoint(event.clientX, event.clientY)
          ?.closest<HTMLElement>(".object-depth-lane");
        const laneDepth = lane?.dataset.depth as ShelfObjectDepth | undefined;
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
          const followTop = event.clientY - rect.top - current.grabOffsetY;
          const dy = followTop - current.pickupTop;
          if (dy < -FRONT_LIFT_PX && current.options.includes("front")) {
            depth = "front";
          } else if (dy > FRONT_LIFT_PX) {
            depth = "board";
          }
        }
        if (depth !== current.depth) {
          // Choosing (or leaving) "Board" changes the row's lean budget; make
          // the row pay it before the preview is measured.
          onBoardReserve?.(reserveWidthFor(current.object, depth));
        }
        const anchorBookId =
          centreAnchorOf(rowItemsOf(strip), left + size.width / 2)?.bookId ??
          null;
        if (
          depth === current.depth &&
          left === current.left &&
          fingerX === current.fingerX &&
          anchorBookId === current.anchorBookId
        ) {
          return;
        }
        const next: ObjectGesture = {
          ...current,
          depth,
          left,
          fingerX,
          anchorBookId,
        };
        gestureRef.current = next;
        setGesture({
          ...next,
          preview: previewFor(next, depth ?? current.object.depth, strip, next.origin),
        });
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
          const strip = event.currentTarget
            .closest<HTMLElement>(".v4-cavity")
            ?.querySelector<HTMLElement>(".v4-books");
          const pinned: ObjectGesture = {
            ...current,
            pinned: true,
            depth: current.object.depth,
            preview: strip
              ? previewFor(current, current.object.depth, strip, current.origin)
              : current.preview,
          };
          gestureRef.current = pinned;
          setGesture(pinned);
          onBoardReserve?.(0);
          return;
        }
        gestureRef.current = null;
        setGesture(null);
        const stripEl = event.currentTarget
          .closest<HTMLElement>(".v4-cavity")
          ?.querySelector<HTMLElement>(".v4-books");
        if (!stripEl) {
          onBoardReserve?.(0);
          return;
        }
        const depth =
          released && current.options.includes(released)
            ? released
            : (current.depth ?? current.object.depth);
        // The drop is decided from the followed box the preview showed —
        // the anchor book under its centre, the seam under the finger —
        // never from a seat frozen at pickup. A board seam whose seat
        // would cross the case edge, or an on-top drop with no pile under
        // it, refuses here with its reason instead of committing a box
        // that paints over the frame.
        const plan = commitPlanFor(
          {
            object: current.object,
            left: current.left,
            fingerX: current.fingerX,
            stackTopFaces: current.stackTopFaces,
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
        // A drop that does not go to the board releases the reserve now; a
        // board drop keeps it until the object list re-settles the row.
        if (plan.depth !== "board") onBoardReserve?.(0);
        void commit(
          current.object,
          plan.depth,
          plan.anchorBookId,
          plan.x,
          plan.afterBookId,
          plan.depth === "board"
            ? undefined
            : clampObjectLeftPx(
                current.left,
                OBJECT_SIZES[current.object.kind].width,
                stripEl.getBoundingClientRect().width,
              ),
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
      const plan = commitPlanFor(
        {
          object: current.object,
          left: current.left,
          fingerX: current.fingerX,
          stackTopFaces: current.stackTopFaces,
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
      if (plan.depth !== "board") onBoardReserve?.(0);
      void commit(
        current.object,
        plan.depth,
        plan.anchorBookId,
        plan.x,
        plan.afterBookId,
        plan.depth === "board"
          ? undefined
          : clampObjectLeftPx(
              current.left,
              OBJECT_SIZES[current.object.kind].width,
              stripEl.getBoundingClientRect().width,
            ),
      );
    },
    [commit, objects, onBoardReserve, say],
  );

  // The landing preview stays inside the case, in the anchored layer's
  // coordinates; the bar is a portal under the case, so the object can never
  // sit on top of the control it is choosing from.
  const preview =
    gesture?.lifted && gesture.preview ? (
      <div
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

/**
 * How much lean room a depth choice must reserve before the drop. Only a move
 * *to* the board adds an object to the row; an object already standing there
 * is counted by its own element.
 */
function reserveWidthFor(
  object: ShelfObject,
  depth: ShelfObjectDepth | null,
): number {
  return depth === "board" && object.depth !== "board"
    ? OBJECT_SIZES[object.kind].width
    : 0;
}

/**
 * One board object as a row item, at the seam it follows. Kept here beside the
 * object view so the shelf's row renderer stays a composition, not a pile of
 * object markup.
 */
export function BoardObjectSlot({
  object,
  bind,
  interactive = true,
  lifted,
  justAdded,
}: {
  object: ShelfObject;
  bind: ShelfObjectDrag["bind"];
  /** False outside Edit mode: the object takes no press at all. */
  interactive?: boolean;
  lifted: boolean;
  justAdded: boolean;
}) {
  return (
    <li
      className="v4-board-object"
      data-testid="shelf-object-slot"
      data-after-book={object.afterBookId ?? undefined}
    >
      <ShelfObjectView
        object={object}
        bind={bind}
        interactive={interactive}
        lifted={lifted}
        justAdded={justAdded}
      />
    </li>
  );
}

/**
 * The box style both the board and the anchored object share.
 */
export function objectBoxStyle(kind: ShelfObject["kind"]): CSSProperties {
  const size = OBJECT_SIZES[kind];
  return { width: size.width, height: size.height };
}

/**
 * One object standing on a shelf.
 *
 * A `board` object is rendered as a row item inside the spines' list, so it
 * spends width the way a spine does. A `behind`/`front` object is placed in the
 * anchored layer from its book's laid-out left edge plus its own offset.
 */
export const ShelfObjectView = memo(function ShelfObjectView({
  object,
  bind,
  interactive = true,
  lifted,
  justAdded = false,
}: {
  object: ShelfObject;
  bind: ShelfObjectDrag["bind"];
  /** False outside Edit: no handlers/role/tab stop, and no pointer events. */
  interactive?: boolean;
  lifted: boolean;
  justAdded?: boolean;
}) {
  const handlers = interactive ? bind(object) : null;
  const size = OBJECT_SIZES[object.kind];
  return (
    <div
      className={`shelf-object ${object.depth}${lifted ? " is-lifted" : ""}${
        justAdded ? " is-just-added" : ""
      }${interactive ? "" : " is-inert"}`}
      data-testid="shelf-object"
      data-object-id={object.id}
      data-object-kind={object.kind}
      data-depth={object.depth}
      data-anchor-book={object.bookId ?? undefined}
      data-object-x={object.x}
      data-inert={interactive ? undefined : "true"}
      title={`${object.kind} · ${DEPTH_LABELS[object.depth]}`}
      aria-label={
        interactive
          ? `${object.kind}, ${DEPTH_LABELS[object.depth]}. Press to move it.`
          : `${object.kind}, ${DEPTH_LABELS[object.depth]}`
      }
      role={interactive ? "button" : undefined}
      tabIndex={interactive ? 0 : undefined}
      style={
        {
          ...objectBoxStyle(object.kind),
          left: object.depth === "board" ? undefined : `${object.x}px`,
          "--object-w": `${size.width}px`,
        } as CSSProperties
      }
      {...(handlers ?? {})}
    >
      {object.kind === "candle" ? (
        // The glow never takes pointer events: a wash that extends the hit
        // target invisibly is the prototype's documented trap.
        <span className="object-glow" aria-hidden="true" />
      ) : null}
      <ShelfObjectArt
        kind={object.kind}
        printVariant={object.printVariant}
        picture={object}
      />
    </div>
  );
});
