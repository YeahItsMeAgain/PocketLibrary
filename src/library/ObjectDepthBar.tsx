import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import type {
  ShelfObject,
  ShelfObjectDepth,
  ShelfObjectKind,
} from "../platform";
import { ShelfObjectArt } from "./shelfObjectArt";
import {
  DEPTH_LABELS,
  DEPTH_LANE_LABELS,
  DEPTH_SUBTITLES,
  OBJECT_SCALE_MAX_PCT,
  OBJECT_SCALE_MIN_PCT,
} from "./shelfObjectPlan";

/**
 * A lifted object's lifetime outside its own pointer handlers: leaving
 * Edit mode, pressing outside a pinned bar, or losing the pointer all
 * dismiss it untouched (nothing was written while it was lifted).
 */
export function useObjectGestureDismissal(
  gesture: { pinned: boolean } | null,
  dismiss: () => void,
  editMode: boolean,
) {
  useEffect(() => {
    if (editMode) return;
    dismiss();
  }, [editMode, dismiss]);
  useEffect(() => {
    if (!gesture?.pinned) return;
    const outside = (event: PointerEvent) => {
      if ((event.target as Element | null)?.closest(".object-depth-bar")) return;
      dismiss();
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [gesture, dismiss]);
  useEffect(() => {
    const cancel = () => dismiss();
    window.addEventListener("pointercancel", cancel);
    return () => {
      window.removeEventListener("pointercancel", cancel);
      cancel();
    };
  }, [dismiss]);
}

/**
 * The landing preview: the frozen lift box (drag position is only ever the
 * direct transform the move handler paints against it), portalled into the
 * targeted case's anchored layer on a cross-shelf drag.
 */
export function ObjectPreviewBox({
  preview,
  depth,
  targetShelfId,
  object,
  previewRef,
}: {
  preview: {
    left: number;
    top: number;
    width: number;
    height: number;
    transformCss?: string;
  };
  depth: ShelfObjectDepth | null;
  targetShelfId: number | null;
  object: ShelfObject;
  previewRef: RefObject<HTMLDivElement | null>;
}) {
  return (
    <div
      ref={previewRef}
      className={`object-preview ${depth ?? ""}`}
      data-testid="object-preview"
      data-depth={depth ?? undefined}
      data-target-shelf={targetShelfId ?? undefined}
      aria-hidden="true"
      style={{
        left: preview.left,
        top: preview.top,
        width: preview.width,
        height: preview.height,
        // The frozen lift base: the move handler's imperative translate
        // replaces this wholesale (with the same plane appended), so a
        // mid-drag re-render with an unchanged prop never resets it.
        transform: preview.transformCss,
      }}
    >
      <ShelfObjectArt
        kind={object.kind}
        printVariant={object.printVariant}
        picture={object}
      />
    </div>
  );
}

/**
 * The selected object's size slider: the percentage follows the thumb
 * live, but nothing is written until release (or blur / key release), so
 * one resize is one store write and one Undo entry. Commits read the
 * thumb's own DOM value, never the just-set state.
 */
function ObjectScaleSlider({
  objectId,
  scalePct,
  onCommit,
}: {
  objectId: number;
  scalePct: number;
  onCommit: (scalePct: number) => void;
}) {
  const [pct, setPct] = useState(scalePct);
  const committedRef = useRef(scalePct);
  const paintedRef = useRef<{
    el: HTMLElement;
    transform: string;
    origin: string;
  } | null>(null);
  // Live preview: scale the painted object itself about its base centre
  // while the thumb moves; restore on commit, cancel-by-unmount, or a
  // leave that never releases (the cleanup covers all three).
  const restorePreview = useCallback(() => {
    const painted = paintedRef.current;
    if (!painted) return;
    painted.el.style.transform = painted.transform;
    painted.el.style.transformOrigin = painted.origin;
    paintedRef.current = null;
  }, []);
  useEffect(() => restorePreview, [restorePreview]);
  const preview = (nextPct: number) => {
    const el = document.querySelector<HTMLElement>(
      `.shelf-object[data-object-id="${objectId}"]`,
    );
    if (!el) return;
    if (!paintedRef.current) {
      paintedRef.current = {
        el,
        transform: el.style.transform,
        origin: el.style.transformOrigin,
      };
    }
    const base = paintedRef.current.transform;
    const ratio = nextPct / scalePct;
    el.style.transform = base ? `${base} scale(${ratio})` : `scale(${ratio})`;
    el.style.transformOrigin = "50% 100%";
  };
  const commitFrom = (event: { currentTarget: HTMLInputElement }) => {
    const next = Number(event.currentTarget.value);
    // Release, blur and key-up can all fire for one gesture; one write.
    if (!Number.isFinite(next) || next === committedRef.current) return;
    committedRef.current = next;
    restorePreview();
    onCommit(next);
  };
  return (
    <div className="object-scale-row">
      <span className="object-scale-label">Size</span>
      <input
        type="range"
        className="object-scale-slider"
        data-testid="object-scale-slider"
        aria-label="Object size"
        min={OBJECT_SCALE_MIN_PCT}
        max={OBJECT_SCALE_MAX_PCT}
        step={5}
        value={pct}
        onChange={(event) => {
          const next = Number(event.currentTarget.value);
          setPct(next);
          preview(next);
        }}
        onPointerUp={commitFrom}
        onKeyUp={commitFrom}
        onBlur={commitFrom}
      />
      <span className="object-scale-value" data-testid="object-scale-value">
        {pct}%
      </span>
    </div>
  );
}

/**
 * The "Send it…" depth bar for a lifted object, drawn as a portal under the
 * case so the object can never cover the control it is choosing from.
 * Presentational only: the drag hook owns the gesture and hands it the
 * chosen depth and the lane callbacks.
 */
export function ObjectDepthBar({
  kind,
  depth,
  options,
  withheld,
  anchorBookId,
  bar,
  onPick,
  onClose,
  onTakeOff,
  onEditPicture,
  scalePct,
  onScaleCommit,
  objectId,
}: {
  kind: ShelfObjectKind;
  /** The lane the finger currently describes. */
  depth: ShelfObjectDepth;
  options: ShelfObjectDepth[];
  withheld: string | null;
  anchorBookId: number | null;
  bar: { left: number; top: number; width: number };
  onPick: (depth: ShelfObjectDepth) => void;
  onClose: () => void;
  onTakeOff: () => void;
  /** Offered only for a `photo` object, from the bar where a tap selects it. */
  onEditPicture?: () => void;
  /** The selected object's stored scale percent, when resizing is offered. */
  scalePct?: number;
  onScaleCommit?: (scalePct: number) => void;
  objectId?: number;
}) {
  return createPortal(
    <div
      className="object-depth-bar"
      data-testid="object-depth-control"
      data-anchor-book={anchorBookId ?? undefined}
      role="group"
      aria-label="Where does it go?"
      style={{ left: bar.left, top: bar.top, width: bar.width }}
    >
      <div className="object-depth-head">
        <span className="object-depth-label">Send it…</span>
        <span className="object-depth-selected">
          {kind} · {DEPTH_LABELS[depth].toLowerCase()}
        </span>
        <button
          type="button"
          className="object-depth-close"
          data-testid="object-depth-close"
          aria-label="Stop editing this object"
          onClick={onClose}
        >
          ×
        </button>
      </div>
      <div className="object-depth-lanes">
        {options.map((lane) => (
          <button
            key={lane}
            type="button"
            className={`object-depth-lane${depth === lane ? " is-chosen" : ""}`}
            data-testid={`object-depth-${lane}`}
            data-depth={lane}
            aria-label={DEPTH_LABELS[lane]}
            aria-pressed={depth === lane}
            // The bar is hit-tested from the finger during a drag; a tap
            // or a key press commits the lane. Preventing the pointerdown
            // keeps the lane from becoming a second gesture.
            onPointerDown={(event) => event.preventDefault()}
            onClick={() => onPick(lane)}
          >
            <span className="object-depth-name">{DEPTH_LANE_LABELS[lane]}</span>
            <span className="object-depth-sub">{DEPTH_SUBTITLES[lane]}</span>
          </button>
        ))}
        <button
          type="button"
          className="object-depth-lane is-takeoff"
          data-testid="object-depth-remove"
          data-takeoff
          aria-label="Take it off the shelf"
          onPointerDown={(event) => event.preventDefault()}
          onClick={onTakeOff}
        >
          <span className="object-depth-name">Take off</span>
          <span className="object-depth-sub">remove from shelf</span>
        </button>
      </div>
      {scalePct !== undefined && onScaleCommit && objectId !== undefined ? (
        <ObjectScaleSlider
          objectId={objectId}
          scalePct={scalePct}
          onCommit={onScaleCommit}
        />
      ) : null}
      {onEditPicture ? (
        <button
          type="button"
          className="object-edit-picture-btn"
          data-testid="object-edit-picture"
          aria-label="Edit this picture"
          onPointerDown={(event) => event.preventDefault()}
          onClick={onEditPicture}
        >
          ✎ Edit picture
        </button>
      ) : null}
      {withheld ? <p className="object-depth-note">{withheld}</p> : null}
    </div>,
    document.body,
  );
}
