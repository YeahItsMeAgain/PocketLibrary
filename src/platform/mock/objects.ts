import type {
  Book,
  Shelf,
  ShelfObject,
  ShelfObjectDepth,
  ShelfObjectKind,
  ShelfObjectStyleInput,
  ShelfStack,
} from "../types";
import {
  OBJECT_SIZES,
  depthPlan,
} from "../../library/shelfObjectPlan";
import { SPINE_GAP_PX, bookWidthPx, usedPx } from "../../library/shelfRoom";
import {
  PILE_REFERENCE_YAW_DEG,
  bandOf,
  pileAnchorLeft,
} from "../../library/stackPose";

/**
 * Shelf objects for the mock platform.
 *
 * The mock answers the same questions as the real core, from the same pure
 * arithmetic in `src/library/shelfObjectPlan.ts`, so an e2e test that seeds an
 * object sees exactly the room and the depth rules the shipped service
 * applies. The command bodies live here rather than in the platform closure so
 * that closure stays under its size budget; they receive the library state
 * through small accessors.
 *
 * This mirrors `core/src/service/shelf_object.rs`.
 */

/** What the object commands need to know about the library. */
export interface ShelfObjectContext {
  books(): Book[];
  shelves(): Shelf[];
  objects(): ShelfObject[];
  stacks(): ShelfStack[];
  setObjects(next: ShelfObject[]): void;
  nextId(): number;
}

/** A refusal in the command API's shape. */
export function objectError(
  code: string,
  message: string,
): { code: string; message: string } {
  return { code, message };
}

/**
 * The width one object spends at its stored size: catalogue width scaled
 * by `scalePct`, percent of the box, rounded to whole px. An absent
 * `scalePct` reads as 100 — the size rows and fixtures written before
 * object scale were placed at — so a seeded object that never set one
 * spends exactly its catalogue width. Accepts a kind or an object; an
 * explicit `scalePct` overrides the object's stored one, which is the
 * candidate size a resize is asking after.
 */
export function scaledWidth(
  objectOrKind: ShelfObjectKind | Pick<ShelfObject, "kind" | "scalePct">,
  scalePct?: number,
): number {
  const kind =
    typeof objectOrKind === "string" ? objectOrKind : objectOrKind.kind;
  const pct =
    scalePct ??
    (typeof objectOrKind === "string" ? undefined : objectOrKind.scalePct) ??
    100;
  return Math.round((OBJECT_SIZES[kind].width * pct) / 100);
}

/**
 * A reader-set uniform scale, refused like the picture dressing: a whole
 * percent between 40 and 200, nothing else.
 */
function checkedScalePct(scalePct: number): number {
  if (!Number.isInteger(scalePct) || scalePct < 40 || scalePct > 200) {
    throw objectError(
      "invalid_object_scale",
      "A shelf piece can be sized from 40% to 200% of its catalogue size.",
    );
  }
  return scalePct;
}

function booksOn(context: ShelfObjectContext, shelfId: number): Book[] {
  return context.books().filter((book) => book.shelfId === shelfId);
}

function objectsOn(context: ShelfObjectContext, shelfId: number): ShelfObject[] {
  return context.objects().filter((object) => object.shelfId === shelfId);
}

function rowSpend(
  books: readonly Book[],
  objects: readonly ShelfObject[],
): { used: number; items: number } {
  const board = objects.filter((object) => object.depth === "board");
  return {
    // A board object spends its scaled width, like a spine spends its own.
    used: usedPx([
      ...books.map(bookWidthPx),
      ...board.map((object) => scaledWidth(object)),
    ]),
    items: books.length + board.length,
  };
}

/**
 * The refusal a board object gets, naming what it needs and what is free.
 * `ignoreId` is the moving object, whose own width does not count against it.
 */
export function boardObjectRefusal(
  shelf: Shelf,
  books: readonly Book[],
  objects: readonly ShelfObject[],
  candidate: ShelfObjectKind | Pick<ShelfObject, "kind" | "scalePct">,
  ignoreId?: number,
): { code: string; message: string } | null {
  const { needed, free, fits } = boardRoomNumbers(
    shelf,
    books,
    objects,
    candidate,
    ignoreId,
  );
  if (fits) return null;
  return objectError(
    "shelf_full",
    `That shelf has no room left: it needs ${needed} px and has ${free} px free.`,
  );
}

