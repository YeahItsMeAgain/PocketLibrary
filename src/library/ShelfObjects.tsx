import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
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

import {
  DEPTH_LABELS,
  OBJECT_SIZES,
  OPTION_MIN_PX,
  anchorAtX,
  depthPlan,
  objectXAtPoint,
  planDepthFan,
  type DepthFan,
  type Rect,
} from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";
import { ShelfObjectArt } from "./shelfObjectArt";

/** How far a finger may move before it counts as travel, not a still release. */
const MOVE_SLOP_PX = 8;

interface ObjectGesture {
  object: ShelfObject;
  startX: number;
  startY: number;
  lifted: boolean;
  /** Frozen at pickup: the anchor never changes while the finger travels. */
  anchorBookId: number | null;
  /** Frozen at pickup: the offset the drop will commit. */
  x: number;
  /** The depth under the finger, refreshed from the fan. */
  depth: ShelfObjectDepth | null;
  fan: DepthFan | null;
  /** The layer's client origin, so a client-coordinate box lands on screen. */
  origin: { left: number; top: number };
  /** The layer's client box: the room the fan and its Take off must stay in. */
  layer: { left: number; top: number; width: number; height: number };
  /** Drops the gesture's window-level listeners. */
  release: () => void;
  /** Where the object will land, in the layer's own coordinates. */
  preview: { left: number; top: number; width: number; height: number } | null;
  /** Each pile's painted top face, for a `top` object's seat. */
  stackTopFaces?: ReadonlyMap<number, number>;
}


