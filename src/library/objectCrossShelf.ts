import type { ShelfObject, ShelfObjectKind } from "../platform";
import { snapshotOf, type DragSnapshot } from "./objectPreview";

/**
 * Cross-shelf targeting for an object drag: the case under the finger when
 * it leaves its own shelf, measured the way Decorate placement measures a
 * case — cavity rect, row items, interior bounds, and the shelf's own
 * objects reconstructed from its painted DOM (the origin case's hook holds
 * only its own shelf's rows, so the target's board peers are read from the
 * slots the wall already painted). All discrete reads happen here, once per
 * shelf entry; moves inside the target are pure arithmetic over this cache,
 * exactly as the origin snapshot serves moves inside the origin.
 */
export interface CrossShelfTarget {
  shelfId: number;
  stripEl: HTMLElement;
  sectionEl: HTMLElement;
  /** The case's anchored layer: the preview portals into it while targeted. */
  layerEl: HTMLElement;
  origin: { left: number; top: number };
  snapshot: DragSnapshot;
  /** The target shelf's objects (the moving piece inserted by id), for seats. */
  objects: ShelfObject[];
  stackTopFaces: Map<number, number>;
}

export interface CrossShelfHit {
  /** The containing shelf's id, or `null` when the point is in no cavity. */
  shelfId: number | null;
  /** The measured target (null for the origin shelf or no containing shelf). */
  target: CrossShelfTarget | null;
}

function objectsFromDom(section: HTMLElement, shelfId: number): ShelfObject[] {
  const objects: ShelfObject[] = [];
  const view = (el: HTMLElement): Omit<ShelfObject, "shelfId"> => ({
    id: Number(el.dataset.objectId),
    kind: el.dataset.objectKind as ShelfObjectKind,
    depth: (el.dataset.depth ?? "front") as ShelfObject["depth"],
    bookId: el.dataset.anchorBook ? Number(el.dataset.anchorBook) : null,
    afterBookId: null,
    x: Number(el.dataset.objectX ?? 0),
    scalePct: Number(el.dataset.objectScale ?? 100),
  });
  section.querySelectorAll<HTMLElement>(".v4-board-object").forEach((slot) => {
    const el = slot.querySelector<HTMLElement>('[data-testid="shelf-object"]');
    if (!el) return;
    objects.push({
      ...view(el),
      shelfId,
      bookId: null,
      afterBookId: slot.dataset.afterBook ? Number(slot.dataset.afterBook) : null,
    });
  });
  section
    .querySelectorAll<HTMLElement>('.v4-objects .shelf-object[data-depth]')
    .forEach((el) => objects.push({ ...view(el), shelfId }));
  return objects.sort((a, b) => a.id - b.id);
}

/**
 * The shelf whose cavity holds the point. Inside the origin cavity the
 * target is `null` (the drag stays home); in no cavity `shelfId` is `null`
 * too and the caller keeps its last active shelf, so crossing the lip
 * between cases never flickers the preview home and back.
 */
export function crossShelfAt(
  clientX: number,
  clientY: number,
  originShelfId: number,
  moving: ShelfObject,
  cached: CrossShelfTarget | null,
): CrossShelfHit {
  const sections = document.querySelectorAll<HTMLElement>(
    "section[data-shelf-id]",
  );
  for (const section of sections) {
    const cavity = section.querySelector<HTMLElement>(".v4-cavity");
    if (!cavity) continue;
    const rect = cavity.getBoundingClientRect();
    if (
      clientX < rect.left ||
      clientX > rect.right ||
      clientY < rect.top ||
      clientY > rect.bottom
    ) {
      continue;
    }
    const shelfId = Number(section.dataset.shelfId);
    if (shelfId === originShelfId) return { shelfId, target: null };
    if (
      cached &&
      cached.shelfId === shelfId &&
      cached.snapshot.scrollY === window.scrollY
    ) {
      return { shelfId, target: cached };
    }
    const strip = cavity.querySelector<HTMLElement>(".v4-books");
    const layerEl = cavity.querySelector<HTMLElement>(".v4-objects");
    if (!strip || !layerEl) return { shelfId, target: cached };
    const layerRect = layerEl.getBoundingClientRect();
    const origin = { left: layerRect.left, top: layerRect.top };
    // `moving: null`: the moving piece's origin board slot is not in this
    // row, so nothing here is removed or shifted for it.
    const snapshot = snapshotOf(strip, origin, null);
    const stackTopFaces = new Map<number, number>();
    for (const item of snapshot.items) {
      if (item.isPile) stackTopFaces.set(item.bookId, item.topFace);
    }
    const objects = objectsFromDom(section, shelfId);
    // Insert the moving piece by id: seat maths orders seam peers by list
    // place, and the core orders them by id, so the preview's seat is the
    // seat the commit will spend.
    const self: ShelfObject = { ...moving, shelfId };
    const at = objects.findIndex((object) => object.id > moving.id);
    if (at < 0) objects.push(self);
    else objects.splice(at, 0, self);
    return {
      shelfId,
      target: { shelfId, stripEl: strip, sectionEl: section, layerEl, origin, snapshot, objects, stackTopFaces },
    };
  }
  return { shelfId: null, target: null };
}

/** Whether a depth can honestly stand on the target shelf. */
export function crossHonours(target: CrossShelfTarget, depth: ShelfObject["depth"]): boolean {
  if (depth === "board") return true;
  if (depth === "top") return target.snapshot.items.some((item) => item.isPile);
  return target.snapshot.items.length > 0;
}