/**
 * The whole-px room numbers one more board item of `kind` would face,
 * mirroring the core's `needed_px`/`free_px` pair.
 */
function boardRoomNumbers(
  shelf: Shelf,
  books: readonly Book[],
  objects: readonly ShelfObject[],
  candidate: ShelfObjectKind | Pick<ShelfObject, "kind" | "scalePct">,
  ignoreId?: number,
): { needed: number; free: number; fits: boolean } {
  const others = objects.filter((object) => object.id !== ignoreId);
  const { used, items } = rowSpend(books, others);
  const needed = Math.round(
    scaledWidth(candidate) + (items > 0 ? SPINE_GAP_PX : 0),
  );
  return {
    needed,
    free: Math.round(Math.max(0, shelf.widthPx - used)),
    fits: used + needed <= shelf.widthPx,
  };
}

/**
 * The refusal a painted board box gets when it would settle over a
 * neighbour — the core's `ensure_board_paint_clear`, mirrored: walk the
 * post-commit row (books in slot order, each board piece after the book
 * it names or at the end, the candidate among its seam peers by id),
 * paint peers at seat + stored `x` and the candidate at seat + `x`, and
 * refuse an intersection over 2 px with a book or a peer's painted box.
 * Front/behind/top never come here.
 */
export function boardPaintRefusal(
  context: ShelfObjectContext,
  shelfId: number,
  candidate: ShelfObjectKind | Pick<ShelfObject, "kind" | "scalePct">,
  x: number,
  afterBookId: number | null,
  ignoreId?: number,
  scalePct?: number,
): { code: string; message: string } | null {
  const items = booksOn(context, shelfId)
    .sort((a, b) => (a.slotIndex ?? 0) - (b.slotIndex ?? 0))
    .map((book) => ({ id: book.id, width: bookWidthPx(book) }));
  const peers = objectsOn(context, shelfId)
    .filter((object) => object.depth === "board" && object.id !== ignoreId)
    .sort((a, b) => a.id - b.id);
  const groupOf = (after: number | null): number | null =>
    after !== null && items.some((item) => item.id === after) ? after : null;
  const candidateGroup = groupOf(afterBookId);
  const candidateOrder = ignoreId ?? Number.POSITIVE_INFINITY;
  const candidateWidth = scaledWidth(candidate, scalePct);

  type Entry =
    | { type: "book"; width: number }
    | { type: "peer"; object: ShelfObject }
    | { type: "candidate" };
  const sequence: Entry[] = [];
  const groupEntries = (group: number | null) => {
    const here: Array<[number, Entry]> = peers
      .filter((peer) => groupOf(peer.afterBookId ?? null) === group)
      .map((peer): [number, Entry] => [peer.id, { type: "peer", object: peer }]);
    if (candidateGroup === group) {
      here.push([candidateOrder, { type: "candidate" }]);
    }
    here.sort((a, b) => a[0] - b[0]);
    sequence.push(...here.map(([, entry]) => entry));
  };
  for (const item of items) {
    sequence.push({ type: "book", width: item.width });
    groupEntries(item.id);
  }
  groupEntries(null);

  let cursor = 0;
  let candidateBox: { left: number; right: number } | null = null;
  const obstacles: Array<{ left: number; right: number }> = [];
  for (const entry of sequence) {
    if (entry.type === "candidate") {
      candidateBox = { left: cursor + x, right: cursor + x + candidateWidth };
      cursor += candidateWidth + SPINE_GAP_PX;
      continue;
    }
    const width =
      entry.type === "book" ? entry.width : scaledWidth(entry.object);
    const painted = entry.type === "peer" ? cursor + entry.object.x : cursor;
    obstacles.push({ left: painted, right: painted + width });
    cursor += width + SPINE_GAP_PX;
  }
  if (!candidateBox) return null;
  for (const obstacle of obstacles) {
    const intersection =
      Math.min(candidateBox.right, obstacle.right) -
      Math.max(candidateBox.left, obstacle.left);
    if (intersection > 2) {
      return objectError(
        "object_overlap",
        `That spot is already taken on the board: stand it beside the piece or book it would overlap by ${Math.round(intersection)} px.`,
      );
    }
  }
  return null;
}