interface UseShelfObjectDragArgs {
  objects: ShelfObject[];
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
  /**
   * Reserve (or release) the lean room a board object will spend, so the row
   * makes room while the preview is shown. Called with the object's width when
   * "Board" is chosen, and with 0 when the choice leaves the board or aborts.
   */
  onBoardReserve?: (widthPx: number) => void;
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
  /** The depth control while an object is lifted; `null` otherwise. */
  fan: ReactNode;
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
  roomPx,
  stackBases = [],
  stackTopFaces,
  onChanged,
  onNotice,
  onBoardReserve,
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
    ) => {
      if (
        depth === object.depth &&
        anchorBookId === object.bookId &&
        x === object.x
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
        );
        onChanged({ object: moved });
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
    [onBoardReserve, onChanged, say],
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
          depth: null,
          fan: null,
          origin: { left: 0, top: 0 },
          layer: { left: 0, top: 0, width: 0, height: 0 },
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

        const cavityRect = cavity.getBoundingClientRect();
        // Lift now: the control waits for no hold. The 380 ms wait was the
        // "laggy" complaint — a finger that did nothing before anything
        // happened. The fan opens with the object already up, beside the
        // anchor; a release with no travel puts it back on its own depth.
        const spine = anchorBookId
          ? strip.querySelector<HTMLElement>(
              `:scope > .spine[data-book-id="${anchorBookId}"]`,
            )
          : null;
        const spineRect = spine?.getBoundingClientRect();
        // The anchor is the book the object describes when it has one, else
        // the object's own box (a board object describes its own place).
        const anchor: Rect = spineRect
          ? {
              left: spineRect.left,
              top: spineRect.top,
              width: spineRect.width,
              height: spineRect.height,
            }
          : (() => {
              const rect = source.getBoundingClientRect();
              return {
                left: rect.left,
                top: rect.top,
                width: rect.width,
                height: rect.height,
              };
            })();
        const fan = planDepthFan({
          options: plan.options,
          grab: { x: next.startX, y: next.startY },
          anchor,
          bounds: {
            left: cavityRect.left,
            top: cavityRect.top,
            width: cavityRect.width,
            height: cavityRect.height,
          },
        });
        // The plan works in client coordinates; the fan is absolutely
        // positioned inside the anchored layer, so remember where that layer
        // starts and offset every box by it.
        const layer = cavity.querySelector<HTMLElement>(".v4-objects");
        const layerRect = layer?.getBoundingClientRect();
        const origin = {
          left: layerRect?.left ?? 0,
          top: layerRect?.top ?? 0,
        };
        const lifted: ObjectGesture = {
          ...next,
          lifted: true,
          fan,
          depth: fan.active,
          origin,
          layer: {
            left: origin.left,
            top: origin.top,
            width: layerRect?.width ?? cavityRect.width,
            height: layerRect?.height ?? cavityRect.height,
          },
          preview: null,
        };
        // Choose "Board" before the preview is measured: the row pays the
        // object's width now, so the preview and the drop land on the same x.
        onBoardReserve?.(reserveWidthFor(object, fan.active));
        lifted.preview = previewFor(next, fan.active, strip, origin);
        gestureRef.current = lifted;
        setGesture(lifted);
        say(plan.withheld);
      },
      onPointerMove: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current) return;
        event.preventDefault();
        if (!current.fan) return;
        let depth = current.depth;
        let best = Number.POSITIVE_INFINITY;
        for (const box of current.fan.boxes) {
          const dx = Math.max(
            box.left - event.clientX,
            0,
            event.clientX - (box.left + box.width),
          );
          const dy = Math.max(
            box.top - event.clientY,
            0,
            event.clientY - (box.top + box.height),
          );
          const distance = Math.hypot(dx, dy);
          if (distance < best) {
            best = distance;
            depth = box.depth;
          }
        }
        if (depth === current.depth || depth === null) return;
        const strip = event.currentTarget
          .closest<HTMLElement>(".v4-cavity")
          ?.querySelector<HTMLElement>(".v4-books");
        // Choosing (or leaving) "Board" changes the row's lean budget; make
        // the row pay it before the preview is measured.
        onBoardReserve?.(reserveWidthFor(current.object, depth));
        const next = {
          ...current,
          depth,
          preview: strip
            ? previewFor(current, depth, strip, current.origin)
            : current.preview,
        };
        gestureRef.current = next;
        setGesture(next);
      },
      onPointerUp: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current) return;
        event.preventDefault();
        current.release();
        gestureRef.current = null;
        setGesture(null);
        // A release with no travel is not a choice: the fan had the object's
        // own depth active at pickup, so put it back there. Committing
        // nothing means no seam write, and the notice a held explanation
        // drew is cleared as answered.
        const travelled =
          Math.abs(event.clientX - current.startX) > MOVE_SLOP_PX ||
          Math.abs(event.clientY - current.startY) > MOVE_SLOP_PX;
        const depth = travelled
          ? (current.depth ?? current.object.depth)
          : current.object.depth;
        // A drop that does not go to the board releases the reserve now; a
        // board drop keeps it until the object list re-settles the row.
        if (depth !== "board") onBoardReserve?.(0);
        void commit(
          current.object,
          depth,
          depth === "board" ? null : current.anchorBookId,
          depth === "board" ? 0 : current.x,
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
    [commit, objects, onBoardReserve, roomPx, say, stackBases, stackTopFaces],
  );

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
    [onBoardReserve, onChanged, say],
  );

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
      );
    },
    [commit, onBoardReserve],
  );

  const fan =
    gesture?.lifted && gesture.fan && gesture.preview ? (
      <div
        className="v4-object-fan"
        data-testid="object-depth-control"
        role="group"
        aria-label="Where does it go?"
      >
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
          <ShelfObjectArt kind={gesture.object.kind} />
        </div>
        {gesture.fan.boxes.map((box) => (
          <button
            key={box.depth}
            type="button"
            className={`object-depth-option${
              gesture.depth === box.depth ? " is-chosen" : ""
            }`}
            data-testid={`object-depth-${box.depth}`}
            data-depth={box.depth}
            aria-label={DEPTH_LABELS[box.depth]}
            aria-pressed={gesture.depth === box.depth}
            style={{
              left: box.left - gesture.origin.left,
              top: box.top - gesture.origin.top,
              width: box.width,
              height: box.height,
            }}
            // The fan is hit-tested from the pointer position during a drag; a
            // tap or a key press commits the option directly. Preventing the
            // pointerdown keeps the option from becoming a second gesture.
            onPointerDown={(event) => event.preventDefault()}
            onClick={() => pick(box.depth)}
          >
            {DEPTH_LABELS[box.depth]}
          </button>
        ))}
        <button
          type="button"
          className="object-depth-option take-off"
          data-testid="object-depth-remove"
          aria-label="Take it off the shelf"
          style={{
            left: removeBox(gesture.fan, gesture.layer).left - gesture.origin.left,
            top: removeBox(gesture.fan, gesture.layer).top - gesture.origin.top,
            width: 44,
            height: 44,
          }}
          onPointerDown={(event) => event.preventDefault()}
          onClick={() => void takeOff(gesture.object)}
        >
          Take off
        </button>
      </div>
    ) : null;

  return {
    bind,
    liftedId: gesture?.lifted ? gesture.object.id : null,
    fan,
    notice,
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
    for (const item of items) right = Math.max(right, item.offsetLeft + item.offsetWidth);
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
 * The remove control's box: one gap below the lowest depth option, same size,
 * so taking an object off is as easy as choosing a depth. When the case is too
 * short for that (the phone's is), it goes above the fan instead of off the
 * board — a control clipped by the shelf lip is not a control.
 */
function removeBox(
  fan: DepthFan,
  layer: { left: number; top: number; width: number; height: number },
): { left: number; top: number } {
  const size = OPTION_MIN_PX;
  const lowest = fan.boxes.reduce((best, box) => (box.top > best.top ? box : best));
  const below = lowest.top + lowest.height + 6;
  if (below + size <= layer.top + layer.height - 6) {
    return { left: lowest.left, top: below };
  }
  const highest = fan.boxes.reduce((best, box) => (box.top < best.top ? box : best));
  const above = highest.top - 6 - size;
  if (above >= layer.top + 6) {
    return { left: highest.left, top: above };
  }
  return {
    left: layer.left + layer.width - size - 8,
    top: layer.top + 8,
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
  lifted,
  justAdded = false,
}: {
  object: ShelfObject;
  bind: ShelfObjectDrag["bind"];
  lifted: boolean;
  justAdded?: boolean;
}) {
  const handlers = bind(object);
  const size = OBJECT_SIZES[object.kind];
  return (
    <div
      className={`shelf-object ${object.depth}${lifted ? " is-lifted" : ""}${
        justAdded ? " is-just-added" : ""
      }`}
      data-testid="shelf-object"
      data-object-id={object.id}
      data-object-kind={object.kind}
      data-depth={object.depth}
      data-anchor-book={object.bookId ?? undefined}
      data-object-x={object.x}
      title={`${object.kind} · ${DEPTH_LABELS[object.depth]}`}
      aria-label={`${object.kind}, ${DEPTH_LABELS[object.depth]}. Press to move it.`}
      role="button"
      tabIndex={0}
      style={
        {
          ...objectBoxStyle(object.kind),
          left: object.depth === "board" ? undefined : `${object.x}px`,
          "--object-w": `${size.width}px`,
        } as CSSProperties
      }
      {...handlers}
    >
      {object.kind === "candle" ? (
        // The glow never takes pointer events: a wash that extends the hit
        // target invisibly is the prototype's documented trap.
        <span className="object-glow" aria-hidden="true" />
      ) : null}
      <ShelfObjectArt kind={object.kind} />
    </div>
  );
});

/**
 * The element an anchored object describes: a standing spine, or the pile a
 * band lies in. A pile is addressed by its base book, but a stored anchor can
 * name any band of it, so a band id resolves to its pile rather than dropping
 * the object at the row's edge.
 */
export function anchorElement(
  strip: HTMLElement,
  anchorId: number,
): { element: HTMLElement; pile: HTMLElement | null } | null {
  const direct = strip.querySelector<HTMLElement>(
    `:scope > .spine[data-book-id="${anchorId}"], ` +
      `:scope > .v4-stack-item[data-book-id="${anchorId}"]`,
  );
  if (direct) {
    return {
      element: direct,
      pile: direct.classList.contains("v4-stack-item") ? direct : null,
    };
  }
  const band = strip.querySelector<HTMLElement>(
    `:scope > .v4-stack-item [data-testid="stack-band"][data-book-id="${anchorId}"]`,
  );
  const pile = band?.closest<HTMLElement>(".v4-stack-item") ?? null;
  return pile ? { element: pile, pile } : null;
}

/**
 * Positions the anchored objects from their anchors' laid-out offsets.
 *
 * A lean moves a spine's painted box; its layout offset does not move, so an
 * object anchored to a leaning book stays on the book's foot rather than
 * drifting. A `top` object seats its chin on its pile's **painted top face**,
 * read from the pile's own `data-stack-top-face`, never from the base book's
 * declared box — the prototype's skull floated until its sprite's viewBox
 * matched its ink bbox, and the same mistake here would float it again.
 */
export function useAnchorObjects(
  layerRef: React.RefObject<HTMLDivElement | null>,
  objects: ShelfObject[],
  stackTopFaces?: ReadonlyMap<number, number>,
) {
  const place = useCallback(() => {
    const layer = layerRef.current;
    const cavity = layer?.parentElement;
    const strip = cavity?.querySelector<HTMLElement>(".v4-books");
    if (!layer || !strip) return;
    for (const element of Array.from(
      layer.querySelectorAll<HTMLElement>("[data-testid='shelf-object']"),
    )) {
      const anchorId = Number(element.dataset.anchorBook);
      if (!anchorId) continue;
      const anchor = anchorElement(strip, anchorId);
      if (!anchor) continue;
      element.style.left = `${anchor.element.offsetLeft + Number(element.dataset.objectX ?? 0)}px`;
      if (element.dataset.depth === "top") {
        // The pile's own painted top face is the chair. The pure geometry has
        // it; the DOM attribute is the fallback for a pile mounted before the
        // map caught up.
        const stackId = Number(anchor.element.dataset.bookId);
        const fromGeometry = stackTopFaces?.get(stackId);
        const topFace =
          fromGeometry ?? Number(anchor.pile?.dataset.stackTopFace ?? 0);
        element.style.bottom = `${topFace}px`;
      }
    }
  }, [layerRef, stackTopFaces]);

  useLayoutEffect(place, [place, objects, stackTopFaces]);

  useLayoutEffect(() => {
    const layer = layerRef.current;
    const cavity = layer?.parentElement;
    const strip = cavity?.querySelector<HTMLElement>(".v4-books");
    if (!strip || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(place);
    observer.observe(strip);
    return () => observer.disconnect();
  }, [layerRef, place]);
}
