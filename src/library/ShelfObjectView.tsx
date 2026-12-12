import {
  memo,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";

import type { ShelfObject } from "../platform";
import type { ShelfObjectDrag } from "./ShelfObjects";
import {
  DEPTH_LABELS,
  objectScalePct,
  sizeOfObject,
} from "./shelfObjectPlan";
import { ShelfObjectArt } from "./shelfObjectArt";

/**
 * One object standing on a shelf, as the row and the anchored layer paint
 * it. Split out of `ShelfObjects.tsx` (the drag) so that file stays the
 * gesture; `ShelfObjects` re-exports these for its existing consumers.
 */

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
 * Corner handles for the selected object, drawn on its Edit hit box
 * (a sibling layer above the books, so even a `behind` object's handles
 * stay grabbable). A handle press is its own gesture, never a drag.
 */
export function ObjectResizeHandles({
  object,
  onStart,
}: {
  object: ShelfObject;
  onStart: (
    object: ShelfObject,
    event: ReactPointerEvent<HTMLElement>,
  ) => void;
}) {
  return (
    <>
      {(["tl", "tr", "bl", "br"] as const).map((corner) => (
        <span
          key={corner}
          className={`object-resize-handle is-${corner}`}
          data-testid={`object-resize-${corner}`}
          data-object-id={object.id}
          onPointerDown={(event) => {
            event.stopPropagation();
            onStart(object, event);
          }}
        />
      ))}
    </>
  );
}

/**
 * The box style both the board and the anchored object share.
 */
export function objectBoxStyle(object: ShelfObject): CSSProperties {
  const size = sizeOfObject(object);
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
  const size = sizeOfObject(object);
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
      data-object-scale={objectScalePct(object)}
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
          ...objectBoxStyle(object),
          // Anchored depths: absolute left in the anchored layer (the
          // anchor placement pass then clamps it into the interior).
          // Board: a relative offset from the flex slot the object spends
          // width at, so the painted box is seat + x while the following
          // row items stay exactly where the slot puts them.
          left: `${object.x}px`,
          "--object-w": `${size.width}px`,
        } as CSSProperties
      }
      {...(handlers ?? {})}
    >
      {object.depth === "top" ? (
        // The contact pool on the cover under the base: inside the skewed
        // plane it shears with the base and stretches a few px onto the
        // cover in front, grounding the object where the old detached
        // drop shadow read as levitation.
        <span className="object-contact-shadow" aria-hidden="true" />
      ) : null}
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