/** The depth options a shelf's room allows, from the wall's own pure module. */
export function allowedDepths(
  shelf: Shelf,
  books: readonly Book[],
  objects: readonly ShelfObject[],
  moving: ShelfObject,
  anchorBookId: number | null,
  stackBases: readonly number[] = [],
): ShelfObjectDepth[] {
  return depthPlan({
    objects,
    moving,
    anchorBookId,
    roomPx: shelf.widthPx,
    bookWidths: books.map(bookWidthPx),
    stackBases,
  }).options;
}

function shelfOf(context: ShelfObjectContext, shelfId: number): Shelf {
  const shelf = context.shelves().find((candidate) => candidate.id === shelfId);
  if (!shelf) {
    throw objectError("shelf_not_found", "That shelf could not be found.");
  }
  return shelf;
}

/**
 * The anchor a depth may store, with the mock's own typed refusals. A board
 * object has no anchor; a behind/front one must name a book on this shelf.
 */
/**
 * The book a board object stands after. Only a board object has one; a book
 * lying in a pile is addressed by the pile's base, because the row item is the
 * pile. `null` means after the whole row.
 */
function checkBoardAfter(
  context: ShelfObjectContext,
  shelfId: number,
  depth: ShelfObjectDepth,
  afterBookId: number | null,
): number | null {
  if (depth !== "board") {
    if (afterBookId !== null) {
      throw objectError(
        "invalid_object_anchor",
        "Only a board object stands after a book.",
      );
    }
    return null;
  }
  if (afterBookId === null) return null;
  const book = context
    .books()
    .find((candidate) => candidate.id === afterBookId);
  if (!book || book.shelfId !== shelfId) {
    throw objectError(
      "invalid_object_anchor",
      "That book is not on the shelf the object is standing on.",
    );
  }
  const stack = context
    .stacks()
    .find((candidate) =>
      candidate.bands.some((band) => band.bookId === afterBookId),
    );
  return stack ? stack.stackId : afterBookId;
}

function checkAnchor(
  context: ShelfObjectContext,
  shelfId: number,
  depth: ShelfObjectDepth,
  anchorBookId: number | null,
): number | null {
  if (depth === "board") {
    if (anchorBookId !== null) {
      throw objectError(
        "invalid_object_anchor",
        "A board object stands on the board, not against a book.",
      );
    }
    return null;
  }
  if (anchorBookId === null) {
    throw objectError(
      "invalid_object_anchor",
      "That object needs a book to stand against.",
    );
  }
  const book = context
    .books()
    .find((candidate) => candidate.id === anchorBookId);
  if (!book || book.shelfId !== shelfId) {
    throw objectError(
      "invalid_object_anchor",
      "That book is not on the shelf the object is standing on.",
    );
  }
  if (depth === "top") {
    // On top names a pile's base, never a lone book: there is no painted top
    // face to rest on, and the SQL CHECK would refuse it too.
    const isBase = context
      .stacks()
      .some((stack) => stack.stackId === anchorBookId);
    if (!isBase) {
      throw objectError(
        "stack_not_found",
        "On top needs a stack: lay two books flat first.",
      );
    }
  }
  return anchorBookId;
}

/**
 * One object per anchor for `behind`/`front`: attaching over an occupied
 * depth bumps the earlier object onto the board, where it must fit. `top`
 * never comes here — a stack top holds many objects, and the newcomer is
 * refused rather than the occupant bumped (see {@link ensureTopClear}).
 */
function bumpOccupant(
  context: ShelfObjectContext,
  shelfId: number,
  depth: ShelfObjectDepth,
  anchorBookId: number | null,
  exceptId: number | null,
) {
  const occupant = context
    .objects()
    .find(
      (object) =>
        object.id !== exceptId &&
        object.shelfId === shelfId &&
        object.depth === depth &&
        object.bookId === anchorBookId,
    );
  if (!occupant) return;
  const shelf = shelfOf(context, shelfId);
  const { needed, free, fits } = boardRoomNumbers(
    shelf,
    booksOn(context, shelfId),
    objectsOn(context, shelfId),
    occupant,
    occupant.id,
  );
  if (!fits) {
    // The bump's own refusal, mirroring the core's bump error: the numbers
    // are the OCCUPANT's width, and the sentence says so.
    throw objectError(
      "shelf_full",
      `Standing here would push the ${occupant.kind} onto a full board: it needs ${needed} px and has ${free} px free.`,
    );
  }
  context.setObjects(
    context.objects().map((object) =>
      object.id === occupant.id
        ? {
            ...object,
            depth: "board",
            bookId: null,
            afterBookId: null,
            x: 0,
          }
        : object,
    ),
  );
}

