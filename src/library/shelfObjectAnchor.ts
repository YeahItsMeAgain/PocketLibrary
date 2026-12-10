import { useCallback, useLayoutEffect, type RefObject } from "react";

import type { ShelfObject } from "../platform";
import { interiorBoundsOf } from "./objectPreview";
import { clampToInteriorPx } from "./shelfObjectPlan";

/**
 * Where an anchored object sits: the element it describes (a spine, or the
 * pile a band lies in) and the laid-out offsets that seat it. Split out of
 * ShelfObjects.tsx so that file stays the drag and the view; the placement
 * layer and the shelf consume these through ShelfObjects' re-exports.
 */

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
  layerRef: RefObject<HTMLDivElement | null>,
  objects: ShelfObject[],
  stackTopFaces?: ReadonlyMap<number, number>,
) {
  const place = useCallback(() => {
    const layer = layerRef.current;
    const cavity = layer?.parentElement;
    const strip = cavity?.querySelector<HTMLElement>(".v4-books");
    if (!layer || !strip) return;
    // The paint clamp reads the drawn back panel itself (measured once per
    // placement pass, never per pointermove), so a stored x from any build
    // paints against the panel the reader sees.
    const bounds = interiorBoundsOf(strip);
    for (const element of Array.from(
      layer.querySelectorAll<HTMLElement>("[data-testid='shelf-object']"),
    )) {
      const anchorId = Number(element.dataset.anchorBook);
      if (!anchorId) continue;
      const anchor = anchorElement(strip, anchorId);
      if (!anchor) continue;
      // The full box stays inside the drawn case interior even for a stored
      // x written by an older build: paint is clamped, the stored value is
      // the reader's own and is left alone.
      element.style.left = `${clampToInteriorPx(
        anchor.element.offsetLeft + Number(element.dataset.objectX ?? 0),
        element.offsetWidth,
        bounds,
      )}px`;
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
