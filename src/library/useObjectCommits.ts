import {
  useCallback,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";

import {
  isApiError,
  platform,
  type ShelfObject,
  type ShelfObjectDepth,
} from "../platform";
import {
  boardObstacleIntervals,
  interiorBoundsOf,
  landedDriftPx,
  rowItemsOf,
} from "./objectPreview";
import {
  OBJECT_SCALE_MAX_PCT,
  OBJECT_SCALE_MIN_PCT,
  objectScalePct,
} from "./shelfObjectPlan";
import type { ShelfObjectChange } from "./ShelfObjects";

/**
 * The write side of a shelf-object drag: move commits (with landed-drift
 * correction), take-off, and scale writes — each one store write, one
 * Undo entry via `onCommitted`. Split out of `ShelfObjects.tsx` so the
 * drag binding there stays the pointer lifecycle it owns.
 */
export function useObjectCommits(args: {
  busyRef: RefObject<boolean>;
  /** Release and clear the lifted gesture (take-off's prelude). */
  clearGesture: () => void;
  /** Dismiss the lifted gesture untouched (a successful resize's close). */
  dismissGesture: () => void;
  onChanged: (change: ShelfObjectChange) => void;
  onCommitted?: (before: ShelfObject, after: ShelfObject | null) => void;
  onBoardReserve?: (widthPx: number) => void;
  say: (message: string | null) => void;
}) {
  const {
    busyRef,
    clearGesture,
    dismissGesture,
    onChanged,
    onCommitted,
    onBoardReserve,
    say,
  } = args;

  const commit = useCallback(
    async (
      object: ShelfObject,
      depth: ShelfObjectDepth,
      anchorBookId: number | null,
      x: number,
      afterBookId: number | null = null,
      previewLeftStrip?: number,
      targetShelfId: number | null = null,
    ) => {
      if (
        (targetShelfId ?? object.shelfId) === object.shelfId &&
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
          targetShelfId,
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
            try {
              moved = await platform.moveShelfObject(
                object.id,
                depth,
                anchorBookId,
                x,
                afterBookId,
                targetShelfId,
              );
            } catch {
              // The correction is polish, not the commit: a clamped
              // on-top landing can sit exactly at the surface edge,
              // where the settle shift's correction would overhang and
              // refuse. Keep the first commit standing as it landed.
              break;
            }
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
    [busyRef, onBoardReserve, onChanged, onCommitted, say],
  );

  const takeOff = useCallback(
    async (object: ShelfObject) => {
      busyRef.current = true;
      clearGesture();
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
    [busyRef, clearGesture, onChanged, onCommitted, say],
  );

  /** One slider release writes one scale: changed, committed for Undo. */
  const resize = useCallback(
    async (object: ShelfObject, scalePct: number) => {
      if (scalePct === objectScalePct(object)) return;
      busyRef.current = true;
      try {
        const resized = await platform.resizeShelfObject(object.id, scalePct);
        onChanged({ object: resized });
        onCommitted?.(object, resized);
        say(null);
        // The bar's job is done: closing it unsuspends the dock so the
        // Undo receipt for this resize is actually visible and tappable.
        dismissGesture();
      } catch (error) {
        say(
          isApiError(error)
            ? error.message
            : "That object could not be resized. It is unchanged.",
        );
        onChanged({ object });
      } finally {
        busyRef.current = false;
      }
    },
    [busyRef, dismissGesture, onChanged, onCommitted, say],
  );

  return { commit, takeOff, resize };
}

/**
 * A corner-handle drag: scale uniformly about the object's planted
 * base centre, painted live as a transform on the object itself (its
 * flex slot, if board, never resizes mid-drag), one commit on release.
 * Escape or pointer-cancel restores the exact pre-drag paint and
 * writes nothing. The ratio is clamped live to the scale range and
 * the case interior; a board object that still outgrows its room is
 * refused at commit with the numbers, like a placement.
 */
export function useObjectCornerResize(args: {
  busyRef: RefObject<boolean>;
  /** Set for the drag's duration so the object drag stands down. */
  cornerDragRef: RefObject<boolean>;
  resize: (object: ShelfObject, scalePct: number) => Promise<void>;
  /** Every object on the shelf, for board neighbour clamping. */
  objects: readonly ShelfObject[];
}) {
  const { busyRef, cornerDragRef, resize, objects } = args;
  const [cornerHud, setCornerHud] = useState<{
    pct: number;
    x: number;
    y: number;
  } | null>(null);

  const cornerResizeStart = useCallback(
    (object: ShelfObject, event: ReactPointerEvent<HTMLElement>) => {
      if (busyRef.current) return;
      const handle = event.currentTarget;
      const cavity = handle.closest<HTMLElement>(".v4-cavity");
      const strip = cavity?.querySelector<HTMLElement>(".v4-books");
      const el = cavity?.querySelector<HTMLElement>(
        `.shelf-object[data-object-id="${object.id}"]`,
      );
      if (!strip || !el) return;
      try {
        handle.setPointerCapture?.(event.pointerId);
      } catch {
        // Capture is an enhancement; window listeners still see the events.
      }
      const rect = el.getBoundingClientRect();
      const stripRect = strip.getBoundingClientRect();
      const bounds = interiorBoundsOf(strip);
      const matrix = new DOMMatrix(getComputedStyle(el).transform);
      const slope = matrix.a === 0 ? 0 : Math.abs(matrix.b / matrix.a);
      const anchor = {
        x: rect.left + rect.width / 2,
        // The bbox bottom is one slanted corner; the base centre sits
        // half the slant above it.
        y: rect.bottom - (slope * rect.width) / 2,
      };
      const startPct = objectScalePct(object);
      const startDist = Math.hypot(
        event.clientX - anchor.x,
        event.clientY - anchor.y,
      );
      if (startDist === 0) return;
      const baseTransform = el.style.transform;
      const baseOrigin = el.style.transformOrigin;
      const startW = el.offsetWidth;
      const startH = el.offsetHeight;
      const anchorStripX = anchor.x - stripRect.left;
      const maxRatio = Math.min(
        OBJECT_SCALE_MAX_PCT / startPct,
        (2 * Math.max(1, anchorStripX - bounds.minLeft)) / Math.max(1, startW),
        (2 * Math.max(1, bounds.maxRight - anchorStripX)) /
          Math.max(1, startW),
        Math.max(1, anchor.y - stripRect.top) / Math.max(1, startH),
      );
      const minRatio = OBJECT_SCALE_MIN_PCT / startPct;
      // A board piece also stops at its neighbours live: the scaled box
      // (about the base centre) may not paint over a book or peer.
      let neighbourMaxRatio = Number.POSITIVE_INFINITY;
      if (object.depth === "board") {
        const obstacles = boardObstacleIntervals({
          items: rowItemsOf(strip),
          objects,
          moving: object,
          candidateWidth: startW,
          seamAfterBookId: object.afterBookId ?? null,
          bounds,
        });
        for (const obstacle of obstacles) {
          if (obstacle.right <= anchorStripX + 1) {
            neighbourMaxRatio = Math.min(
              neighbourMaxRatio,
              (2 * Math.max(1, anchorStripX - obstacle.right)) /
                Math.max(1, startW),
            );
          } else if (obstacle.left >= anchorStripX - 1) {
            neighbourMaxRatio = Math.min(
              neighbourMaxRatio,
              (2 * Math.max(1, obstacle.left - anchorStripX)) /
                Math.max(1, startW),
            );
          }
        }
      }
      let ratio = 1;
      let finished = false;
      const paint = () => {
        el.style.transform = baseTransform
          ? `${baseTransform} scale(${ratio})`
          : `scale(${ratio})`;
        el.style.transformOrigin = "50% 100%";
        setCornerHud({
          pct: Math.round(startPct * ratio),
          x: anchor.x,
          y: rect.top,
        });
      };
      const restore = () => {
        el.style.transform = baseTransform;
        el.style.transformOrigin = baseOrigin;
        setCornerHud(null);
      };
      const cleanup = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onCancel);
        window.removeEventListener("keydown", onKey);
        document.removeEventListener("touchmove", onTouchMove);
      };
      const onTouchMove = (touchEvent: TouchEvent) => {
        if (touchEvent.cancelable) touchEvent.preventDefault();
      };
      const onMove = (moveEvent: PointerEvent) => {
        if (finished) return;
        const dist = Math.hypot(
          moveEvent.clientX - anchor.x,
          moveEvent.clientY - anchor.y,
        );
        ratio = Math.min(
          Math.max(dist / startDist, minRatio),
          Math.max(minRatio, Math.min(maxRatio, neighbourMaxRatio)),
        );
        paint();
      };
      const onUp = () => {
        if (finished) return;
        finished = true;
        cleanup();
        cornerDragRef.current = false;
        restore();
        const pct = Math.min(
          OBJECT_SCALE_MAX_PCT,
          Math.max(OBJECT_SCALE_MIN_PCT, Math.round(startPct * ratio)),
        );
        if (pct !== startPct) void resize(object, pct);
      };
      const onCancel = () => {
        if (finished) return;
        finished = true;
        cleanup();
        cornerDragRef.current = false;
        restore();
      };
      const onKey = (keyEvent: KeyboardEvent) => {
        if (keyEvent.key === "Escape") onCancel();
      };
      cornerDragRef.current = true;
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onCancel);
      window.addEventListener("keydown", onKey);
      document.addEventListener("touchmove", onTouchMove, { passive: false });
    },
    [busyRef, cornerDragRef, resize, objects],
  );

  return { cornerResizeStart, cornerHud };
}
