import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  type SetStateAction,
} from "react";

import {
  isApiError,
  platform,
  type Book,
  type Shelf,
  type ShelfObject,
  type ShelfStack,
} from "../platform";
import { MAX_LEAN_DEGREES } from "./spine/dressing";
import { measureWithoutTransform } from "./domLayout";
import {
  clampFootOffset,
  type FootNeighbours,
  type FootShelf,
} from "./footPlacement";
import {
  readFootOffset,
  writeFootOffset,
  layoutPaintedSpan,
  FOOT_ZONE,
} from "./spine/footPaint";
import {
  captureSpineState,
  playFlip,
  type SpineSnapshot,
} from "./dragFlip";
import { moveBookInList } from "./placement";
import { leanUndo, moveUndo, stackUndo, type UndoEntry } from "./shelfUndo";
import { bookWidthPx, fits, freePx, neededPx, shelfUsedPx } from "./shelfRoom";
import { stackBoardFit } from "./stackBoardFit";
import {
  poseShelfLeans,
  previewSingleShelfLean,
  shelfBookPoses,
} from "./spine/shelfLeans";
import {
  STACK_DWELL_MS, STACK_TRAVEL_PX, bandAxisForTravel, bandPoseForAxis,
  bandPositionAt,
  peakLiftPx,
  planStackDrop,
  stackIntentFor,
  dwellSatisfied,
  noteDwell,
  rowItemInZone,
  wantsStack, type BandAxis,
  type DragSource,
  type StackIntent,
} from "./stackDrag";
import {
  measureShelfGeometry,
  type ShelfGeometry,
} from "./shelfGeometry";

/** A press held this long and released without travel is a long press. */
const HOLD_MS = 380;
/**
 * A still finger held this long lifts the book under it visually — before any
 * travel — so the lift is discoverable by touch, not only by moving. Visual
 * only: no text, no haptic, and a quicker tap still opens the book.
 */
export const PRESS_HOLD_MS = 200;
const DRAG_THRESHOLD = 8;
const EDGE_ZONE = 64;
const EDGE_MAX_SPEED = 9;
// The wall mounts a scroll window and reuses slot nodes. Geometry is measured
// only for the few mounted cases, so a lift never forces layout across the
// whole library.
export { SHELF_UNIT_PX } from "./window";

interface DragPreview {
  bookId: number;
  shelfId: number;
  index: number;
}

/** A foot drag: pose only, so it never lifts, reorders or changes a slot. */
interface FootGesture {
  book: Book;
  element: HTMLLIElement;
  strip: HTMLElement;
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  /** The offset when the finger went down. */
  startOffset: number;
  /** The span at offset 0, with no lean. */
  baseLeft: number;
  baseRight: number;
  neighbours: FootNeighbours;
  shelf: FootShelf;
  lo: number;
  hi: number;
  leaning: boolean;
  /** When the finger went down; a long hold without travel opens nothing. */
  pressedAt: number;
  active: boolean;
  cleanup: () => void;
}

/**
 * Three gestures share a spine, told apart as the pointer travels:
 *
 * - **foot**: the press landed in the bottom sliver, so `startFootDrag` owns it
 *   and none of this runs;
 * - **reorder**: a sideways drag, i.e. the peak upward travel stayed below
 *   `STACK_LIFT_PX`; the ordinary row preview and `moveBook` follow;
 * - **stack**: a deliberate vertical lift, or a release on another book's upper
 *   half. `stackDrag.planStackDrop` decides form / add / lift / reorder, and
 *   this gesture calls the stack command instead of `moveBook`.
 *
 * A drag is direct, like the prototype: the first real horizontal movement
 * lifts the book at once, with no hold. A still finger held past
 * PRESS_HOLD_MS lifts too (see the press timer in startPress), which locks
 * the wall's scroll before any travel — the hold-then-drag split that makes
 * vertical cross-shelf drags reachable, while an immediate vertical swipe
 * before any lift still belongs to the wall's scroll and a quick tap still
 * opens the book. Leaning lives in Edit mode.
 *
 * The reorder/stack distinction is checked on **release** from the gesture's
 * peak lift and the target's midline, never on a single frame, so a hand that
 * rises and then lowers onto the target still means "lay this down" and a
 * 24 px sideways nudge never does.
 */
interface DragGesture {
  book: Book;
  element: HTMLElement;
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  /** The highest point the finger reached, in client y (smaller is higher). */
  peakY: number;
  /** The source book's own layout top, in client y, with any lean suspended. */
  sourceTop: number;
  liftScrollY: number;
  sourceRect: DOMRect;
  sourceIndex: number;
  /** When the finger went down; used only to swallow a long press's click. */
  pressedAt: number;
  raf: number;
  lifted: boolean;
  /**
   * Every lift is now a direct drag; kept on the gesture because the stack
   * planner's grab-and-lay rule distinguishes it from a deliberate vertical
   * lift.
   */
  direct: boolean;
  movedPre: boolean;
  previewShelfId: number | null;
  previewIndex: number;
  /**
   * What the pointer carries: a standing spine, or a band already lying in a
   * pile. A band has no preview reorder and never forms a pile of its own.
   */
  source: DragSource;
  /** Where the lifted pile's own band row sits, for a band press. */
  sourceStackId: number | null;
  /** The press-hold lift timer; 0 once fired or cleared. */
  pressTimer: number;
  /** The still-finger lift paint is on the source element. */
  pressing: boolean;
  dwellKey: string | null; dwellSince: number; dwellTimer: number; // dwelled-over zone target
  cleanup: () => void;
}

interface LiftVisual {
  book: Book;
  /** The band's own stored pose, so the ghost paints the band it lifted. */
  band: ShelfStack["bands"][number] | null;
  left: number;
  top: number;
  width: number;
  height: number;
  returning: boolean;
  dx: number;
  dy: number;
}

export function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

interface UseShelfDragOptions {
  shelves: Shelf[] | null;
  books: Book[];
  booksRef: RefObject<Book[]>;
  /** The piles on the wall, so a drop can join one and a band can be lifted. */
  stacks: ShelfStack[];
  stacksRef: RefObject<ShelfStack[]>;
  /** The objects on the wall: a board object spends row width, so a pile
   * that would share its row must leave room for it. */
  objectsRef: RefObject<ShelfObject[]>;
  /** The wall is in Edit mode, so a drag poses instead of moving. */
  editModeRef: RefObject<boolean>;
  /** Paint a band's provisional turn/stagger in the pile that owns it. */
  onBandPreview: (
    preview: { bookId: number; yawDeg: number; dxPx: number } | null,
  ) => void;
  wallRef: RefObject<HTMLElement | null>;
  setBooks: Dispatch<SetStateAction<Book[]>>;
  /** Ask the wall to re-read every pile after a stack mutation. */
  refreshStacks: () => Promise<void>;
  /** Offer an inverse action to the wall's Undo ledger, once it committed. */
  onUndo?: (entry: UndoEntry) => void;
}

/** One stored band of a pile, or null when the book is not lying there. */
function stackBand(
  stacks: readonly ShelfStack[],
  stackId: number,
  bookId: number,
): ShelfStack["bands"][number] | null {
  const stack = stacks.find((candidate) => candidate.stackId === stackId);
  return stack?.bands.find((candidate) => candidate.bookId === bookId) ?? null;
}

/**
 * A spine's own box, without its lean. The drag ghost is placed from a
 * rectangle measured before it is lifted, and a leaning spine's transformed
 * bounding box is wider and offset from the spine the ghost must match.
 */
function ownRect(element: HTMLElement): DOMRect {
  return measureWithoutTransform(element, (rect) => rect);
}

/** The foot zone's screen bounds, on the book's own (unleaned) box. */
function footZone(element: HTMLElement): { bottom: number; height: number } {
  const rect = ownRect(element);
  return { bottom: rect.bottom, height: rect.height * FOOT_ZONE };
}

