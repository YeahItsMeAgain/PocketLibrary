import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  type SetStateAction,
} from "react";

import { isApiError, platform, type Book, type Shelf } from "../platform";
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
import { bookWidthPx, fits, freePx, neededPx, shelfUsedPx } from "./shelfRoom";
import {
  measureShelfGeometry,
  type ShelfGeometry,
} from "./shelfGeometry";

const LONG_PRESS_MS = 380;
const DRAG_THRESHOLD = 8;
const EDGE_ZONE = 88;
const EDGE_MAX_SPEED = 14;
// The wall mounts a scroll window and reuses slot nodes. Geometry is measured
// only for the few mounted cases, so a lift never forces layout across the
// whole library.
export { SHELF_UNIT_PX } from "./window";
export const HINT_KEY = "pocketlibrary.dragHintSeen";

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
  timer: number;
  active: boolean;
  cleanup: () => void;
}

interface DragGesture {
  book: Book;
  element: HTMLLIElement;
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  liftScrollY: number;
  sourceRect: DOMRect;
  sourceIndex: number;
  timer: number;
  raf: number;
  lifted: boolean;
  movedPre: boolean;
  previewShelfId: number | null;
  previewIndex: number;
  cleanup: () => void;
}

interface LiftVisual {
  book: Book;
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
  wallRef: RefObject<HTMLElement | null>;
  setBooks: Dispatch<SetStateAction<Book[]>>;
  dismissHint: () => void;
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
 * than its layout box, and that is the box a nudged foot must not cross.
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
  const span = (element: HTMLElement) =>
    layoutPaintedSpan(element, stripBox.left, stripBox.top);
  if (index < 0) {
    return { neighbours: {}, shelf, baseLeft: 0, baseRight: 0 };
  }
  const previous = index > 0 ? spines[index - 1] : null;
  const next = index < spines.length - 1 ? spines[index + 1] : null;
  const own = span(spines[index]);
  return {
    neighbours: {
      left: previous ? span(previous) : undefined,
      right: next ? span(next) : undefined,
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
  wallRef,
  setBooks,
  dismissHint,
}: UseShelfDragOptions) {
  const [preview, setPreview] = useState<DragPreview | null>(null);
  const [lift, setLift] = useState<LiftVisual | null>(null);
  const [moveNotice, setMoveNotice] = useState<string | null>(null);
  const [footNotice, setFootNotice] = useState<string | null>(null);
  const ghostRef = useRef<HTMLDivElement>(null);
  const gestureRef = useRef<DragGesture | null>(null);
  const footRef = useRef<FootGesture | null>(null);
  const footNoticeTimer = useRef(0);
  const geometryRef = useRef<Map<number, ShelfGeometry>>(new Map());
  const flipRef = useRef<Map<number, SpineSnapshot> | null>(null);
  const flipAnimationsRef = useRef(new WeakMap<HTMLElement, Animation>());
  const suppressClickRef = useRef(0);
  const shelvesRef = useRef<Shelf[]>(shelves ?? []);
  shelvesRef.current = shelves ?? [];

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
    // A preview reorders the spines that are already mounted, so the slot
    // centres cached at lift no longer describe the screen. Re-measure before
    // the FLIP effect applies its visual offsets; the next pointer move and
    // the drop then use the geometry the user can actually see.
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

  const displayBooks = useMemo(() => {
    if (!preview || !shelves) return books;
    return moveBookInList(
      books,
      shelves,
      preview.bookId,
      preview.shelfId,
      preview.index,
    );
  }, [books, shelves, preview]);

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

  function updateTarget(gesture: DragGesture) {
    if (!gesture.lifted) return;
    const shelfId = shelfAtPoint(gesture.lastX, gesture.lastY);
    const moving = booksRef.current.find(
      (book) => book.id === gesture.book.id,
    );
    if (!moving) return;
    const targetShelf = shelfId
      ? shelvesRef.current.find((shelf) => shelf.id === shelfId)
      : undefined;
    const sameShelf = moving.shelfId === shelfId;
    const rowOnTarget = shelfId
      ? booksRef.current.filter(
          (book) => book.shelfId === shelfId && book.id !== moving.id,
        )
      : [];
    const full =
      !!targetShelf &&
      !sameShelf &&
      !fits(
        targetShelf.widthPx,
        rowOnTarget.length,
        shelfUsedPx(rowOnTarget),
        bookWidthPx(moving),
      );
    const geometry = shelfId ? geometryRef.current.get(shelfId) : undefined;

    if (shelfId === null || full || !geometry) {
      if (gesture.previewShelfId !== null) {
        const affected = new Set<number>();
        if (gesture.previewShelfId !== null) affected.add(gesture.previewShelfId);
        if (moving.shelfId !== null) affected.add(moving.shelfId);
        flipRef.current = captureSpines(affected);
        gesture.previewShelfId = null;
        gesture.previewIndex = gesture.sourceIndex;
        setPreview(null);
      }
      return;
    }

    const index = insertionIndex(geometry, gesture.book.id, gesture.lastX);
    if (
      gesture.previewShelfId === shelfId &&
      gesture.previewIndex === index
    ) {
      return;
    }
    const affected = new Set<number>();
    if (moving.shelfId !== null) affected.add(moving.shelfId);
    if (gesture.previewShelfId !== null) affected.add(gesture.previewShelfId);
    affected.add(shelfId);
    flipRef.current = captureSpines(affected);
    gesture.previewShelfId = shelfId;
    gesture.previewIndex = index;
    setPreview({ bookId: moving.id, shelfId, index });
  }

  function beginLift(gesture: DragGesture) {
    if (gesture.lifted) return;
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
    setLift({
      book: gesture.book,
      // The source may be leaning; `rect` is its own box, without the lean,
      // so the ghost matches the spine it lifts.
      left: rect.left,
      top: rect.top,
      width: rect.width,
      height: rect.height,
      returning: false,
      dx: 0,
      dy: 0,
    });
    setPreview(
      gesture.book.shelfId === null
        ? null
        : {
            bookId: gesture.book.id,
            shelfId: gesture.book.shelfId,
            index: sourceIndex,
          },
    );
    document.documentElement.classList.add("is-book-dragging");
    dismissHint();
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

  function commitMove(
    gesture: DragGesture,
    shelfId: number,
    index: number,
  ) {
    const previousBooks = booksRef.current;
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
    setPreview(null);
    setLift(null);
    setMoveNotice(null);
    platform
      .moveBook(gesture.book.id, shelfId, index)
      .catch((error) => {
        setBooks(previousBooks);
        setMoveNotice(
          isApiError(error)
            ? error.message
            : "That book could not be moved. Please try again.",
        );
      });
  }

  function handlePointerMove(event: PointerEvent) {
    const gesture = gestureRef.current;
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    gesture.lastX = event.clientX;
    gesture.lastY = event.clientY;
    if (!gesture.lifted) {
      const distance = Math.hypot(
        event.clientX - gesture.startX,
        event.clientY - gesture.startY,
      );
      if (distance > DRAG_THRESHOLD) {
        window.clearTimeout(gesture.timer);
        gesture.timer = 0;
        gesture.movedPre = true;
      }
      return;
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
    gesture.cleanup();
    gestureRef.current = null;
    window.clearTimeout(gesture.timer);
    window.cancelAnimationFrame(gesture.raf);
    document.documentElement.classList.remove("is-book-dragging");

    if (!gesture.lifted) {
      const distance = Math.hypot(
        gesture.lastX - gesture.startX,
        gesture.lastY - gesture.startY,
      );
      if (gesture.movedPre || distance > DRAG_THRESHOLD) {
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
      const used = shelfUsedPx(rowOnTarget);
      const width = bookWidthPx(moving);
      if (!fits(targetShelf.widthPx, rowOnTarget.length, used, width)) {
        setMoveNotice(
          `That shelf has no room left: it needs ${neededPx(rowOnTarget.length, width)} px and has ${freePx(targetShelf.widthPx, used)} px free.`,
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
      timer: 0,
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
      document.documentElement.classList.remove("is-placing-foot");
      element.style.transition = savedTransition;
      if (!gesture.active) return;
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

  function startPress(book: Book, event: ReactPointerEvent<HTMLLIElement>) {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    dismissHint();
    setMoveNotice(null);
    const element = event.currentTarget;
    // The bottom sliver of a spine places its foot instead of its order. The
    // zone is measured on the book's own box, so a leaning spine keeps a foot
    // zone of its own rather than one skewed by the lean's bounding box.
    if (inFootZone(element, event.clientY)) {
      startFootPress(book, element, event);
      return;
    }
    const gesture: DragGesture = {
      book,
      element,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      liftScrollY: window.scrollY,
      sourceRect: element.getBoundingClientRect(),
      sourceIndex: book.slotIndex ?? 0,
      timer: 0,
      raf: 0,
      lifted: false,
      movedPre: false,
      previewShelfId: null,
      previewIndex: 0,
      cleanup: () => {},
    };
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
    gesture.timer = window.setTimeout(() => {
      const current = gestureRef.current;
      if (current && !current.lifted) beginLift(current);
    }, LONG_PRESS_MS);
    gestureRef.current = gesture;
  }

  return {
    displayBooks,
    lift,
    moveNotice,
    footNotice,
    startPress,
    suppressClickRef,
    ghostRef,
    gestureRef,
  };
}
