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
  anchorAtX,
  depthPlan,
  objectXAtPoint,
  planDepthFan,
  type DepthFan,
  type Rect,
} from "./shelfObjectPlan";
import { ShelfObjectArt } from "./shelfObjectArt";

/** How long a finger rests on an object before it lifts, as for a spine. */
const LIFT_HOLD_MS = 380;
/** How far a finger may move before it counts as a drag, not a tap. */
const MOVE_SLOP_PX = 8;

interface ObjectGesture {
  object: ShelfObject;
  startX: number;
  startY: number;
  timer: number;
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
  /** Drops the gesture's window-level listeners. */
  release: () => void;
  /** Where the object will land, in the layer's own coordinates. */
  preview: { left: number; top: number; width: number; height: number } | null;
}


interface UseShelfObjectDragArgs {
  objects: ShelfObject[];
  /** The shelf's width budget, from the shelf row. */
  roomPx: number;
  onChanged: (change: ShelfObjectChange) => void;
  onNotice: (message: string | null) => void;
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
 *   the control cannot re-decide where the object lands.
 */
export function useShelfObjectDrag({
  objects,
  roomPx,
  onChanged,
  onNotice,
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
        anchorBookId === object.anchorBookId &&
        x === object.x
      ) {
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
    [onChanged, say],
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
        if (object.depth === "board" || object.anchorBookId === null) {
          const boxes = Array.from(
            strip.querySelectorAll<HTMLElement>(":scope > .spine[data-book-id]"),
          ).map((spine) => ({
            bookId: Number(spine.dataset.bookId),
            left: spine.offsetLeft,
            right: spine.offsetLeft + spine.offsetWidth,
          }));
          anchorBookId = anchorAtX(boxes, event.clientX - stripRect.left);
        } else {
          anchorBookId = object.anchorBookId;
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
          bookWidths: Array.from(
            strip.querySelectorAll<HTMLElement>(":scope > .spine"),
          ).map((spine) => spine.offsetWidth),
        });

        const next: ObjectGesture = {
          object,
          startX: event.clientX,
          startY: event.clientY,
          timer: 0,
          lifted: false,
          anchorBookId,
          x,
          depth: null,
          fan: null,
          origin: { left: 0, top: 0 },
          release: () => {},
          preview: null,
        };
        gestureRef.current = next;
        setGesture(next);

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
          window.clearTimeout(next.timer);
          gestureRef.current = null;
          setGesture(null);
          say(plan.withheld ?? "There is nowhere to stand this object.");
          return;
        }

        const cavityRect = cavity.getBoundingClientRect();
        next.timer = window.setTimeout(() => {
          const current = gestureRef.current;
          if (!current || current !== next) return;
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
            preview: previewFor(next, fan.active, strip, origin),
          };
          gestureRef.current = lifted;
          setGesture(lifted);
          say(plan.withheld);
        }, LIFT_HOLD_MS);
      },
      onPointerMove: (event: ReactPointerEvent<HTMLElement>) => {
        const current = gestureRef.current;
        if (!current) return;
        if (!current.lifted) {
          const moved =
            Math.abs(event.clientX - current.startX) > MOVE_SLOP_PX ||
            Math.abs(event.clientY - current.startY) > MOVE_SLOP_PX;
          if (moved) {
            window.clearTimeout(current.timer);
            gestureRef.current = null;
            setGesture(null);
          }
          return;
        }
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
        window.clearTimeout(current.timer);
        if (!current.lifted) {
          current.release();
          gestureRef.current = null;
          setGesture(null);
          return;
        }
        event.preventDefault();
        current.release();
        gestureRef.current = null;
        setGesture(null);
        const depth = current.depth ?? current.object.depth;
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
        window.clearTimeout(current.timer);
        current.release();
        gestureRef.current = null;
        setGesture(null);
      },
    }),
    [commit, objects, roomPx, say],
  );

  // A gesture must not outlive a lost pointer.
  useEffect(() => {
    const cancel = () => {
      const current = gestureRef.current;
      if (!current) return;
      window.clearTimeout(current.timer);
      current.release();
      gestureRef.current = null;
      setGesture(null);
    };
    window.addEventListener("pointercancel", cancel);
    return () => {
      window.removeEventListener("pointercancel", cancel);
      cancel();
    };
  }, []);

  const takeOff = useCallback(
    async (object: ShelfObject) => {
      busyRef.current = true;
      gestureRef.current?.release();
      gestureRef.current = null;
      setGesture(null);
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
    [onChanged, say],
  );

  const pick = useCallback(
    (depth: ShelfObjectDepth) => {
      const current = gestureRef.current;
      if (!current || !current.lifted) return;
      window.clearTimeout(current.timer);
      current.release();
      gestureRef.current = null;
      setGesture(null);
      void commit(
        current.object,
        depth,
        depth === "board" ? null : current.anchorBookId,
        depth === "board" ? 0 : current.x,
      );
    },
    [commit],
  );

  const fan =
    gesture?.lifted && gesture.fan ? (
      <div
        className="v4-object-fan"
        data-testid="object-depth-control"
        role="group"
        aria-label="Where does it go?"
      >
        {gesture.preview ? (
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
        ) : null}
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
            left: removeBox(gesture.fan).left - gesture.origin.left,
            top: removeBox(gesture.fan).top - gesture.origin.top,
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
        ":scope > .spine, :scope > .v4-board-object",
      ),
    );
    let right = 0;
    for (const item of items) right = Math.max(right, item.offsetLeft + item.offsetWidth);
    return {
      left: stripRect.left + (items.length > 0 ? right + 1 : 0) - origin.left,
      top: stripRect.bottom - height - origin.top,
      width: size.width,
      height,
    };
  }
  const spine = gesture.anchorBookId
    ? strip.querySelector<HTMLElement>(
        `:scope > .spine[data-book-id="${gesture.anchorBookId}"]`,
      )
    : null;
  // The anchored object is placed by `useAnchorObjects` at the anchor spine's
  // *layout* offset plus the frozen x, so the preview must use the same two
  // numbers rather than a painted rect a lean could have moved.
  const anchorLeft = spine ? spine.offsetLeft : 0;
  return {
    left: anchorLeft + gesture.x,
    top: stripRect.bottom - origin.top - height,
    width: size.width,
    height,
  };
}