/**
 * Whether a candidate on a stack top lands clear: beside every peer already
 * on that top, and inside the top book's surface.
 *
 * A stack top is the one depth that may hold many objects, so there is no
 * bump here — the newcomer is refused instead. Boxes are taken in stored-`x`
 * space: the candidate at `[candidateX, candidateX + candidateWidth]`, each
 * peer at `[x, x + scaledWidth]`. An intersection over the 2 px tolerance
 * refuses as an overlap, naming the peer. The surface extent is the top
 * band's box measured at the pile's reference yaw about its centre
 * (`centreX`, turn-independent by construction — see
 * `pileAnchorLeft`), so a candidate hanging more than 2 px past either end
 * refuses as full, naming the width it needs and the largest free segment
 * the extent still offers after the peer boxes. Overlap is reported first.
 * `ignoreId` is the moving/resizing object itself, whose own box does not
 * count against it.
 */
export function ensureTopClear(
  context: ShelfObjectContext,
  shelfId: number,
  anchorBookId: number,
  candidateKind: ShelfObjectKind,
  candidateWidth: number,
  candidateX: number,
  ignoreId?: number | null,
): void {
  const stack = context
    .stacks()
    .find((candidate) => candidate.stackId === anchorBookId);
  if (!stack || stack.bands.length === 0) {
    throw objectError(
      "stack_not_found",
      "On top needs a stack: lay two books flat first.",
    );
  }
  const byId = new Map(context.books().map((book) => [book.id, book]));
  const bands = [...stack.bands]
    .sort((a, b) => a.position - b.position)
    .map((band) => bandOf(byId.get(band.bookId), band));
  const top = bands[bands.length - 1];
  const centreX = top.dx - pileAnchorLeft(bands);
  const refRad = (PILE_REFERENCE_YAW_DEG * Math.PI) / 180;
  // The base stands on the mid-depth line: the band's length
  // foreshortened, not its painted bounding box.
  const halfRef = (top.width * Math.abs(Math.cos(refRad))) / 2;
  // Stored x is measured from the near-edge datum at the reference yaw,
  // so the painted extent in stored space shifts right by it.
  const datum = (top.depth / 2) * Math.sin(refRad);
  const extentLeft = centreX - halfRef + datum;
  const extentRight = centreX + halfRef + datum;

  const peerBoxes = objectsOn(context, shelfId)
    .filter(
      (object) =>
        object.depth === "top" &&
        object.bookId === anchorBookId &&
        object.id !== ignoreId,
    )
    .map((peer) => ({
      kind: peer.kind,
      left: peer.x,
      right: peer.x + scaledWidth(peer),
    }));
  const candidateLeft = candidateX;
  const candidateRight = candidateX + candidateWidth;
  for (const peer of peerBoxes) {
    const intersection =
      Math.min(candidateRight, peer.right) -
      Math.max(candidateLeft, peer.left);
    if (intersection > 2) {
      throw objectError(
        "object_top_overlap",
        `A ${candidateKind} on top would overlap the ${peer.kind} by ${Math.round(intersection)} px; set it beside it along the pile.`,
      );
    }
  }
  const overhangLeft = extentLeft - candidateLeft;
  const overhangRight = candidateRight - extentRight;
  if (overhangLeft > 2 || overhangRight > 2) {
    const clipped = peerBoxes
      .map((box) => ({
        left: Math.max(box.left, extentLeft),
        right: Math.min(box.right, extentRight),
      }))
      .filter((box) => box.right > box.left)
      .sort((a, b) => a.left - b.left);
    let largest = 0;
    let cursor = extentLeft;
    for (const box of clipped) {
      largest = Math.max(largest, box.left - cursor);
      cursor = Math.max(cursor, box.right);
    }
    largest = Math.max(largest, extentRight - cursor);
    const needs = Math.round(candidateWidth);
    const free = Math.floor(Math.max(0, largest));
    throw objectError(
      "object_top_full",
      `That pile top has no room left for a ${candidateKind}: it needs ${needs} px and has ${free} px free.`,
    );
  }
}

/** Every object on every shelf. */
export function listShelfObjects(context: ShelfObjectContext): ShelfObject[] {
  return context.objects().map((object) => ({ ...object }));
}