/** Is this pointer in the bottom sliver that places a foot? */
export function inFootZone(element: HTMLElement, y: number): boolean {
  const zone = footZone(element);
  return y >= zone.bottom - zone.height && y <= zone.bottom;
}

/**
 * The painted boxes either side of a book, for the foot clamp.
 *
 * `shelfGeometry` is deliberately layout-only, so this measures the neighbours'
 * painted spans itself: a leaning neighbour's rotated bounding box is wider
 * than its layout box, and that is the box a nudged foot must not cross. A
 * neighbour's own foot offset is part of where its paint is, so the neighbour
 * boxes include it; the dragged book's own span stays at offset 0, which is
 * what `clampFootOffset`'s arithmetic expects.
 */
function footNeighbours(
  strip: HTMLElement,
  bookId: number,
): {
  neighbours: FootNeighbours;
  shelf: FootShelf;
  baseLeft: number;
  baseRight: number;
} {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  const index = spines.findIndex(
    (spine) => Number(spine.dataset.bookId) === bookId,
  );
  const stripBox = strip.getBoundingClientRect();
  const shelf: FootShelf = {
    left: stripBox.left,
    right: stripBox.left + strip.clientWidth,
  };
  const neighbourSpan = (element: HTMLElement) =>
    layoutPaintedSpan(element, stripBox.left, stripBox.top, true);
  const ownSpan = (element: HTMLElement) =>
    layoutPaintedSpan(element, stripBox.left, stripBox.top);
  if (index < 0) {
    return { neighbours: {}, shelf, baseLeft: 0, baseRight: 0 };
  }
  const previous = index > 0 ? spines[index - 1] : null;
  const next = index < spines.length - 1 ? spines[index + 1] : null;
  const own = ownSpan(spines[index]);
  return {
    neighbours: {
      left: previous ? neighbourSpan(previous) : undefined,
      right: next ? neighbourSpan(next) : undefined,
    },
    shelf,
    baseLeft: own.left,
    baseRight: own.right,
  };
}

