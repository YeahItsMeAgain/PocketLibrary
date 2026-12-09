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
  type ShelfObjectKind,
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
  anchorAtX,
  depthPlan,
  objectXAtPoint,
} from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";
import { anchorElement } from "./shelfObjectAnchor";
import { ShelfObjectArt } from "./shelfObjectArt";

export { anchorElement, useAnchorObjects } from "./shelfObjectAnchor";

/** How far a finger may move before it counts as travel, not a still release. */
const MOVE_SLOP_PX = 8;

interface ObjectGesture {
  object: ShelfObject;
  startX: number;
  startY: number;
  lifted: boolean;
  /**
   * The book the object describes, fixed at pickup for an anchored depth:
   * sideways travel then changes only `x`, clamped to the strip, even past
   * the anchor's own width onto its neighbours (the free prototype's
   * absolute-x carry). A `board` choice has no `x`, so its seam is the one
   * anchor still re-decided under the finger; `top` never carries at all.
   */
  anchorBookId: number | null;
  /** The offset the drop will commit, from the same row point as the anchor. */
  x: number;
  /** The depth lane under the finger, latched like the prototype's bar. */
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
  /** The shelf's width budget, from the shelf row. */
  roomPx: number;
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
 * - `depthPlan` offers only the depths the shelf can honestly honour, so no
 *   dead option is drawn; a withheld option's reason is said once, inline;
 * - the anchor and the horizontal offset are frozen at pickup, so a trip to
 *   the control cannot re-decide where the object lands;
 * - the object lifts on the press itself, no hold: the fan is there before
 *   the finger settles, and a release with no travel puts the object back on
 *   its own depth without committing anything.
 */
export function useShelfObjectDrag({
  objects,
  editMode = false,
  roomPx,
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
        const moved = await platform.moveShelfObject(
          object.id,
          depth,
          anchorBookId,
          x,
          afterBookId,
        );
        onChanged({ object: moved });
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

        // The anchor and the offset are decided here, once, at the grab
        // point. The prototype re-decided the offset at the far end of the
        // trip, which is why its preview and its drop disagreed.
        let anchorBookId: number | null = null;
        let x = object.x;
        if (object.depth === "board" || object.bookId === null) {
          // A pile is a candidate anchor too: it is addressed by its base book
          // and is the only anchor an `on-top` object can have.
          const rowItems = Array.from(
            strip.querySelectorAll<HTMLElement>(
              ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
            ),
          );
          anchorBookId = anchorAtX(
            rowItems.map((item) => ({
              bookId: Number(item.dataset.bookId),
              left: item.offsetLeft,
              right: item.offsetLeft + item.offsetWidth,
            })),
            event.clientX - stripRect.left,
          );
        } else {
          anchorBookId = object.bookId;
        }
        if (anchorBookId !== null) {
          const spine = strip.querySelector<HTMLElement>(
            `:scope > .spine[data-book-id="${anchorBookId}"]`,
          );
          if (spine) {
            x = objectXAtPoint(
              event.clientX,
              OBJECT_SIZES[object.kind].width,
              spine.offsetLeft + stripRect.left,
              stripRect.width,
            );
          }
        }

        const plan = depthPlan({
          objects,
          moving: object,
          anchorBookId,
          roomPx,
          stackBases,
          // The piles are row items too: a pile spends its footprint in the
          // same budget, so the depth plan must count it or a `board` option
          // is offered that the drop refuses.
          bookWidths: Array.from(
            strip.querySelectorAll<HTMLElement>(
              ":scope > .spine, :scope > .v4-stack-item",
            ),
          ).map((item) => item.offsetWidth),
        });

        const next: ObjectGesture = {
          object,
          startX: event.clientX,
          startY: event.clientY,
          lifted: true,
          anchorBookId,
          x,
          depth: object.depth,
          pinned: false,
          options: plan.options,
          withheld: plan.withheld,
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

        if (plan.options.length === 0) {
          releaseTouchMove();
          // Nothing can be honoured, so no control appears at all.
          gestureRef.current = null;
          setGesture(null);
          say(plan.withheld ?? "There is nowhere to stand this object.");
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
        const left = Math.max(8, (window.innerWidth - width) / 2);
        const top = Math.max(
          8,
          Math.min(caseRect.bottom + 10, window.innerHeight - 132),
        );
        const lifted: ObjectGesture = {
          ...next,
          origin,
          bar: { left, top, width },
          preview: previewFor(next, object.depth, strip, origin),
        };
        gestureRef.current = lifted;
        setGesture(lifted);
        say(plan.withheld);
      },
      onPointerMove: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current) return;
        event.preventDefault();
        if (!current.bar) return;
        const strip = event.currentTarget
          .closest<HTMLElement>(".v4-cavity")
          ?.querySelector<HTMLElement>(".v4-books");

        // The prototype's bar latches: once the finger is over a lane that
        // lane stays chosen while the finger returns to the shelf to fine-tune
        // x. Only a lane under the finger changes it.
        const lane = document
          .elementFromPoint(event.clientX, event.clientY)
          ?.closest<HTMLElement>(".object-depth-lane");
        const depth = lane?.dataset.depth as ShelfObjectDepth | undefined;
        let next = current;
        if (depth && depth !== current.depth && current.options.includes(depth)) {
          // Choosing (or leaving) "Board" changes the row's lean budget; make
          // the row pay it before the preview is measured.
          onBoardReserve?.(reserveWidthFor(current.object, depth));
          next = { ...next, depth };
        }

        // Carry along the row on a sideways drag (a mostly downward trip
        // is a reach for the bar and keeps the pickup seat). The carry is
        // free, as in free.html: the anchor stays the pickup book and only
        // `x` changes, clamped to the strip, so the preview glides across
        // book boundaries instead of snapping to each book under the
        // finger — preview and commit read the same anchor+x. A `board`
        // object has no `x` (its position is its seam), so only the board
        // choice re-decides its anchor; `top` never carries.
        const sideways =
          Math.abs(event.clientX - current.startX) >
          Math.abs(event.clientY - current.startY);
        if (strip && next.depth !== "top" && sideways) {
          const rect = strip.getBoundingClientRect();
          const overRow =
            event.clientY <= rect.bottom + 12 &&
            event.clientX >= rect.left - 8 &&
            event.clientX <= rect.right + 8;
          if (overRow && next.depth === "board") {
            const spot = anchorForPoint(strip, event.clientX, next.object.kind);
            if (spot.anchorBookId !== null) {
              next = {
                ...next,
                anchorBookId: spot.anchorBookId,
                x: spot.x,
              };
            }
          } else if (overRow && next.anchorBookId !== null) {
            const anchor = anchorElement(strip, next.anchorBookId);
            if (anchor) {
              next = {
                ...next,
                x: objectXAtPoint(
                  event.clientX,
                  OBJECT_SIZES[next.object.kind].width,
                  anchor.element.offsetLeft + rect.left,
                  rect.width,
                ),
              };
            }
          }
        }

        if (next === current) return;
        gestureRef.current = next;
        setGesture({
          ...next,
          preview:
            strip && next.depth
              ? previewFor(next, next.depth, strip, next.origin)
              : next.preview,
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
        const depth = released ?? current.depth ?? current.object.depth;
        // A drop that does not go to the board releases the reserve now; a
        // board drop keeps it until the object list re-settles the row.
        if (depth !== "board") onBoardReserve?.(0);
        void commit(
          current.object,
          depth,
          depth === "board" ? null : current.anchorBookId,
          depth === "board" ? 0 : current.x,
          depth === "board" ? current.anchorBookId : null,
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
      roomPx,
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
      if (depth !== "board") onBoardReserve?.(0);
      void commit(
        current.object,
        depth,
        depth === "board" ? null : current.anchorBookId,
        depth === "board" ? 0 : current.x,
        depth === "board" ? current.anchorBookId : null,
      );
    },
    [commit, onBoardReserve],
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
 * The row item under a client x, and the offset that centres an object of
 * `kind` on it. The pickup and every over-row move share this one rule, so the
 * carried preview and the committed seat cannot disagree.
 */
function anchorForPoint(
  strip: HTMLElement,
  clientX: number,
  kind: ShelfObjectKind,
): { anchorBookId: number | null; x: number } {
  const stripRect = strip.getBoundingClientRect();
  const rowItems = Array.from(
    strip.querySelectorAll<HTMLElement>(
      ":scope > .spine[data-book-id], :scope > .v4-stack-item[data-book-id]",
    ),
  );
  const anchorBookId = anchorAtX(
    rowItems.map((item) => ({
      bookId: Number(item.dataset.bookId),
      left: item.offsetLeft,
      right: item.offsetLeft + item.offsetWidth,
    })),
    clientX - stripRect.left,
  );
  if (anchorBookId === null) return { anchorBookId: null, x: 0 };
  const anchor = anchorElement(strip, anchorBookId);
  if (!anchor) return { anchorBookId, x: 0 };
  return {
    anchorBookId,
    x: objectXAtPoint(
      clientX,
      OBJECT_SIZES[kind].width,
      anchor.element.offsetLeft + stripRect.left,
      stripRect.width,
    ),
  };
}

/**
 * Where the object will land, in the layer's own coordinates.
 *
 * This is what makes the preview and the drop agree. A `board` object is
 * placed after the row's own items, so its landing point is the measured right
 * edge of the last one; an anchored object sits at its anchor's laid-out left
 * edge plus the offset frozen at pickup. Nothing here re-reads the finger, so
 * a trip to the control cannot move the answer.
 */
function previewFor(
  gesture: ObjectGesture,
  depth: ShelfObjectDepth,
  strip: HTMLElement,
  origin: { left: number; top: number },
): { left: number; top: number; width: number; height: number } {
  const size = OBJECT_SIZES[gesture.object.kind];
  const stripRect = strip.getBoundingClientRect();
  const height = size.height;
  if (depth === "board") {
    const items = Array.from(
      strip.querySelectorAll<HTMLElement>(
        ":scope > .spine, :scope > .v4-board-object, :scope > .v4-stack-item",
      ),
    );
    let right = 0;
    for (const item of items) {
      right = Math.max(right, item.offsetLeft + item.offsetWidth);
    }
    // A board object may now be inserted after the book it was picked up
    // against: the preview sits in that seam, not always at the row's end.
    const anchorItem =
      gesture.anchorBookId === null
        ? null
        : items.find(
            (item) =>
              item.dataset.bookId !== undefined &&
              Number(item.dataset.bookId) === gesture.anchorBookId,
          );
    if (anchorItem) {
      right = anchorItem.offsetLeft + anchorItem.offsetWidth;
    }
    return {
      // The board object is one more item in the row: its gap after the last
      // item is the same seam the row draws (SPINE_GAP_PX), or the preview and
      // the committed drop would disagree by the seam's width.
      left:
        stripRect.left +
        (items.length > 0 ? right + SPINE_GAP_PX : 0) -
        origin.left,
      top: stripRect.bottom - height - origin.top,
      width: size.width,
      height,
    };
  }
  const anchor = gesture.anchorBookId
    ? anchorElement(strip, gesture.anchorBookId)
    : null;
  // The anchored object is placed by `useAnchorObjects` at its anchor's
  // *layout* offset plus the frozen x, so the preview must use the same two
  // numbers rather than a painted rect a lean could have moved. A `top` object
  // sits on the pile's painted top face, exactly as `useAnchorObjects` seats it.
  const anchorLeft = anchor ? anchor.element.offsetLeft : 0;
  let seat = 0;
  if (depth === "top") {
    // The pile's own painted top face: the same number the pile renders, read
    // from the pure geometry so the preview cannot disagree with the drop.
    const stackId = gesture.anchorBookId;
    if (stackId !== null && gesture.stackTopFaces) {
      seat = gesture.stackTopFaces.get(stackId) ?? 0;
    }
    if (!seat) seat = Number(anchor?.pile?.dataset.stackTopFace ?? 0);
  }
  return {
    left: anchorLeft + gesture.x,
    top: stripRect.bottom - origin.top - height - seat,
    width: size.width,
    height,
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