/**
 * The stored dressing for a placement, with the service's refusals: crop and
 * pan in range, a bounded data-URL picture, and a photo never stands empty.
 */
function checkedStyle(
  kind: ShelfObjectKind,
  style: ShelfObjectStyleInput | undefined,
): Omit<ShelfObject, "id" | "shelfId" | "kind" | "depth" | "bookId" | "afterBookId" | "x"> {
  // Whole pixels, as the core's INTEGER columns store them: the wire
  // rounds before it sends, and the mock mirrors that store here.
  const cropZoom = Math.round(style?.cropZoom ?? 100);
  const panX = Math.round(style?.panX ?? 50);
  const panY = Math.round(style?.panY ?? 50);
  const imageDataUrl = style?.imageDataUrl ?? null;
  const bad =
    cropZoom < 100 ||
    cropZoom > 220 ||
    panX < 0 ||
    panX > 100 ||
    panY < 0 ||
    panY > 100 ||
    (imageDataUrl !== null &&
      (imageDataUrl.length > 600_000 || !imageDataUrl.startsWith("data:image/"))) ||
    (kind === "photo" && !imageDataUrl);
  if (bad) {
    throw objectError(
      "invalid_object_picture",
      "That picture can't be framed: choose a smaller photo or a gentler crop.",
    );
  }
  return {
    printVariant: style?.printVariant ?? "current",
    finish: style?.finish ?? "black",
    mat: style?.mat ?? true,
    cropZoom,
    panX,
    panY,
    imageDataUrl,
  };
}

/** Stand a new object on a shelf at one depth. */
export function placeShelfObject(
  context: ShelfObjectContext,
  shelfId: number,
  kind: ShelfObjectKind,
  depth: ShelfObjectDepth,
  anchorBookId: number | null,
  x = 0,
  afterBookId: number | null = null,
  style?: ShelfObjectStyleInput,
): ShelfObject {
  const shelf = shelfOf(context, shelfId);
  const anchor = checkAnchor(context, shelfId, depth, anchorBookId);
  const after = checkBoardAfter(context, shelfId, depth, afterBookId);
  // A placement always stands at catalogue size; scale is set after.
  const scalePct = 100;
  if (depth === "board") {
    const refusal = boardObjectRefusal(
      shelf,
      booksOn(context, shelfId),
      objectsOn(context, shelfId),
      { kind, scalePct },
    );
    if (refusal) throw refusal;
    const paint = boardPaintRefusal(
      context,
      shelfId,
      { kind, scalePct },
      x,
      after,
    );
    if (paint) throw paint;
  } else if (depth === "top") {
    if (anchor !== null) {
      ensureTopClear(
        context,
        shelfId,
        anchor,
        kind,
        scaledWidth(kind, scalePct),
        x,
      );
    }
  } else {
    bumpOccupant(context, shelfId, depth, anchorBookId, null);
  }
  const object: ShelfObject = {
    id: context.nextId(),
    shelfId,
    kind,
    depth,
    bookId: anchor,
    afterBookId: after,
    // Anchored x is the offset from the anchor's left edge and may go
    // negative (a wide object centred on a narrow book); a board x is the
    // free offset from its seam seat. The wall clamps the painted box into
    // the case interior either way. Mirrors the core service.
    x,
    ...checkedStyle(kind, style),
    scalePct,
  };
  context.setObjects([...context.objects(), object]);
  return { ...object };
}

/**
 * Move an object to another depth, book or shelf. The target shelf's room,
 * anchor and peers rule the move, and the shelf change commits with the new
 * seat, mirroring the core's transaction.
 */