/**
 * The remove control's box: one gap below the lowest depth option, same size,
 * so taking an object off is as easy as choosing a depth.
 */
function removeBox(fan: DepthFan): { left: number; top: number } {
  const lowest = fan.boxes.reduce((best, box) => (box.top > best.top ? box : best));
  return { left: lowest.left, top: lowest.top + lowest.height + 6 };
}

/** The box style both the board and the anchored object share. */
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
}: {
  object: ShelfObject;
  bind: ShelfObjectDrag["bind"];
  lifted: boolean;
}) {
  const handlers = bind(object);
  const size = OBJECT_SIZES[object.kind];
  return (
    <div
      className={`shelf-object ${object.depth}${lifted ? " is-lifted" : ""}`}
      data-testid="shelf-object"
      data-object-id={object.id}
      data-object-kind={object.kind}
      data-depth={object.depth}
      data-anchor-book={object.anchorBookId ?? undefined}
      data-object-x={object.x}
      title={`${object.kind} · ${DEPTH_LABELS[object.depth]}`}
      aria-label={`${object.kind}, ${DEPTH_LABELS[object.depth]}. Press and hold to move it.`}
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
 * Positions the anchored objects from their books' laid-out offsets.
 *
 * A lean moves a spine's painted box; its layout offset does not move, so an
 * object anchored to a leaning book stays on the book's foot rather than
 * drifting. The measure runs after the lean planner has posed the row.
 */
export function useAnchorObjects(
  layerRef: React.RefObject<HTMLDivElement | null>,
  objects: ShelfObject[],
) {
  const place = useCallback(() => {
    const layer = layerRef.current;
    const strip = layer?.parentElement?.querySelector<HTMLElement>(".v4-books");
    if (!layer || !strip) return;
    for (const element of Array.from(
      layer.querySelectorAll<HTMLElement>("[data-testid='shelf-object']"),
    )) {
      const anchorId = Number(element.dataset.anchorBook);
      if (!anchorId) continue;
      const spine = strip.querySelector<HTMLElement>(
        `:scope > .spine[data-book-id="${anchorId}"]`,
      );
      if (!spine) continue;
      element.style.left = `${spine.offsetLeft + Number(element.dataset.objectX ?? 0)}px`;
    }
  }, [layerRef]);

  useLayoutEffect(place, [place, objects]);

  useLayoutEffect(() => {
    const layer = layerRef.current;
    const strip = layer?.parentElement?.querySelector<HTMLElement>(".v4-books");
    if (!strip || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(place);
    observer.observe(strip);
    return () => observer.disconnect();
  }, [layerRef, place]);
}
