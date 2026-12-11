import { useEffect, type RefObject } from "react";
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
  preview: { left: number; top: number; width: number; height: number };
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