export function moveShelfObject(
  context: ShelfObjectContext,
  objectId: number,
  depth: ShelfObjectDepth,
  anchorBookId: number | null,
  x?: number,
  afterBookId: number | null = null,
  shelfId: number | null = null,
): ShelfObject {
  const current = context
    .objects()
    .find((object) => object.id === objectId);
  if (!current) {
    throw objectError(
      "shelf_object_not_found",
      "That shelf object could not be found.",
    );
  }
  const targetShelfId = shelfId ?? current.shelfId;
  const shelf = shelfOf(context, targetShelfId);
  const anchor = checkAnchor(context, targetShelfId, depth, anchorBookId);
  const after = checkBoardAfter(context, targetShelfId, depth, afterBookId);
  if (depth === "board") {
    const refusal = boardObjectRefusal(
      shelf,
      booksOn(context, targetShelfId),
      objectsOn(context, targetShelfId),
      current,
      objectId,
    );
    if (refusal) throw refusal;
    const resolvedX = x ?? (current.depth === "board" ? current.x : 0);
    const paint = boardPaintRefusal(
      context,
      targetShelfId,
      current,
      resolvedX,
      after,
      objectId,
    );
    if (paint) throw paint;
  } else if (depth === "top") {
    if (anchor !== null) {
      ensureTopClear(
        context,
        targetShelfId,
        anchor,
        current.kind,
        scaledWidth(current),
        x ?? current.x,
        objectId,
      );
    }
  } else {
    bumpOccupant(context, targetShelfId, depth, anchorBookId, objectId);
  }
  const next: ShelfObject = {
    ...current,
    shelfId: targetShelfId,
    depth,
    bookId: anchor,
    afterBookId: after,
    // Board: the free offset from the seam seat; no offset named keeps the
    // seat (or the offset it already stands at when staying on the board).
    x:
      anchor !== null
        ? (x ?? current.x)
        : (x ?? (current.depth === "board" ? current.x : 0)),
  };
  context.setObjects(
    context.objects().map((object) => (object.id === objectId ? next : object)),
  );
  return { ...next };
}

/** Re-dress a framed photo from its Edit picture page. */
export function updateShelfObjectPicture(
  context: ShelfObjectContext,
  objectId: number,
  style: ShelfObjectStyleInput,
): ShelfObject {
  const current = context
    .objects()
    .find((object) => object.id === objectId);
  if (!current) {
    throw objectError(
      "shelf_object_not_found",
      "That shelf object could not be found.",
    );
  }
  if (current.kind !== "photo") {
    throw objectError(
      "invalid_object_picture",
      "That picture can't be framed: choose a smaller photo or a gentler crop.",
    );
  }
  const next: ShelfObject = {
    ...current,
    ...checkedStyle(current.kind, style),
    printVariant: current.printVariant ?? "current",
  };
  context.setObjects(
    context.objects().map((object) => (object.id === objectId ? next : object)),
  );
  return { ...next };
}

/**
 * Set one object's uniform scale percent. A board object that outgrows
 * the shelf's room, or would paint over a neighbour at the seat it
 * already stands in, is refused with the numbers, exactly as a placement
 * is; a `behind`/`front` object spends no row width, so the range check is
 * all it needs; a `top` object is refused when its scaled box would overlap
 * a peer or overhang the top book's surface. Pose only: shelf, depth,
 * anchor and seat never move.
 */
export function resizeShelfObject(
  context: ShelfObjectContext,
  objectId: number,
  scalePct: number,
): ShelfObject {
  const pct = checkedScalePct(scalePct);
  const current = context
    .objects()
    .find((object) => object.id === objectId);
  if (!current) {
    throw objectError(
      "shelf_object_not_found",
      "That shelf object could not be found.",
    );
  }
  if (current.depth === "board") {
    const shelf = shelfOf(context, current.shelfId);
    const refusal = boardObjectRefusal(
      shelf,
      booksOn(context, current.shelfId),
      objectsOn(context, current.shelfId),
      { kind: current.kind, scalePct: pct },
      objectId,
    );
    if (refusal) throw refusal;
    const paint = boardPaintRefusal(
      context,
      current.shelfId,
      current,
      current.x,
      current.afterBookId ?? null,
      objectId,
      pct,
    );
    if (paint) throw paint;
  } else if (current.depth === "top" && current.bookId !== null) {
    ensureTopClear(
      context,
      current.shelfId,
      current.bookId,
      current.kind,
      scaledWidth(current.kind, pct),
      current.x,
      objectId,
    );
  }
  const next: ShelfObject = { ...current, scalePct: pct };
  context.setObjects(
    context.objects().map((object) => (object.id === objectId ? next : object)),
  );
  return { ...next };
}

/** Take one object off the shelf. */
export function removeShelfObject(
  context: ShelfObjectContext,
  objectId: number,
) {
  if (!context.objects().some((object) => object.id === objectId)) {
    throw objectError(
      "shelf_object_not_found",
      "That shelf object could not be found.",
    );
  }
  context.setObjects(context.objects().filter((object) => object.id !== objectId));
}