export function useShelfDrag({
  shelves,
  books,
  booksRef,
  stacks,
  stacksRef,
  objectsRef,
  editModeRef,
  onBandPreview,
  wallRef,
  setBooks,
  refreshStacks,
  onUndo,
}: UseShelfDragOptions) {
  const [preview, setPreview] = useState<DragPreview | null>(null);
  const [lift, setLift] = useState<LiftVisual | null>(null);
  /** A foot-placement drag is past its slop: the wall's dock stands down. */
  const [footActive, setFootActive] = useState(false);
  const [moveNotice, setMoveNotice] = useState<string | null>(null);
  const [footNotice, setFootNotice] = useState<string | null>(null);
  const ghostRef = useRef<HTMLDivElement>(null);
  const gestureRef = useRef<DragGesture | null>(null);
  const footRef = useRef<FootGesture | null>(null);
  const footNoticeTimer = useRef(0);
  const geometryRef = useRef<Map<number, ShelfGeometry>>(new Map());
  const flipRef = useRef<Map<number, SpineSnapshot> | null>(null);
  /** The row item outlined as a stack target during an ordinary drag. */
  const stackOutlineRef = useRef<HTMLElement | null>(null);
  /** The strip carrying the insertion marker, so it can be struck cleanly. */
  const insertionRef = useRef<HTMLElement | null>(null);
  const flipAnimationsRef = useRef(new WeakMap<HTMLElement, Animation>());
  const suppressClickRef = useRef(0);
  const shelvesRef = useRef<Shelf[]>(shelves ?? []);
  shelvesRef.current = shelves ?? [];
  stacksRef.current = stacks;

  const measureWall = useCallback(() => {
    geometryRef.current = measureShelfGeometry(
      wallRef.current,
      shelvesRef.current,
    );
  }, []);

  const captureSpines = useCallback(
    (shelfIds: Set<number>) =>
      captureSpineState(
        wallRef.current,
        shelfIds,
        flipAnimationsRef.current,
      ),
    [],
  );

  useLayoutEffect(() => {
    // The mounted row never reorders mid-drag, so the cached slot centres
    // stay truthful; re-measuring on a preview change keeps them fresh
    // across an edge-scroll that happened between pointer moves.
    if (preview && gestureRef.current?.lifted) measureWall();
  }, [preview, measureWall]);

  useLayoutEffect(() => {
    const before = flipRef.current;
    flipRef.current = null;
    playFlip(
      before,
      wallRef.current,
      flipAnimationsRef.current,
      prefersReducedMotion(),
    );
  }, [preview]);

  useEffect(() => {
    if (!lift) return;
    const refresh = () => {
      const gesture = gestureRef.current;
      if (!gesture?.lifted) return;
      measureWall();
      updateTarget(gesture);
    };
    window.addEventListener("scroll", refresh, { passive: true });
    window.addEventListener("resize", refresh);
    return () => {
      window.removeEventListener("scroll", refresh);
      window.removeEventListener("resize", refresh);
    };
  }, [lift, measureWall]);

  // Mid-drag the row never reorders: neighbours keep their exact layout box,
  // DOM order and margins from pointerdown to pointerup. The preview state
  // still tracks the would-be insertion index for the drop, and a zero-layout
  // insertion marker paints the seam; the committed move reorders at release.
  const displayBooks = books;

  /** Clear the still-finger press lift and its timer, whatever ended it. */
  function clearPressLift(gesture: {
    pressTimer: number;
    pressing: boolean;
    element: HTMLElement;
  }) {
    if (gesture.pressTimer) {
      window.clearTimeout(gesture.pressTimer);
      gesture.pressTimer = 0;
    }
    if (gesture.pressing) {
      gesture.element.classList.remove("is-pressing");
      gesture.pressing = false;
    }
  }

  /** Strike the insertion marker from whichever strip wears it. */
  function clearInsertionMarker() {
    const strip = insertionRef.current;
    if (!strip) return;
    strip.classList.remove("has-insertion-marker");
    strip.style.removeProperty("--insert-x");
    delete strip.dataset.insertionIndex;
    insertionRef.current = null;
  }

  /**
   * Paint the insertion seam for `index` on one shelf without moving any
   * book: a brass line on the strip at the seam's local x. The index counts
   * standing spines excluding the book being dragged, as `insertionIndex`
   * and the drop's `moveBookInList` both count it.
   */
  function showInsertionMarker(
    geometry: ShelfGeometry,
    shelfId: number,
    index: number,
    movingBookId: number,
  ) {
    const section = wallRef.current?.querySelector<HTMLElement>(
      `section[data-shelf-id="${shelfId}"]`,
    );
    const strip = section?.querySelector<HTMLElement>(".spines");
    if (!strip) return;
    if (insertionRef.current !== strip) clearInsertionMarker();
    const items = geometry.items.filter(
      (item) => !(item.kind === "spine" && item.bookId === movingBookId),
    );
    const spinesOnly = items.filter((item) => item.kind === "spine");
    const stripRect = strip.getBoundingClientRect();
    let seamClientX: number;
    if (spinesOnly.length === 0) {
      seamClientX = items[items.length - 1]?.right ?? stripRect.left;
    } else if (index >= spinesOnly.length) {
      seamClientX = items[items.length - 1]?.right ?? spinesOnly[spinesOnly.length - 1].right;
    } else {
      seamClientX = spinesOnly[index].left;
    }
    const localX = Math.max(
      0,
      Math.min(stripRect.width, seamClientX - stripRect.left),
    );
    strip.classList.add("has-insertion-marker");
    strip.style.setProperty("--insert-x", `${localX}px`);
    strip.dataset.insertionIndex = String(index);
    insertionRef.current = strip;
  }

  function updateGhost(gesture: DragGesture) {
    const ghost = ghostRef.current;
    if (!ghost) return;
    const dx = gesture.lastX - gesture.startX;
    const dy = gesture.lastY - gesture.startY;
    ghost.style.transform = `translate3d(${dx}px, ${dy - 8}px, 0) scale(1.04)`;
  }

  function shelfAtPoint(x: number, y: number): number | null {
    for (const [shelfId, geometry] of geometryRef.current) {
      if (
        x >= geometry.left &&
        x <= geometry.right &&
        y >= geometry.top &&
        y <= geometry.bottom
      ) {
        return shelfId;
      }
    }
    return null;
  }

  /** Insertion index for a pointer x, counting the other books to its left. */
  function insertionIndex(
    geometry: ShelfGeometry,
    bookId: number,
    x: number,
  ): number {
    let index = 0;
    for (const slot of geometry.slots) {
      if (slot.bookId === bookId) continue;
      if (x > slot.center) index += 1;
    }
    return index;
  }

  /**
   * The row item under a client x on a measured shelf, ignoring the book being
   * dragged. A live preview may have moved that book under the finger already;
   * it is never its own target. The painted `top`/`height` travel with the item
   * so the drop can tell "laid onto" (upper half) from "placed beside" (lower).
   */
  /** The bottom-first seam a finger points at inside one pile. */
  function stackSeam(
    geometry: ShelfGeometry,
    stackId: number,
    clientY: number,
    excludeBookId: number | null = null,
  ): number {
    const stack = stacksRef.current.find(
      (candidate) => candidate.stackId === stackId,
    );
    if (!stack) return 0;
    // A band's painted centre is its own box's middle. Bands are drawn
    // bottom-first from the board, so the centres sort bottom-first and the
    // seam is the count below the finger.
    const centres: number[] = [];
    for (const band of stack.bands) {
      if (band.bookId === excludeBookId) continue;
      const element = document.querySelector<HTMLElement>(
        `.v4-stack-item[data-book-id="${stackId}"] [data-testid="stack-band"][data-book-id="${band.bookId}"]`,
      );
      if (!element) continue;
      const box = element.getBoundingClientRect();
      centres.push(box.top + box.height / 2);
    }
    void geometry;
    return bandPositionAt(centres, clientY);
  }

  /** Whether a band's finger is still horizontally inside its own pile. */
  function withinPile(geometry: ShelfGeometry, stackId: number, x: number) {
    const pile = geometry.items.find(
      (item) => item.kind === "stack" && item.stackId === stackId,
    );
    return !!pile && x >= pile.left && x <= pile.right;
  }

  /**
   * The mounted shelf a lifted finger is over.
   *
   * A lift is allowed to rise above the row's spines — the hand has to clear
   * the book — but the finger must still be inside the **case**
   * (`[top, bottom]`). Dropping past the case's head or below its board
   * resolves to nothing and the book goes home, which is what dragging off the
   * shelf means.
   */
  function shelfForLift(x: number, y: number): number | null {
    let best: number | null = null;
    let bestDistance = Number.POSITIVE_INFINITY;
    for (const [shelfId, geometry] of geometryRef.current) {
      if (x < geometry.left || x > geometry.right) continue;
      if (y < geometry.top || y > geometry.bottom) continue;
      const centre = (geometry.top + geometry.bottom) / 2;
      const distance = Math.abs(y - centre);
      if (distance < bestDistance) {
        bestDistance = distance;
        best = shelfId;
      }
    }
    return best;
  }

  function updateTarget(gesture: DragGesture) {
    if (!gesture.lifted) return;
    const shelfId = shelfAtPoint(gesture.lastX, gesture.lastY);
    const moving = booksRef.current.find(
      (book) => book.id === gesture.book.id,
    );
    if (!moving) return;

    // Band preview stays suppressed; carrying over a book/pile outlines a restack.
    if (gesture.source.kind === "band") {
      clearInsertionMarker();
      if (gesture.previewShelfId !== null) {
        gesture.previewShelfId = null;
        setPreview(null);
      }
      const { plan, shelfId: planShelfId } = stackPlanFor(gesture);
      const outlineId =
        plan.action === "liftThenForm"
          ? plan.baseBookId
          : plan.action === "liftThenAdd"
            ? plan.stackId
            : null;
      if (outlineId !== null && planShelfId !== null) {
        showStackTarget(
          outlineId,
          stackFitRefusal(plan, planShelfId, gesture.book.id) !== null,
          gesture.lastX,
          gesture.lastY,
        );
      } else {
        clearStackOutline();
        setLeanHud(null);
      }
      return;
    }

    const targetShelf = shelfId
      ? shelvesRef.current.find((shelf) => shelf.id === shelfId)
      : undefined;
    const sameShelf = moving.shelfId === shelfId;
    const rowOnTarget = shelfId
      ? booksRef.current.filter(
          (book) => book.shelfId === shelfId && book.id !== moving.id,
        )
      : [];
    const geometry = shelfId ? geometryRef.current.get(shelfId) : undefined;
    // The stored width is a floor plan; the case can be narrower. Room is
    // what the board actually is, or the preview promises a drop the row
    // cannot paint inside the case.
    const roomOnTarget = targetShelf && geometry
      ? Math.min(targetShelf.widthPx, geometry.boardWidth)
      : targetShelf?.widthPx;
    const full =
      !!targetShelf &&
      roomOnTarget !== undefined &&
      !sameShelf &&
      !fits(
        roomOnTarget,
        rowOnTarget.length,
        shelfUsedPx(rowOnTarget),
        bookWidthPx(moving),
      );

    if (shelfId === null || full || !geometry) {
      clearStackOutline();
      clearInsertionMarker();
      setLeanHud(null);
      if (gesture.previewShelfId !== null) {
        gesture.previewShelfId = null;
        gesture.previewIndex = gesture.sourceIndex;
        setPreview(null);
      }
      return;
    }

    // Zone candidate once risen a little or dwelled; sideways carry reorders.
    const zoneTarget = rowItemInZone(
      geometry.items,
      gesture.lastX,
      gesture.lastY,
      moving.id,
    );
    const dwelled = noteDwell(gesture, zoneTarget, performance.now());
    if (zoneTarget && !dwelled) {
      // Stationary fingers fire no moves: re-run targeting at dwell maturity.
      window.clearTimeout(gesture.dwellTimer);
      const fireDwell = () => { gesture.dwellTimer = 0; if (gestureRef.current !== gesture || !gesture.lifted) return; updateTarget(gesture); if (gesture.dwellKey) gesture.dwellTimer = window.setTimeout(fireDwell, 140); };
      gesture.dwellTimer = window.setTimeout(fireDwell, Math.max(0, STACK_DWELL_MS - (performance.now() - gesture.dwellSince)) + 8);
    }
    if (
      zoneTarget &&
      (peakLiftPx(gesture.startY, gesture.peakY) >= STACK_TRAVEL_PX || dwelled)
    ) {
      const { plan, shelfId: planShelfId } = stackPlanFor(gesture);
      if (
        planShelfId === shelfId &&
        (plan.action === "form" || plan.action === "add")
      ) {
        clearInsertionMarker();
        showStackTarget(
          plan.action === "form" ? plan.baseBookId : plan.stackId,
          stackFitRefusal(plan, shelfId, gesture.book.id) !== null,
          gesture.lastX,
          gesture.lastY,
        );
        if (gesture.previewShelfId !== null) {
          gesture.previewShelfId = null;
          gesture.previewIndex = gesture.sourceIndex;
          setPreview(null);
        }
        return;
      }
    }
    clearStackOutline();
    setLeanHud(null);

    const index = insertionIndex(geometry, gesture.book.id, gesture.lastX);
    // The marker paints on every move (a strip re-render can wipe it); the
    // preview state only changes when the seam itself changes.
    showInsertionMarker(geometry, shelfId, index, gesture.book.id);
    if (
      gesture.previewShelfId === shelfId &&
      gesture.previewIndex === index
    ) {
      return;
    }
    gesture.previewShelfId = shelfId;
    gesture.previewIndex = index;
    setPreview({ bookId: moving.id, shelfId, index });
  }

  function beginLift(gesture: DragGesture, direct = false) {
    if (gesture.lifted) return;
    clearPressLift(gesture);
    gesture.direct = direct;
    measureWall();
    const rect = ownRect(gesture.element);
    const shelfBooks = booksRef.current
      .filter((book) => book.shelfId === gesture.book.shelfId)
      .sort((left, right) => (left.slotIndex ?? 0) - (right.slotIndex ?? 0));
    const sourceIndex = Math.max(
      0,
      shelfBooks.findIndex((book) => book.id === gesture.book.id),
    );
    gesture.lifted = true;
    gesture.sourceRect = rect;
    gesture.sourceIndex = sourceIndex;
    gesture.previewShelfId = gesture.book.shelfId;
    gesture.previewIndex = sourceIndex;
    gesture.liftScrollY = window.scrollY;
    // `rect` is the book's own box without its lean, so the ghost matches the
    // spine it lifts. The foot offset is part of the book's pose, so it is
    // carried into the ghost's placement: lifting a nudged book must not make
    // the ghost jump back to the un-nudged position.
    const foot = readFootOffset(gesture.element);
    const sourceBand =
      gesture.source.kind === "band"
        ? stackBand(stacksRef.current, gesture.source.stackId, gesture.book.id)
        : null;
    setLift({
      book: gesture.book,
      band: sourceBand,
      left: rect.left + foot,
      top: rect.top,
      width: rect.width,
      height: rect.height,
      returning: false,
      dx: 0,
      dy: 0,
    });
    setPreview(
      gesture.book.shelfId === null || gesture.source.kind === "band"
        ? null
        : {
            bookId: gesture.book.id,
            shelfId: gesture.book.shelfId,
            index: sourceIndex,
          },
    );
    document.documentElement.classList.add("is-book-dragging");
    if (navigator.vibrate) {
      try {
        navigator.vibrate(8);
      } catch {
        // Vibration is a nicety, not a requirement.
      }
    }

    const step = () => {
      const current = gestureRef.current;
      if (!current?.lifted) return;
      const height = window.innerHeight;
      const y = Math.max(0, Math.min(height, current.lastY));
      let dy = 0;
      if (y < EDGE_ZONE) {
        dy = -EDGE_MAX_SPEED * (1 - y / EDGE_ZONE);
      } else if (y > height - EDGE_ZONE) {
        dy = EDGE_MAX_SPEED * ((y - (height - EDGE_ZONE)) / EDGE_ZONE);
      }
      if (dy !== 0) {
        const before = window.scrollY;
        window.scrollBy(0, dy);
        if (window.scrollY !== before) {
          measureWall();
          updateTarget(current);
        }
      }
      current.raf = window.requestAnimationFrame(step);
    };
    gesture.raf = window.requestAnimationFrame(step);
  }

  function returnBook(gesture: DragGesture) {
    clearStackOutline();
    clearInsertionMarker();
    setLeanHud(null);
    const reduced = prefersReducedMotion();
    // Capture what the reader is looking at before the preview disappears, so
    // the row slides home instead of snapping to its old leans.
    if (gesture.previewShelfId !== null) {
      const affected = new Set<number>();
      if (gesture.book.shelfId !== null) affected.add(gesture.book.shelfId);
      affected.add(gesture.previewShelfId);
      flipRef.current = captureSpines(affected);
    }
    const scrollDelta = window.scrollY - gesture.liftScrollY;
    setPreview(null);
    setLift((current) =>
      current
        ? {
            ...current,
            returning: true,
            dx: 0,
            dy: -scrollDelta,
          }
        : current,
    );
    window.setTimeout(() => setLift(null), reduced ? 0 : 190);
  }

  /** Clear the lift and ghost after a stack command, with no return trip. */
  function settleStack(gesture: DragGesture) {
    clearStackOutline();
    clearInsertionMarker();
    setLeanHud(null);
    setPreview(null);
    setLift(null);
    document.documentElement.classList.remove("is-book-dragging");
    window.cancelAnimationFrame(gesture.raf);
  }

  /** Run one stack command, then re-read the wall's piles. */
  async function commitStack(
    gesture: DragGesture,
    run: () => Promise<unknown>,
    undo?: { bookIds: number[]; label: string },
    onCommitted?: () => void,
  ) {
    const beforeStacks = stacksRef.current;
    settleStack(gesture);
    setMoveNotice(null);
    try {
      await run();
      await refreshStacks();
      onCommitted?.();
      if (undo) onUndo?.(stackUndo(beforeStacks, undo.bookIds, undo.label));
    } catch (error) {
      // A refused mutation changed nothing in storage, and no stack command
      // touches the books list optimistically; re-read so the shelf tells the
      // truth and say what the refusal was, with its numbers.
      await refreshStacks().catch(() => {});
      setMoveNotice(
        isApiError(error)
          ? error.message
          : "That book could not be stacked. Please try again.",
      );
    }
  }

  function commitMove(
    gesture: DragGesture,
    shelfId: number,
    index: number,
  ) {
    const previousBooks = booksRef.current;
    const undoBooks = previousBooks.filter(
      (book) =>
        book.shelfId === gesture.book.shelfId || book.shelfId === shelfId,
    );
    const nextBooks = moveBookInList(
      previousBooks,
      shelvesRef.current,
      gesture.book.id,
      shelfId,
      index,
    );
    // The drop must not snap: capture the row the reader is looking at, so the
    // committed order settles from the preview position rather than jumping.
    const affected = new Set<number>();
    if (gesture.book.shelfId !== null) affected.add(gesture.book.shelfId);
    if (gesture.previewShelfId !== null) affected.add(gesture.previewShelfId);
    affected.add(shelfId);
    flipRef.current = captureSpines(affected);
    // Paint the result immediately. Waiting for the command used to leave the
    // old ghost and preview on screen, so a second quick drag could start
    // against stale geometry and its result could overwrite the first move.
    setBooks(nextBooks);
    clearStackOutline();
    clearInsertionMarker();
    setLeanHud(null);
    setPreview(null);
    setLift(null);
    setMoveNotice(null);
    platform
      .moveBook(gesture.book.id, shelfId, index)
      .then(() => onUndo?.(moveUndo(undoBooks)))
      .catch((error) => {
        setBooks(previousBooks);
        setMoveNotice(
          isApiError(error)
            ? error.message
            : "That book could not be moved. Please try again.",
        );
      });
  }

  /**
   * The stack plan for this pointer's drop, with the shelf it resolved to.
   * Decided from the **peak** lift and the source's own head, or from a drag
   * that rose and released on a target's upper half (the grab-and-lay path), so
   * a book raised clear then lowered onto a neighbour is "laid down" while a
   * sideways nudge — even one that rises to a taller neighbour's head — stays
   * a reorder.
   */
  function stackPlanFor(gesture: DragGesture): {
    plan: ReturnType<typeof planStackDrop>;
    shelfId: number | null;
  } {
    // Lifted/band fingers resolve shelf from x; plain drags from y (leaving = home).
    const lifted = wantsStack(
      gesture.startY,
      gesture.peakY,
      gesture.sourceTop,
    );
    const shelfId =
      gesture.source.kind === "band" || lifted
        ? shelfForLift(gesture.lastX, gesture.lastY) ??
          shelfAtPoint(gesture.lastX, gesture.lastY)
        : shelfAtPoint(gesture.lastX, gesture.lastY);
    const geometry = shelfId ? geometryRef.current.get(shelfId) : undefined;

    if (gesture.source.kind === "band") {
      const sourceStackId = gesture.source.stackId;
      // A band reorders/places inside its pile, stands up leaving it, or
      // restacks onto a book/pile in its zone (travel direction decides
      // place vs reorder inside the span).
      const withinSourceSpan =
        !!geometry &&
        withinPile(geometry, sourceStackId, gesture.lastX);
      const target = geometry
        ? rowItemInZone(
            geometry.items,
            gesture.lastX,
            gesture.lastY,
            gesture.book.id,
          )
        : null;
      const position =
        geometry && withinSourceSpan
          ? stackSeam(
              geometry,
              sourceStackId,
              gesture.lastY,
              gesture.book.id,
            )
          : geometry && target?.kind === "stack"
            ? stackSeam(
                geometry,
                target.stackId ?? target.bookId,
                gesture.lastY,
                gesture.book.id,
              )
            : 0;
      const sameShelf = gesture.book.shelfId !== null && gesture.book.shelfId === shelfId;
      // A place only staggers the band; its stored turn must survive, so the
      // committed `poseStackBand` reads the yaw the pile currently paints.
      const band = stackBand(
        stacksRef.current,
        sourceStackId,
        gesture.book.id,
      );
      return {
        plan: planStackDrop({
          source: gesture.source,
          target,
          stackIntent: lifted ? "lift" : "none",
          position,
          withinSourceSpan,
          sameShelf,
          clientY: gesture.lastY,
          travel: {
            dx: gesture.lastX - gesture.startX,
            dy: gesture.lastY - gesture.startY,
          },
          bandYawDeg: band?.yawDeg,
        }),
        shelfId,
      };
    }

    if (!geometry || !shelfId) {
      return { plan: { action: "none" }, shelfId: null };
    }
    const target = rowItemInZone(
      geometry.items,
      gesture.lastX,
      gesture.lastY,
      gesture.book.id,
    );
    const sameShelf =
      gesture.book.shelfId !== null && gesture.book.shelfId === shelfId;
    const position =
      target?.kind === "stack"
        ? stackSeam(geometry, target.stackId ?? target.bookId, gesture.lastY)
        : 0;
    // Zone-resolved; intent = rise, grab-and-lay rise, or dwell.
    const intent: StackIntent = stackIntentFor({
      startY: gesture.startY,
      peakY: gesture.peakY,
      sourceTop: gesture.sourceTop,
      releaseY: gesture.lastY,
      target,
      direct: gesture.direct,
      dwelled: dwellSatisfied(gesture, target, performance.now()),
    });
    return {
      plan: planStackDrop({
        source: gesture.source,
        target,
        stackIntent: intent,
        position,
        withinSourceSpan: false,
        sameShelf,
        clientY: gesture.lastY,
      }),
      shelfId,
    };
  }

  /**
   * Why a pile the drawn case cannot paint must refuse, with its numbers,
   * or null when it fits (or the plan forms no pile). The service measures
   * the stored floor plan; the case is what the reader sees. Shared by the
   * commit and by the mid-drag candidate feedback, so "No room to stack
   * here" is promised exactly when the drop would refuse.
   */
  function stackFitRefusal(
    plan: ReturnType<typeof planStackDrop>,
    shelfId: number | null,
    movingBookId: number,
  ) {
    if (
      shelfId === null ||
      (plan.action !== "form" &&
        plan.action !== "add" &&
        plan.action !== "liftThenForm" &&
        plan.action !== "liftThenAdd")
    ) {
      return null;
    }
    const geometry = geometryRef.current.get(shelfId);
    if (!geometry) return null;
    const shelf = shelvesRef.current.find(
      (candidate) => candidate.id === shelfId,
    );
    const boardPx = Math.min(
      geometry.boardWidth,
      shelf?.widthPx ?? geometry.boardWidth,
    );
    const fit = stackBoardFit({
      plan,
      movingBookId,
      shelfId,
      boardPx,
      books: booksRef.current,
      stacks: stacksRef.current,
      objects: objectsRef.current,
    });
    return fit && !fit.fits ? fit : null;
  }

  /** Commit whatever `stackPlanFor` decided. Returns whether it did. */
  function commitStackPlan(gesture: DragGesture): boolean {
    const { plan, shelfId } = stackPlanFor(gesture);
    if (plan.action === "none") return false;
    const fit = stackFitRefusal(plan, shelfId, gesture.book.id);
    if (fit) {
      settleStack(gesture);
      setMoveNotice(
        `That shelf has no room left: it needs ${fit.neededPx} px and has ${fit.freePx} px free.`,
      );
      return true;
    }
    switch (plan.action) {
      case "form": {
        const base = booksRef.current.find((book) => book.id === plan.baseBookId);
        if (!base) return false;
        // The lifted book lands on top of the target, so the target is the
        // base. A pile is bottom-first: [target, moved].
        void commitStack(gesture, () => platform.formStack([base.id, gesture.book.id]), { bookIds: [base.id, gesture.book.id], label: "Stacked a book" });
        return true;
      }
      case "add":
        void commitStack(gesture, () => platform.addToStack(gesture.book.id, plan.stackId, Math.max(0, plan.position)), { bookIds: [plan.stackId, gesture.book.id], label: "Stacked a book" });
        return true;
      case "lift":
        void commitStack(gesture, () => platform.liftStackBand(plan.bookId), { bookIds: [plan.bookId], label: "Stood a book up" });
        return true;
      case "liftThenForm":
        // The grab-and-lay path for a band: stand it up, then lay it onto the
        // book under the finger as one pile. Storage has no direct
        // band-to-standing-book command; the two commands compose it, and the
        // band ends lying on the book the reader dropped it on.
        void commitStack(gesture, async () => { await platform.liftStackBand(plan.bookId); await platform.formStack([plan.baseBookId, plan.bookId]); }, { bookIds: [plan.bookId, plan.baseBookId], label: "Stacked a book" });
        return true;
      case "liftThenAdd":
        // Restack: lift out first (a bare add refuses an already-stacked book).
        void commitStack(gesture, async () => { await platform.liftStackBand(plan.bookId); await platform.addToStack(plan.bookId, plan.stackId, Math.max(0, plan.position)); }, { bookIds: [plan.stackId, plan.bookId], label: "Stacked a book" });
        return true;
      case "place": {
        // Optimistic paint: the band keeps its pose in place while the command
        // runs, so the finger's release reads as the pose landing. The
        // command's own limits (yaw ±45°, dx ±80 px, dz ±160 px) and the pile
        // room re-check refuse; a refusal re-reads the wall so the shelf tells
        // the truth, and the notice says what was refused.
        void commitStack(gesture, () => platform.poseStackBand(plan.bookId, plan.yawDeg, plan.dxPx, stackBand(stacksRef.current, plan.stackId, plan.bookId)?.dzPx ?? 0), { bookIds: [plan.bookId], label: "Turned a band" });
        return true;
      }
      case "reorder":
        void commitStack(gesture, () => platform.moveStackBand(gesture.book.id, Math.max(0, plan.position)), { bookIds: [gesture.book.id], label: "Reordered a pile" });
        return true;
    }
  }

  function handlePointerMove(event: PointerEvent) {
    const gesture = gestureRef.current;
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    gesture.lastX = event.clientX;
    gesture.lastY = event.clientY;
    gesture.peakY = Math.min(gesture.peakY, event.clientY);
    if (!gesture.lifted) {
      const dx = event.clientX - gesture.startX;
      const dy = event.clientY - gesture.startY;
      const distance = Math.hypot(dx, dy);
      const passedSlop = distance > DRAG_THRESHOLD;
      if (passedSlop) {
        gesture.movedPre = true;
        clearPressLift(gesture);
      }
      // Direct lift: a mostly sideways drag moves the book on the first real
      // movement, with no hold. A rising drag lifts too — picking a book up
      // starts by going up, not sideways, and requiring a sideways first
      // move made the deliberate lift unreachable on a real finger (the
      // harness always nudged sideways first, hiding it). Lifting at the
      // slop lets the non-passive touchmove listener cancel the scroll
      // takeover `pan-y` would otherwise claim. A downward swipe still
      // belongs to the wall's scroll, and a tap opens the book.
      const rising = dy < 0 && Math.abs(dy) >= Math.abs(dx);
      if (passedSlop && (Math.abs(dx) > Math.abs(dy) || rising)) {
        beginLift(gesture, true);
      }
      if (!gesture.lifted) return;
    }
    if (event.cancelable) event.preventDefault();
    updateGhost(gesture);
    updateTarget(gesture);
  }

  function handlePointerUp(event: PointerEvent) {
    const gesture = gestureRef.current;
    if (!gesture) return;
    if (event.type !== "pointercancel" && event.pointerId !== gesture.pointerId) {
      return;
    }
    clearPressLift(gesture);
    gesture.cleanup();
    gestureRef.current = null;
    window.cancelAnimationFrame(gesture.raf);
    document.documentElement.classList.remove("is-book-dragging");

    if (!gesture.lifted) {
      const distance = Math.hypot(
        gesture.lastX - gesture.startX,
        gesture.lastY - gesture.startY,
      );
      // A long hold with no travel is not a tap: it must open nothing. The
      // drag's own click is suppressed the same way.
      const held = performance.now() - gesture.pressedAt >= HOLD_MS;
      if (gesture.movedPre || distance > DRAG_THRESHOLD || held) {
        suppressClickRef.current = performance.now() + 500;
      }
      return;
    }

    if (event.cancelable) event.preventDefault();
    suppressClickRef.current = performance.now() + 700;
    if (event.type === "pointercancel") {
      returnBook(gesture);
      return;
    }

    // The stack gesture is decided first: a deliberate lift over a neighbour
    // forms a pile, and a band dropped off its pile stands up. Only when it
    // says "none" does the ordinary move run.
    if (commitStackPlan(gesture)) return;

    const shelfId = shelfAtPoint(gesture.lastX, gesture.lastY);
    const moving = booksRef.current.find(
      (book) => book.id === gesture.book.id,
    );
    const targetShelf = shelfId
      ? shelvesRef.current.find((shelf) => shelf.id === shelfId)
      : undefined;
    const geometry = shelfId ? geometryRef.current.get(shelfId) : undefined;
    if (!moving || !shelfId || !targetShelf || !geometry) {
      returnBook(gesture);
      return;
    }
    const sameShelf = moving.shelfId === shelfId;
    const rowOnTarget = booksRef.current.filter(
      (book) => book.shelfId === shelfId && book.id !== moving.id,
    );
    if (!sameShelf) {
      // An anchored object describes this book on this shelf; carrying the
      // book to another shelf would strand the object (or silently move
      // it). Refuse here, naming the object — core and the mock refuse the
      // same move, so no surface can strand one. Objects move only in Edit.
      const anchored = objectsRef.current?.find(
        (object) => object.bookId === moving.id && object.depth !== "board",
      );
      if (anchored) {
        setMoveNotice(
          `The ${anchored.kind} stands against that book on this shelf — move it in Edit first.`,
        );
        returnBook(gesture);
        return;
      }
      const used = shelfUsedPx(rowOnTarget);
      const width = bookWidthPx(moving);
      const room = Math.min(targetShelf.widthPx, geometry.boardWidth);
      if (!fits(room, rowOnTarget.length, used, width)) {
        setMoveNotice(
          `That shelf has no room left: it needs ${neededPx(rowOnTarget.length, width)} px and has ${freePx(room, used)} px free.`,
        );
        returnBook(gesture);
        return;
      }
    }
    // The preview is what the user is aiming at, so commit exactly there.
    // Only fall back to a fresh hit test if the pointer ended on a different
    // shelf from the one the preview was showing.
    const index =
      gesture.previewShelfId === shelfId
        ? gesture.previewIndex
        : insertionIndex(geometry, moving.id, gesture.lastX);
    commitMove(gesture, shelfId, index);
  }

  /**
   * A foot drag: the reader has grabbed the bottom sliver of a spine. It moves
   * the book's paint along the board (`--foot`), never its slot or the row's
   * order, and it never lifts a ghost. The seam is clamped against the
   * neighbours' *painted* boxes, so a leaning neighbour's head counts.
   */
  function startFootPress(
    book: Book,
    element: HTMLLIElement,
    event: ReactPointerEvent<HTMLLIElement>,
  ) {
    const strip = element.closest<HTMLElement>(".spines");
    if (!strip) return;
    const startOffset = readFootOffset(element);
    const { neighbours, shelf, baseLeft, baseRight } = footNeighbours(
      strip,
      book.id,
    );
    const leaning = Math.abs(Number.parseFloat(
      getComputedStyle(element).getPropertyValue("--lean") || "0",
    )) > 0.01;
    const gesture: FootGesture = {
      book,
      element,
      strip,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      startOffset,
      baseLeft,
      baseRight,
      neighbours,
      shelf,
      lo: 0,
      hi: 0,
      leaning,
      pressedAt: performance.now(),
      active: false,
      cleanup: () => {},
    };
    const savedTransition = element.style.transition;

    const onMove = (next: PointerEvent) => {
      if (next.pointerId !== gesture.pointerId) return;
      gesture.lastX = next.clientX;
      gesture.lastY = next.clientY;
      const dx = next.clientX - gesture.startX;
      const dy = next.clientY - gesture.startY;
      if (!gesture.active) {
        // Only a deliberate sideways gesture places a foot; a vertical swipe
        // still belongs to the wall's scroll.
        if (Math.abs(dx) < DRAG_THRESHOLD || Math.abs(dx) <= Math.abs(dy)) {
          return;
        }
        gesture.active = true;
        setFootActive(true);
        // The foot drag itself must not animate, and reduced motion is the
        // same rule: suspend the spine's transform transition for the drag.
        element.style.transition = "none";
        document.documentElement.classList.add("is-placing-foot");
      }
      if (next.cancelable) next.preventDefault();
      const clamp = clampFootOffset(
        {
          span: { left: gesture.baseLeft, right: gesture.baseRight },
          leaning: gesture.leaning,
        },
        gesture.neighbours,
        gesture.shelf,
        gesture.startOffset + dx,
      );
      gesture.lo = clamp.lo;
      gesture.hi = clamp.hi;
      // Move the paint only. The reason for a clamped drag is shown once, on
      // release: re-rendering the wall on every pointermove to rewrite the
      // live numbers would cost more than it tells the reader.
      writeFootOffset(element, clamp.offset);
    };

    const clampFootMessage = (refusal: string | null) => {
      window.clearTimeout(footNoticeTimer.current);
      footNoticeTimer.current = window.setTimeout(() => {
        setFootNotice(refusal);
      }, 0);
    };
    const onUp = (next: PointerEvent) => {
      if (next.type !== "pointercancel" && next.pointerId !== gesture.pointerId) {
        return;
      }
      gesture.cleanup();
      footRef.current = null;
      setFootActive(false);
      document.documentElement.classList.remove("is-placing-foot");
      element.style.transition = savedTransition;
      if (!gesture.active) {
        // A long hold in the foot zone is still a long press: no detail.
        if (performance.now() - gesture.pressedAt >= HOLD_MS) {
          suppressClickRef.current = performance.now() + 500;
        }
        return;
      }
      if (next.cancelable) next.preventDefault();
      suppressClickRef.current = performance.now() + 700;
      if (next.type === "pointercancel") {
        // The gesture was taken away (scroll takeover, a system edge). Put the
        // book back where it was rather than committing a half drag.
        writeFootOffset(element, gesture.startOffset);
        setFootNotice(null);
        return;
      }
      const clamp = clampFootOffset(
        {
          span: { left: gesture.baseLeft, right: gesture.baseRight },
          leaning: gesture.leaning,
        },
        gesture.neighbours,
        gesture.shelf,
        gesture.startOffset + (gesture.lastX - gesture.startX),
      );
      writeFootOffset(element, clamp.offset);
      // Commit the pose into the book's state: one write at the end of the
      // gesture, not one per frame. Ticket 04 persists this field; until then
      // it is the optional `footOffset` on the row's book.
      const nextOffset = clamp.offset;
      setBooks((current) =>
        current.map((candidate) =>
          candidate.id === book.id
            ? { ...candidate, footOffset: nextOffset }
            : candidate,
        ),
      );
      // One write at the end of the gesture. A failure leaves the local pose
      // in place and says so: the shelf can still draw it and the next drag
      // will retry.
      void platform
        .setBookFootOffset(book.id, nextOffset)
        .catch((error) =>
          clampFootMessage(
            isApiError(error)
              ? error.message
              : "The foot could not be saved just now.",
          ),
        );
      clampFootMessage(clamp.refusal);
    };

    const onTouchMove = (next: TouchEvent) => {
      if (gesture.active && next.cancelable) next.preventDefault();
    };
    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    window.addEventListener("touchmove", onTouchMove, { passive: false });
    gesture.cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      window.removeEventListener("touchmove", onTouchMove);
    };
    footRef.current = gesture;
  }

  /**
   * Find the pile a pressed band lies in, from the DOM. A band is a `g` inside
   * a `.v4-stack-item`, and its base book id is the pile's id.
   */
  function stackOfBand(element: Element): number | null {
    const pile = element.closest<HTMLElement>(".v4-stack-item");
    return pile ? Number(pile.dataset.bookId) : null;
  }

  /** 1° per 6 px: a ±10° lean is a ~60 px drag, inside a spine's width. */
  const LEAN_DEG_PER_PX = 1 / 6;

  interface LeanGesture {
    book: Book;
    element: HTMLElement;
    stackId: number | null;
    pointerId: number;
    startX: number;
    startY: number;
    lastX: number;
    lastY: number;
    pressedAt: number;
    /** The press-hold lift timer; 0 once fired or cleared. */
    pressTimer: number;
    /** The still-finger lift paint is on the source element. */
    pressing: boolean;
    travelled: boolean;
    strip: HTMLElement | null;
    poses: ReturnType<typeof shelfBookPoses>;
    baseLean: number;
    baseYaw: number;
    baseDx: number;
    baseDz: number; bandAxis: BandAxis | null;
    applied: number;
    wanted: number;
    yaw: number;
    dx: number;
    cleanup: () => void;
    release: () => void;
  }
  const leanGestureRef = useRef<LeanGesture | null>(null);
  const [editHud, setLeanHud] = useState<{
    text: string;
    x: number;
    y: number;
    refused?: boolean;
  } | null>(null);

  function clearStackOutline() {
    if (stackOutlineRef.current) {
      stackOutlineRef.current.classList.remove("is-stack-target");
      stackOutlineRef.current = null;
    }
  }

  /**
   * Paint the stack candidate under the finger: brass outline on the target
   * row item and the finger pill ("Let go to stack", or the salmon refusal
   * when the drawn board cannot paint the pile). Callers suppress the
   * reorder preview while a candidate is painted.
   */
  function showStackTarget(
    targetBookId: number,
    refused: boolean,
    x: number,
    y: number,
  ) {
    const element = wallRef.current?.querySelector<HTMLElement>(
      `.spine[data-book-id="${targetBookId}"], .v4-stack-item[data-book-id="${targetBookId}"]`,
    );
    if (element) {
      if (stackOutlineRef.current !== element) {
        clearStackOutline();
        stackOutlineRef.current = element;
      }
      // Re-applied on every candidate move: a React re-render of the row
      // can rewrite the spine's className and wipe the outline mid-drag.
      element.classList.add("is-stack-target");
    }
    setLeanHud({
      text: refused ? "No room to stack here" : "Let go to stack",
      x,
      y: y - 18,
      refused,
    });
  }

  function startLeanPress(
    book: Book,
    element: HTMLElement,
    stackId: number | null,
    event: ReactPointerEvent<Element>,
  ) {
    const strip = element.closest<HTMLElement>(".v4-books");
    const stack =
      stackId === null
        ? null
        : stacksRef.current.find((candidate) => candidate.stackId === stackId);
    const band = stack?.bands.find((candidate) => candidate.bookId === book.id);
    const gesture: LeanGesture = {
      book,
      element,
      stackId,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      pressedAt: performance.now(),
      pressTimer: 0,
      pressing: false,
      travelled: false,
      strip,
      poses: shelfBookPoses(booksRef.current),
      baseLean: book.leanDeg ?? 0,
      baseYaw: band?.yawDeg ?? 0,
      baseDx: band?.dxPx ?? 0,
      baseDz: band?.dzPx ?? 0, bandAxis: null,
      applied: book.leanDeg ?? 0,
      wanted: book.leanDeg ?? 0,
      yaw: band?.yawDeg ?? 0,
      dx: band?.dxPx ?? 0,
      cleanup: () => {},
      release: () => {},
    };
    // A still finger lifts the book visually before any travel (item 7);
    // lean travel or a release clears it again. In Edit the lift is smaller
    // (CSS) so it promises a lean pickup, never a carry or stack.
    gesture.pressTimer = window.setTimeout(() => {
      gesture.pressTimer = 0;
      const travel = Math.hypot(
        gesture.lastX - gesture.startX,
        gesture.lastY - gesture.startY,
      );
      if (!gesture.travelled && travel <= DRAG_THRESHOLD) {
        gesture.pressing = true;
        element.classList.add("is-pressing");
      }
    }, PRESS_HOLD_MS);
    const onMove = (next: PointerEvent) => {
      if (next.pointerId !== gesture.pointerId) return;
      gesture.lastX = next.clientX;
      gesture.lastY = next.clientY;
      const dx = next.clientX - gesture.startX;
      const dy = next.clientY - gesture.startY;
      if (!gesture.travelled) {
        if (Math.hypot(dx, dy) <= DRAG_THRESHOLD) return;
        // Edit mode is lean only: a rising drag leans by its sideways travel
        // and never stacks (stacking lives on the plain wall). Only a
        // downward swipe still belongs to the wall's scroll.
        if (
          gesture.stackId === null &&
          Math.abs(dy) > Math.abs(dx) &&
          dy >= 0
        ) {
          finishLean(gesture, false);
          return;
        }
        gesture.travelled = true;
        clearPressLift(gesture);
      }
      if (next.cancelable) next.preventDefault();
      if (gesture.stackId === null) {
        gesture.wanted = Math.max(
          -MAX_LEAN_DEGREES,
          Math.min(
            MAX_LEAN_DEGREES,
            gesture.baseLean + dx * LEAN_DEG_PER_PX,
          ),
        );
        // Only the dragged book's paint moves; neighbours keep their exact
        // committed pose for the whole gesture (see previewSingleShelfLean).
        gesture.applied = gesture.strip
          ? previewSingleShelfLean(
              gesture.strip,
              gesture.book.id,
              gesture.wanted,
            )
          : gesture.wanted;
        setLeanHud({
          text: `${gesture.applied > 0 ? "+" : ""}${gesture.applied.toFixed(1)}°`,
          x: next.clientX,
          y: next.clientY - 18,
        });
      } else {
        // One locked axis per band drag (`bandAxisForTravel`): a turning
        // hand's vertical arc never writes into the slide.
        gesture.bandAxis ??= bandAxisForTravel(dx, dy);
        if (gesture.bandAxis !== null) {
          const pose = bandPoseForAxis(
            gesture.bandAxis, gesture.baseYaw, gesture.baseDx, dx, dy,
          );
          gesture.yaw = pose.yawDeg;
          gesture.dx = pose.dxPx;
          onBandPreview({
            bookId: gesture.book.id,
            yawDeg: gesture.yaw,
            dxPx: gesture.dx,
          });
        }
        setLeanHud({
          text: `${gesture.yaw > 0 ? "+" : ""}${gesture.yaw.toFixed(1)}° · slide ${gesture.dx}`,
          x: next.clientX,
          y: next.clientY - 18,
        });
      }
    };
    const onUp = (next: PointerEvent) => {
      if (next.pointerId !== gesture.pointerId) return;
      // A taken-away band gesture lands nothing: preview clears, pose stands.
      const cancelled = next.type === "pointercancel" && gesture.stackId !== null;
      finishLean(gesture, gesture.travelled && !cancelled);
    };
    const onTouchMove = (next: TouchEvent) => {
      if (!gesture.travelled) return;
      if (gesture.stackId !== null || next.cancelable) next.preventDefault();
    };
    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    window.addEventListener("touchmove", onTouchMove, { passive: false });
    gesture.cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      window.removeEventListener("touchmove", onTouchMove);
    };
    leanGestureRef.current = gesture;
  }

  function finishLean(gesture: LeanGesture, commit: boolean) {
    clearPressLift(gesture);
    gesture.cleanup();
    if (leanGestureRef.current === gesture) leanGestureRef.current = null;
    setLeanHud(null);
    if (gesture.stackId !== null) onBandPreview(null);
    if (!commit) {
      if (gesture.stackId === null && gesture.strip) {
        // The preview posed the row in the DOM; put the committed row back.
        poseShelfLeans(gesture.strip, gesture.poses);
      }
      return;
    }
    suppressClickRef.current = performance.now() + 700;
    if (gesture.stackId === null) {
      // Edit mode never stacks: a release commits only the lean the finger
      // posed, however high it rose. Stacking lives on the plain wall.
      const applied = gesture.applied;
      void platform
        .setBookLean(gesture.book.id, applied)
        .then(() => {
          if (Math.abs(applied - gesture.baseLean) > 1e-6) {
            onUndo?.(
              leanUndo(gesture.book.id, gesture.baseLean, applied),
            );
          }
          setBooks((current) =>
            current.map((book) =>
              book.id === gesture.book.id
                ? { ...book, leanDeg: applied }
                : book,
            ),
          );
          if (Math.abs(applied) + 1e-6 < Math.abs(gesture.wanted)) {
            setMoveNotice(
              `The row can afford ${Math.abs(applied).toFixed(1)}°, not ${Math.abs(
                gesture.wanted,
              ).toFixed(0)}°. Move a book or make room.`,
            );
          }
        })
        .catch((error) => {
          setMoveNotice(
            isApiError(error)
              ? error.message
              : "The lean could not be saved just now. The book is unchanged.",
          );
          if (gesture.strip) poseShelfLeans(gesture.strip, gesture.poses);
        });
    } else {
      const beforeStacks = stacksRef.current;
      void platform
        .poseStackBand(gesture.book.id, gesture.yaw, gesture.dx, gesture.baseDz)
        .then(() => {
          onUndo?.(
            stackUndo(
              beforeStacks,
              [gesture.book.id],
              "Turned a band",
            ),
          );
          return refreshStacks();
        })
        .catch((error) => {
          setMoveNotice(
            isApiError(error)
              ? error.message
              : "That turn could not be saved. The pile is unchanged.",
          );
          void refreshStacks();
        });
    }
  }

  function startPress(book: Book, event: ReactPointerEvent<Element>) {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    setMoveNotice(null);
    window.clearTimeout(footNoticeTimer.current);
    setFootNotice(null);
    const element = event.currentTarget as HTMLElement;
    const stackId = stackOfBand(element);
    // Edit mode owns the gesture on every shelf: a drag poses this book
    // instead of moving or opening it. A tap does nothing (the mode is
    // explicitly a shelf tool, not a reader).
    if (editModeRef.current) {
      startLeanPress(book, element, stackId, event);
      return;
    }
    // The bottom sliver of a standing spine places its foot instead of its
    // order. A band of a pile has no foot to place, so it skips this.
    if (stackId === null && inFootZone(element, event.clientY)) {
      startFootPress(book, element as HTMLLIElement, event as ReactPointerEvent<HTMLLIElement>);
      return;
    }
    const sourceTop = measureWithoutTransform(
      element,
      (rect) => rect.top,
    );
    const gesture: DragGesture = {
      book,
      element,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      peakY: event.clientY,
      sourceTop,
      liftScrollY: window.scrollY,
      sourceRect: element.getBoundingClientRect(),
      sourceIndex: book.slotIndex ?? 0,
      pressedAt: performance.now(),
      raf: 0,
      lifted: false,
      direct: false,
      movedPre: false,
      previewShelfId: null,
      previewIndex: 0,
      source:
        stackId === null
          ? { kind: "book", bookId: book.id }
          : { kind: "band", bookId: book.id, stackId },
      sourceStackId: stackId,
      pressTimer: 0,
      pressing: false,
      dwellKey: null, dwellSince: 0, dwellTimer: 0,
      cleanup: () => {},
    };
    // A still finger held past the press hold LIFTS for real, before any
    // travel: beginLift adds `is-book-dragging` (touch-action: none on the
    // wall) while the browser cannot yet have claimed a scroll, so the
    // drag that follows — vertical included, across shelf boundaries —
    // owns the gesture. An immediate swipe never reaches this timer and
    // still scrolls the wall; a quick tap still opens the book. (The
    // visual press lift this replaced only painted `is-pressing`, which
    // left a downward cross-shelf drag to lose to pan-y scroll every time:
    // downward-dominant travel never lifts in handlePointerMove.)
    gesture.pressTimer = window.setTimeout(() => {
      gesture.pressTimer = 0;
      const travel = Math.hypot(
        gesture.lastX - gesture.startX,
        gesture.lastY - gesture.startY,
      );
      if (!gesture.lifted && travel <= DRAG_THRESHOLD) {
        gesture.pressing = true;
        element.classList.add("is-pressing");
        // Standing books only, and never for a mouse (which cannot lose
        // the gesture to scroll): bands keep their travel-based lift, so
        // a long-press on a band still only paints the press.
        if (event.pointerType !== "mouse" && gesture.source.kind === "book") {
          beginLift(gesture);
        }
      }
    }, PRESS_HOLD_MS);
    const onMove = (next: PointerEvent) => handlePointerMove(next);
    const onUp = (next: PointerEvent) => handlePointerUp(next);
    // `touch-action: none` is added with the lift class, but the browser fixes
    // the gesture's touch-action when the finger goes down. A directly
    // downward drag therefore starts a page scroll, the browser fires
    // pointercancel, and the drop is read as a cancelled drag (the book
    // returns). A non-passive touchmove listener registered before the first
    // move lets the lift cancel that scroll; before the lift it cancels
    // nothing, so a normal swipe still scrolls the wall.
    const onTouchMove = (next: TouchEvent) => {
      if (gesture.lifted && next.cancelable) next.preventDefault();
    };
    const onContext = (next: Event) => {
      if (gesture.lifted) next.preventDefault();
    };
    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    window.addEventListener("touchmove", onTouchMove, { passive: false });
    window.addEventListener("contextmenu", onContext);
    gesture.cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      window.removeEventListener("touchmove", onTouchMove);
      window.removeEventListener("contextmenu", onContext);
    };
    gestureRef.current = gesture;
  }

  return {
    displayBooks,
    lift,
    moveNotice,
    footNotice,
    footActive,
    startPress,
    suppressClickRef,
    ghostRef,
    gestureRef,
    editHud,
  };
}
