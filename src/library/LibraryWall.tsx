import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
  type CSSProperties,
} from "react";

import {
  isApiError,
  platform,
  type Book,
  type Label,
  type LabelUsage,
  type ReadingStatus,
  type Shelf,
  type ShelfObject,
  type ShelfStack,
} from "../platform";
import { ReportAction } from "../Diagnostics";
import { Masthead } from "../shell/Masthead";
import { FilterStrip } from "../labels/FilterStrip";
import { usePlayback } from "../player/PlaybackProvider";
import { matchingBookIds } from "./filter";
import type { DetailPanelProps } from "./DetailPanel";
import { LibrarySkeleton } from "./LibrarySkeleton";
import {
  ShelfCase,
  SpineFace,
  paintsArt,
  spineReserveVars,
  spineFurnitureClass,
  spineFurnitureVars,
  spinePaletteVars,
  spineStyleName,
} from "./Shelf";
import { KIND_LABELS, ObjectTray } from "./ObjectTray";
import { BandGhost } from "./StackLayer";
import { ShelfObjectSprite } from "./shelfObjectArt";
import { OBJECT_SIZES } from "./shelfObjectPlan";
import { SPINE_GAP_PX } from "./shelfRoom";
import { shelfMark } from "./spine";
import { textDirection } from "./spineRenderer";
import { useSpineActivity } from "./spineActivity";
import { LeanDragStrip } from "./LeanDragStrip";
import { ShelfLeanPanel } from "./LeanShelfStrip";
import { useLeanMode } from "./useLeanMode";
import {
  HINT_KEY,
  prefersReducedMotion,
  useShelfDrag,
} from "./useShelfDrag";
import {
  EAGER_SHELF_LIMIT,
  SHELF_UNIT_PX,
  computeShelfRange,
  measuredBoardWidthPx,
  mountedShelves,
  placeholderRanges,
  type ShelfRange,
} from "./window";

// The readers (and pdf.js/foliate behind them) are only needed after a tap.
// Keeping them out of the startup chunk protects first shelf time.
const EpubReader = lazy(() => import("../reader/EpubReader"));
const PdfReader = lazy(() => import("../reader/PdfReader"));

// DetailPanel is split out of the startup bundle but preloaded after the wall
// paints. React.lazy always suspends on the first render even when its chunk is
// already in memory (a retry lands on a later frame, ~120 ms on a throttled
// phone); holding the resolved component lets a warm tap render synchronously.
let detailPanelComponent: ComponentType<DetailPanelProps> | null = null;
let detailPanelPromise: Promise<void> | null = null;
function loadDetailPanel(): Promise<void> {
  if (!detailPanelPromise) {
    detailPanelPromise = import("./DetailPanel")
      .then((module) => {
        detailPanelComponent = module.DetailPanel;
      })
      .catch((error: unknown) => {
        // A failed prefetch must not poison every later tap.
        detailPanelPromise = null;
        throw error;
      });
  }
  return detailPanelPromise;
}
function DetailPanelHost(props: DetailPanelProps) {
  if (!detailPanelComponent) throw loadDetailPanel();
  const Panel = detailPanelComponent;
  return <Panel {...props} />;
}
const ManageLabels = lazy(() =>
  import("../labels/ManageLabels").then((module) => ({
    default: module.ManageLabels,
  })),
);

interface LibraryWallProps {
  reloadKey: number;
  focusBookId: number | null;
  notice: string | null;
  noticeFailed: boolean;
  busy: boolean;
  onAddBooks: () => void;
  onAddShelf: (widthPx: number) => void;
  onFindBook: () => void;
  /// The Book whose Flip is open, or null. The player's bar steps aside for a
  /// Flip that shows a different Book than the one it is playing.
  onOpenBookChange: (bookId: number | null) => void;
}

export function LibraryWall({
  reloadKey,
  focusBookId,
  notice,
  noticeFailed,
  busy,
  onAddBooks,
  onAddShelf,
  onFindBook,
  onOpenBookChange,
}: LibraryWallProps) {
  const [shelves, setShelves] = useState<Shelf[] | null>(null);
  const [books, setBooks] = useState<Book[]>([]);
  const [shelfObjects, setShelfObjects] = useState<ShelfObject[]>([]);
  const leanShelfRef = useRef<number | null>(null);
  const [bandPreview, setBandPreview] = useState<{
    bookId: number;
    yawDeg: number;
    dxPx: number;
  } | null>(null);
  const [stacks, setStacks] = useState<ShelfStack[]>([]);
  const [labels, setLabels] = useState<LabelUsage[]>([]);
  const [showLabelManager, setShowLabelManager] = useState(false);
  const [failed, setFailed] = useState(false);
  const [openBookId, setOpenBookId] = useState<number | null>(null);
  useEffect(() => {
    onOpenBookChange(openBookId);
  }, [openBookId, onOpenBookChange]);
  useEffect(() => () => onOpenBookChange(null), [onOpenBookChange]);
  const [readerBook, setReaderBook] = useState<Book | null>(null);
  const {
    spines: generatedSpines,
    jobs: spineJobs,
    readerOpened: pauseForReader,
    readerClosed: resumeAfterReader,
    bulkHydrationFailed,
    hydrateVisible,
  } = useSpineActivity();
  const {
    setReaderBook: publishReaderBook,
    finished,
    cleared,
    dismissed,
    state: playback,
  } = usePlayback();
  const [range, setRange] = useState<ShelfRange>({ start: 0, end: 0 });
  const rangeRef = useRef(range);
  rangeRef.current = range;
  const [showHint, setShowHint] = useState(() => {
    try {
      return window.localStorage.getItem(HINT_KEY) !== "1";
    } catch {
      return true;
    }
  });
  const closeDetail = useCallback(() => setOpenBookId(null), []);
  const openLabelManager = useCallback(() => setShowLabelManager(true), []);
  const wallRef = useRef<HTMLElement>(null);
  const shelfWindowRef = useRef<HTMLDivElement>(null);
  const windowTopRef = useRef<number | null>(null);
  const scrollFrameRef = useRef(0);
  const booksRef = useRef<Book[]>(books);
  const stacksRef = useRef<ShelfStack[]>(stacks);
  const objectsRef = useRef<ShelfObject[]>(shelfObjects);
  const filterRef = useRef<{
    selected: number[];
    status: ReadingStatus | null;
  }>({ selected: [], status: null });
  const filterFrameRef = useRef(0);
  const focusedBookRef = useRef<number | null>(null);
  booksRef.current = books;
  stacksRef.current = stacks;
  objectsRef.current = shelfObjects;

  /**
   * Re-read every pile after a stack mutation. Forming, adding, lifting and
   * reordering all change the row, which a cached `stacks` array would hide:
   * the books that stopped standing would still be drawn as spines.
   */
  const refreshStacks = useCallback(async () => {
    try {
      setStacks(await platform.listStacks());
    } catch {
      // Keep the piles already on screen; the next reload retries.
    }
  }, []);

  const dismissHint = useCallback(() => {
    setShowHint(false);
    try {
      window.localStorage.setItem(HINT_KEY, "1");
    } catch {
      // A private WebView may refuse storage; the hint simply returns.
    }
  }, []);

  const {
    displayBooks,
    lift,
    moveNotice,
    footNotice,
    leanHud,
    startPress,
    suppressClickRef,
    ghostRef,
    gestureRef,
  } = useShelfDrag({
    shelves,
    books,
    booksRef,
    stacks,
    stacksRef,
    objectsRef,
    leanShelfRef,
    onBandPreview: setBandPreview,
    wallRef,
    setBooks,
    refreshStacks,
    dismissHint,
  });

  const {
    leanShelfId,
    exitLeanMode,
    toggleLeanShelf,
    openOrChooseBook,
  } = useLeanMode({ dismissHint, suppressClickRef, setOpenBookId });
  leanShelfRef.current = leanShelfId;

  const displayBookIds = useMemo(
    () => displayBooks.map((book) => book.id).join(","),
    [displayBooks],
  );

  // One current book on the wall: the book the player holds, which is the one
  // the mini-bar names. Merely opening a book does not frame it - the frame
  // says "this is what is playing", not "this is where you were". A finished
  // marker is not a second frame.
  const currentBookId = useMemo(() => {
    if (
      playback &&
      playback.bookId !== null &&
      !dismissed.includes(playback.bookId) &&
      playback.status !== "idle" &&
      playback.status !== "error"
    ) {
      return playback.bookId;
    }
    return null;
  }, [playback?.bookId, playback?.status, dismissed]);

  useEffect(() => {
    // The bulk cache projection failed. Repair the visible shelf one book at
    // a time instead of leaving every spine blank.
    if (!bulkHydrationFailed) return;
    hydrateVisible(displayBookIds ? displayBookIds.split(",").map(Number) : []);
  }, [bulkHydrationFailed, displayBookIds, hydrateVisible]);

  const refreshLabels = useCallback(async () => {
    try {
      setLabels(await platform.listLabels());
    } catch {
      // Keep the labels already on screen; the next reload retries.
    }
  }, []);

  const refreshWallData = useCallback(async () => {
    await refreshLabels();
    try {
      const next = await platform.listBooks();
      // The platform may return the same objects it mutated (the mock does);
      // memoised shelves need fresh references to pick up reader progress.
      // A missing style is the documented Art default.
      setBooks(
        next.map((book) => ({
          ...book,
          spineStyle: book.spineStyle ?? "art",
        })),
      );
    } catch {
      // A failed refresh leaves the current wall in place.
    }
  }, [refreshLabels]);

  useEffect(() => {
    // The reader overlays the wall but the mini-bar still belongs to the
    // shelf's document. Naming the Book lets the bar stand for the narration
    // in front of the reader, and sit above the paper dock.
    publishReaderBook(readerBook?.id ?? null);
    return () => publishReaderBook(null);
  }, [readerBook, publishReaderBook]);

  useEffect(() => {
    if (!cleared) return;
    // Putting the player away clears the Book's reading mark: no ribbon on a
    // Book the listener has set aside. Repaint now, reload to settle the rest.
    setBooks((current) =>
      current.map((book) =>
        book.id === cleared.bookId
          ? { ...book, readingStatus: "unread" as const }
          : book,
      ),
    );
    void refreshWallData();
  }, [cleared, refreshWallData]);

  useEffect(() => {
    if (!finished) return;
    // The service marked the Book finished while the page may have been away.
    // Paint the gold ribbon now and let the reload settle the rest.
    setBooks((current) =>
      current.map((book) =>
        book.id === finished.bookId
          ? { ...book, readingStatus: "finished" as const }
          : book,
      ),
    );
    void refreshWallData();
  }, [finished, refreshWallData]);

  useEffect(() => {
    // Listening is reading: the same Position lights the spine's reading
    // ribbon the moment the service starts, not only after a reload. A Book
    // whose player was put away is the exception: that decision cleared the
    // mark, and a pause left behind by it must not paint the ribbon again.
    if (!playback || playback.bookId === null) return;
    if (playback.status === "idle" || playback.status === "error") return;
    const bookId = playback.bookId;
    if (dismissed.includes(bookId)) return;
    const ended = playback.status === "ended";
    setBooks((current) => {
      let changed = false;
      const next = current.map((book) => {
        if (book.id !== bookId) return book;
        const readingStatus: ReadingStatus =
          ended || book.readingStatus === "finished" ? "finished" : "reading";
        if (book.readingStatus === readingStatus) return book;
        changed = true;
        return { ...book, readingStatus };
      });
      return changed ? next : current;
    });
  }, [playback?.bookId, playback?.status, dismissed]);

  const updateBook = useCallback(
    (patch: {
      id: number;
      title?: string;
      authors?: string[];
      pageCount?: number | null;
      readingStatus?: ReadingStatus;
      labels?: Label[];
      spineStyle?: Book["spineStyle"];
      leanDeg?: number;
    }) => {
      setBooks((current) =>
        current.map((book) =>
          book.id === patch.id
            ? {
                ...book,
                title: patch.title ?? book.title,
                authors: patch.authors ?? book.authors,
                pageCount:
                  patch.pageCount !== undefined
                    ? patch.pageCount
                    : book.pageCount,
                readingStatus: patch.readingStatus ?? book.readingStatus,
                labels: patch.labels ?? book.labels,
                spineStyle: patch.spineStyle ?? book.spineStyle,
                leanDeg:
                  patch.leanDeg !== undefined ? patch.leanDeg : book.leanDeg,
              }
            : book,
        ),
      );
    },
    [],
  );

  useEffect(() => {
    if (!readerBook) return;
    pauseForReader(readerBook.id);
    return () => resumeAfterReader();
  }, [readerBook, pauseForReader, resumeAfterReader]);

  useEffect(() => {
    // The wall owns the first tap. Fetch the detail chunk once the shelves
    // have painted, so the first book opens without waiting for the network;
    // the chunk (and its edit code) is split out of the startup bundle.
    if (!shelves) return;
    let cancelled = false;
    const warm = () => {
      if (!cancelled) void loadDetailPanel().catch(() => {});
    };
    const timer = window.setTimeout(warm, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [shelves]);

  useEffect(() => {
    let alive = true;
    setFailed(false);
    // The wall only waits for shelves and the book index. Label usage can
    // arrive a frame later; it only decorates the filter strip.
    Promise.all([
      platform.listShelves(),
      platform.listBooks(),
      platform.listShelfObjects().catch(() => [] as ShelfObject[]),
      platform.listStacks().catch(() => [] as ShelfStack[]),
    ])
      .then(([nextShelves, nextBooks, nextObjects, nextStacks]) => {
        if (!alive) return;
        setRange({
          start: 0,
          end:
            nextShelves.length <= EAGER_SHELF_LIMIT
              ? nextShelves.length
              : 1,
        });
        setShelves(nextShelves);
        setBooks(
          nextBooks.map((book) => ({
            ...book,
            spineStyle: book.spineStyle ?? "art",
          })),
        );
        setShelfObjects(nextObjects);
        setStacks(nextStacks);
        window.requestAnimationFrame(() => {
          if (alive) void refreshLabels();
        });
      })
      .catch(() => {
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [reloadKey, refreshLabels]);

  const measureWindowTop = useCallback(() => {
    const element = shelfWindowRef.current;
    if (!element) return;
    windowTopRef.current = element.getBoundingClientRect().top + window.scrollY;
  }, []);

  const updateWindow = useCallback(() => {
    if (!shelves) return;
    if (windowTopRef.current === null) measureWindowTop();
    const top = windowTopRef.current;
    if (top === null) return;
    const next = computeShelfRange(
      shelves.length,
      window.scrollY,
      window.innerHeight || 844,
      top,
    );
    if (
      rangeRef.current.start === next.start &&
      rangeRef.current.end === next.end
    ) {
      return;
    }
    rangeRef.current = next;
    startTransition(() => setRange(next));
  }, [shelves, measureWindowTop]);

  useEffect(() => {
    // Expand from the first case to the full scroll window after the first
    // shelf has painted. The first frame is the budget that matters; the
    // overscan is not needed until the user scrolls.
    const timer = window.setTimeout(
      () => {
        measureWindowTop();
        updateWindow();
      },
      shelves?.length && shelves.length > EAGER_SHELF_LIMIT ? 220 : 0,
    );
    return () => window.clearTimeout(timer);
  }, [updateWindow, measureWindowTop, shelves]);

  useEffect(() => {
    if (!shelves) return;
    // Label chips and notices can change the strip height and therefore the
    // document offset of the shelf list. Re-anchor once they settle.
    measureWindowTop();
    updateWindow();
  }, [labels, shelves, measureWindowTop, updateWindow]);

  useEffect(() => {
    if (!shelves || shelves.length <= EAGER_SHELF_LIMIT) return;
    const onScroll = () => {
      if (scrollFrameRef.current !== 0) return;
      scrollFrameRef.current = window.requestAnimationFrame(() => {
        scrollFrameRef.current = 0;
        updateWindow();
      });
    };
    const onResize = () => {
      measureWindowTop();
      onScroll();
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", onResize);
      if (scrollFrameRef.current !== 0) {
        window.cancelAnimationFrame(scrollFrameRef.current);
        scrollFrameRef.current = 0;
      }
    };
  }, [shelves, updateWindow, measureWindowTop]);

  useEffect(() => {
    if (focusBookId === null || focusedBookRef.current === focusBookId) return;
    let cancelled = false;
    let attempts = 0;
    const find = () =>
      wallRef.current?.querySelector<HTMLElement>(
        `[data-book-id="${focusBookId}"]`,
      ) ?? null;
    const tryReveal = () => {
      if (cancelled) return;
      const element = find();
      if (!element) {
        if (attempts < 8) {
          attempts += 1;
          window.setTimeout(tryReveal, 50);
        }
        return;
      }
      focusedBookRef.current = focusBookId;
      element.scrollIntoView({
        block: "center",
        behavior: prefersReducedMotion() ? "auto" : "smooth",
      });
    };
    const shelfIndex =
      shelves?.findIndex(
        (shelf) =>
          shelf.id ===
          books.find((book) => book.id === focusBookId)?.shelfId,
      ) ?? -1;
    if (shelfIndex >= 0 && windowTopRef.current !== null) {
      const target =
        windowTopRef.current +
        shelfIndex * SHELF_UNIT_PX -
        (window.innerHeight || 844) / 2;
      if (Math.abs(window.scrollY - target) > window.innerHeight) {
        window.scrollTo({
          top: Math.max(0, target),
          behavior: "auto",
        });
      }
    }
    tryReveal();
    return () => {
      cancelled = true;
    };
  }, [books, focusBookId, shelves]);

  useEffect(() => {
    if (!showHint) return;
    const timer = window.setTimeout(dismissHint, 9000);
    return () => window.clearTimeout(timer);
  }, [showHint, dismissHint]);

  const applyFilterToDom = useCallback(
    (selected: number[], status: ReadingStatus | null) => {
      const wall = wallRef.current;
      if (!wall) return;
      const startedAt = performance.now();
      const active = selected.length > 0 || status !== null;
      const matching = active
        ? matchingBookIds(booksRef.current, selected, status)
        : new Set<number>();
      wall.querySelectorAll<HTMLElement>(".spine[data-book-id]").forEach(
        (element) => {
          const dimmed =
            active && !matching.has(Number(element.dataset.bookId));
          if (dimmed) {
            if (element.dataset.dimmed !== "true") {
              element.dataset.dimmed = "true";
            }
          } else if (element.dataset.dimmed !== undefined) {
            delete element.dataset.dimmed;
          }
        },
      );
      // The status ribbons live inside the spine, so the spine sweep above
      // dims them with their book; there is nothing left to paint at case
      // level.
      try {
        performance.measure("pocketlibrary:filter", {
          start: startedAt,
          end: performance.now(),
        });
      } catch {
        // Diagnostic only.
      }
    },
    [],
  );

  const handleFilter = useCallback(
    (selected: number[], status: ReadingStatus | null) => {
      filterRef.current = { selected, status };
      // A chip press paints its own state first; the data-attribute sweep runs
      // on the next frame, so the wall never renders and the input handler
      // itself stays short. This is the deferred equivalent of the wall
      // reconciling a filter value on every keystroke.
      if (filterFrameRef.current !== 0) {
        window.cancelAnimationFrame(filterFrameRef.current);
      }
      filterFrameRef.current = window.requestAnimationFrame(() => {
        filterFrameRef.current = 0;
        applyFilterToDom(selected, status);
      });
    },
    [applyFilterToDom],
  );

  useEffect(
    () => () => {
      if (filterFrameRef.current !== 0) {
        window.cancelAnimationFrame(filterFrameRef.current);
      }
    },
    [],
  );

  useLayoutEffect(() => {
    const { selected, status } = filterRef.current;
    applyFilterToDom(selected, status);
  }, [books, range.start, range.end, applyFilterToDom]);

  const booksByShelf = useMemo(() => {
    const grouped = new Map<number, Book[]>();
    for (const book of displayBooks) {
      if (book.shelfId === null) continue;
      const shelfBooks = grouped.get(book.shelfId);
      if (shelfBooks) shelfBooks.push(book);
      else grouped.set(book.shelfId, [book]);
    }
    return grouped;
  }, [displayBooks]);

  const objectsByShelf = useMemo(() => {
    const grouped = new Map<number, ShelfObject[]>();
    for (const object of shelfObjects) {
      const shelfObjectsOn = grouped.get(object.shelfId);
      if (shelfObjectsOn) shelfObjectsOn.push(object);
      else grouped.set(object.shelfId, [object]);
    }
    return grouped;
  }, [shelfObjects]);

  const stacksByShelf = useMemo(() => {
    const grouped = new Map<number, ShelfStack[]>();
    for (const stack of stacks) {
      const onShelf = grouped.get(stack.shelfId);
      if (onShelf) onShelf.push(stack);
      else grouped.set(stack.shelfId, [stack]);
    }
    return grouped;
  }, [stacks]);

  const [objectNotice, setObjectNotice] = useState<string | null>(null);
  const [addedObjectId, setAddedObjectId] = useState<number | null>(null);
  const noticeTimer = useRef<number | null>(null);
  const flashTimer = useRef<number | null>(null);

  // One notice line, one owner: a timed success note must never clear the
  // explanation a later drag put there.
  const sayObject = useCallback((message: string | null, holdMs = 0) => {
    if (noticeTimer.current !== null) {
      window.clearTimeout(noticeTimer.current);
      noticeTimer.current = null;
    }
    setObjectNotice(message);
    if (message && holdMs > 0) {
      noticeTimer.current = window.setTimeout(() => {
        noticeTimer.current = null;
        setObjectNotice(null);
      }, holdMs);
    }
  }, []);
  // A drag's own explanation is drawn on its shelf, next to the object it is
  // about. Mirroring it under the add tray printed the same sentence twice.
  const ignoreObjectNotice = useCallback(() => {}, []);
  const flashAdded = useCallback((objectId: number) => {
    if (flashTimer.current !== null) window.clearTimeout(flashTimer.current);
    setAddedObjectId(objectId);
    flashTimer.current = window.setTimeout(() => {
      flashTimer.current = null;
      setAddedObjectId(null);
    }, 900);
  }, []);
  useEffect(
    () => () => {
      if (noticeTimer.current !== null) window.clearTimeout(noticeTimer.current);
      if (flashTimer.current !== null) window.clearTimeout(flashTimer.current);
    },
    [],
  );

  const addObject = useCallback(
    async (shelf: Shelf, kind: ShelfObject["kind"]) => {
      const label = KIND_LABELS[kind];
      try {
        // The stored width is a floor plan; the case can be narrower. Ask the
        // model what the row already spends, then compare it with the drawn
        // board: an object accepted against a wider plan paints past the case.
        const room = await platform.shelfRoom(shelf.id);
        const board = Math.min(room.widthPx, measuredBoardWidthPx());
        const needed =
          OBJECT_SIZES[kind].width + (room.usedPx > 0 ? SPINE_GAP_PX : 0);
        if (room.usedPx + needed > board) {
          // The prototype's rule: when the board is full, stand it in front
          // of the row rather than refuse. A front object spends no width,
          // and the first free anchor is the one that keeps a wide object
          // inside the case. If no anchor is free, say the numbers.
          const occupied = new Set(
            shelfObjects
              .filter((object) => object.depth === "front")
              .map((object) => object.bookId),
          );
          const anchor = books.find(
            (book) => book.shelfId === shelf.id && !occupied.has(book.id),
          );
          if (anchor) {
            const created = await platform.placeShelfObject(
              shelf.id,
              kind,
              "front",
              anchor.id,
              0,
            );
            setShelfObjects((current) => [...current, created]);
            flashAdded(created.id);
            sayObject(
              `No room on the board — ${label.toLowerCase()} added in front of “${anchor.title}”.`,
              3600,
            );
            return;
          }
          sayObject(
            `The board needs ${needed} px and has ${Math.max(0, board - room.usedPx)} px free.`,
          );
          return;
        }
        const created = await platform.placeShelfObject(shelf.id, kind, "board", null, 0);
        setShelfObjects((current) => [...current, created]);
        flashAdded(created.id);
        sayObject(`${label} added.`, 2600);
      } catch (error) {
        sayObject(
          isApiError(error)
            ? error.message
            : "That object could not be placed on the shelf.",
        );
      }
    },
    [books, flashAdded, sayObject, shelfObjects],
  );

  const updateObject = useCallback(
    (change: { object: ShelfObject | null; removedId?: number }) => {
      setShelfObjects((current) => {
        if (change.object === null) {
          return current.filter((object) => object.id !== change.removedId);
        }
        const next = change.object;
        // An attaching object can bump an occupant onto the board, so the
        // committed result is the server's, not the one the gesture guessed.
        return current.map((object) => (object.id === next.id ? next : object));
      });
    },
    [],
  );

  const pinnedShelfId = lift?.book.shelfId ?? null;
  const pinnedIndex =
    pinnedShelfId === null || !shelves
      ? null
      : shelves.findIndex((shelf) => shelf.id === pinnedShelfId);
  const slots = useMemo(
    () =>
      shelves
        ? mountedShelves(shelves.length, range, pinnedIndex)
        : [],
    [shelves, range, pinnedIndex],
  );
  const placeholders = useMemo(
    () => (shelves ? placeholderRanges(shelves.length, range) : []),
    [shelves, range],
  );

  if (failed) {
    return (
      <main
        id="library-main"
        className="placeholder"
        data-testid="library-error"
      >
        <section className="placeholder-card">
          <p className="kicker">The Keeper's Ledger</p>
          <h2>Library unavailable</h2>
          <p>The shelves could not be opened just now.</p>
          <ReportAction testId="library-report" label="Report" />
        </section>
      </main>
    );
  }

  if (shelves === null) {
    return <LibrarySkeleton />;
  }

  return (
    <main
      ref={wallRef}
      id="library-main"
      className="library-wall"
      data-testid="library-wall"
      data-rendered-shelves={slots.length}
      onContextMenu={(event) => {
        if (gestureRef.current?.lifted) event.preventDefault();
      }}
    >
      <ShelfObjectSprite />
      <Masthead volumeCount={books.length} caseCount={shelves.length} />
      <div className="wall-inner">
        <FilterStrip
          labels={labels}
          books={books}
          onApply={handleFilter}
          onManage={openLabelManager}
        />
        <div
          ref={shelfWindowRef}
          className="shelf-window"
          style={{ height: shelves.length * SHELF_UNIT_PX }}
          data-testid="shelf-window"
          data-shelf-total={shelves.length}
          data-shelf-range={`${range.start}-${range.end}`}
        >
          {placeholders.map((gap) => (
            <div
              key={`gap-${gap.start}`}
              className="v4-shelf-placeholder"
              data-shelf-placeholder="true"
              aria-hidden="true"
              style={{
                top: gap.start * SHELF_UNIT_PX,
                height: (gap.end - gap.start) * SHELF_UNIT_PX,
              }}
            />
          ))}
          {slots.map(({ index, slot }) => {
            const shelf = shelves[index];
            if (!shelf) return null;
            return (
              <div
                key={`slot-${slot}`}
                className="shelf-slot"
                data-shelf-slot={slot}
                data-shelf-index={index}
                style={{ top: index * SHELF_UNIT_PX }}
              >
                <ShelfCase
                  shelf={shelf}
                  books={booksByShelf.get(shelf.id) ?? []}
                  objects={objectsByShelf.get(shelf.id) ?? []}
                  stacks={stacksByShelf.get(shelf.id) ?? []}
                  draggedBookId={lift?.book.id ?? null}
                  currentBookId={currentBookId}
                  generatedSpines={generatedSpines}
                  spineJobs={spineJobs}
                  leanMode={leanShelfId === shelf.id}
                  bandPreview={
                    leanShelfId === shelf.id ? bandPreview : null
                  }
                  onLeanToggle={toggleLeanShelf}
                  onOpen={openOrChooseBook}
                  onPress={startPress}
                  onBandPress={(bookId, _stackId, event) => {
                    const book = books.find(
                      (candidate) => candidate.id === bookId,
                    );
                    if (book) startPress(book, event);
                  }}
                  onObjectChanged={updateObject}
                  onObjectNotice={ignoreObjectNotice}
                  justAddedObjectId={addedObjectId}
                />
              </div>
            );
          })}
        </div>
        {/* Complaint 7: a shelf is added from the wall itself, not only from
            Settings. The + sits at the foot of the wall, below the scroll
            window and never inside a case, so the drag surface is untouched.
            Same default width the Settings form offers, no numeric prompt. */}
        <button
          type="button"
          className="wall-add-shelf"
          data-testid="add-shelf"
          disabled={busy}
          onClick={() => {
            if (busy) return;
            // A shelf is as wide as the case it will be drawn in, measured at
            // the tap. The stored plan can be narrower, never wider.
            onAddShelf(measuredBoardWidthPx());
          }}
        >
          <span className="wall-add-shelf-mark" aria-hidden="true">
            +
          </span>
          <span className="wall-add-shelf-label">New shelf</span>
        </button>
        {/* The object tray sits at the foot of the wall: it must never push the
            cases down, because an existing spec's edge auto-scroll measures a
            shelf's screen position. */}
        <ObjectTray
          shelves={shelves}
          onAdd={addObject}
          notice={objectNotice}
        />
      </div>
      {openBookId !== null ? (
        <Suspense fallback={null}>
          <DetailPanelHost
            bookId={openBookId}
            shelfLabel={
              shelfMark(
                shelves.find(
                  (shelf) =>
                    shelf.id ===
                    books.find((book) => book.id === openBookId)?.shelfId,
                )?.ordinal ?? 0,
              )
            }
            onClose={closeDetail}
            onRead={(book) => {
              setReaderBook(book);
              setOpenBookId(null);
            }}
            onBookChanged={updateBook}
            onLabelsChanged={refreshLabels}
            onDeleted={() => {
              setOpenBookId(null);
              void refreshWallData();
            }}
            onShelfChanged={() => {
              void refreshWallData();
            }}
          />
        </Suspense>
      ) : null}
      {readerBook ? (
        <Suspense fallback={null}>
          {readerBook.format === "pdf" ? (
            <PdfReader
              book={readerBook}
              onClose={() => {
                setReaderBook(null);
                void refreshWallData();
              }}
            />
          ) : (
            <EpubReader
              book={readerBook}
              onClose={() => {
                setReaderBook(null);
                void refreshWallData();
              }}
            />
          )}
        </Suspense>
      ) : null}
      {showLabelManager ? (
        <Suspense fallback={null}>
          <ManageLabels
            onClose={() => setShowLabelManager(false)}
            onChanged={refreshWallData}
          />
        </Suspense>
      ) : null}
      {notice ? (
        <>
          <p
            className="scan-notice library-notice"
            role="status"
            data-testid="library-notice"
          >
            {notice}
          </p>
          {noticeFailed ? (
            <ReportAction testId="scan-report" label="Report" />
          ) : null}
        </>
      ) : null}
      {footNotice ? (
        <p
          className="scan-notice library-notice"
          role="status"
          data-testid="foot-notice"
        >
          {footNotice}
        </p>
      ) : null}
      {moveNotice ? (
        <p
          className="scan-notice library-notice"
          role="status"
          data-testid="move-notice"
        >
          {moveNotice}
        </p>
      ) : null}
      {lift ? (
        // Complaint 8: the lean is decided while the hand already holds the
        // book, not afterwards in the panel. The strip takes the drag hint's
        // fixed slot for the gesture's lifetime.
        <LeanDragStrip
          book={{ id: lift.book.id, leanDeg: lift.book.leanDeg }}
          onApplied={updateBook}
        />
      ) : null}
      {/* Complaint 8, made direct: the shelf's own Lean plate enters the mode,
          then the book itself is the control — drag it to lean, or drag a
          lying band to turn it. The bar only names the mode and exits. */}
      <ShelfLeanPanel
        shelfId={leanShelfId}
        shelves={shelves}
        suspended={lift !== null}
        onExit={exitLeanMode}
      />
      {leanHud ? (
        <p
          className="lean-hud"
          data-testid="lean-hud"
          role="status"
          style={{ left: leanHud.x, top: leanHud.y }}
        >
          {leanHud.text}
        </p>
      ) : null}
      {showHint && books.length > 0 ? (
        <button
          type="button"
          className="drag-hint"
          data-testid="drag-hint"
          onClick={dismissHint}
        >
          Drag a book onto another to stack it · drag along the shelf to move
        </button>
      ) : null}
      {lift ? (
        <div className="book-drag-layer" aria-hidden="true">
          {lift.band ? (
            <div
              ref={ghostRef}
              className="stack-band-drag-ghost"
              data-testid="stack-band-drag-ghost"
              data-book-id={lift.book.id}
              style={
                {
                  left: lift.left,
                  top: lift.top,
                  transform: lift.returning
                    ? `translate3d(${lift.dx}px, ${lift.dy}px, 0) scale(1)`
                    : undefined,
                } as CSSProperties
              }
            >
              <BandGhost book={lift.book} band={lift.band} />
            </div>
          ) : (
            <div
              ref={ghostRef}
              className={`spine book drag-ghost${
                lift.returning ? " is-returning" : ""
              }${
                paintsArt(spineStyleName(lift.book)) &&
                (generatedSpines[lift.book.id] || lift.book.spineDataUrl)
                  ? " has-generated"
                  : ""
              }${spineFurnitureClass(lift.book)}`}
              data-testid="spine-drag-ghost"
              data-book-id={lift.book.id}
              data-style={spineStyleName(lift.book)}
              data-status={lift.book.readingStatus}
              dir={
                textDirection(lift.book.title) === "rtl" ? "rtl" : undefined
              }
              style={
                {
                  ...spinePaletteVars(lift.book),
                  ...spineReserveVars(lift.book),
                  ...spineFurnitureVars(lift.book),
                  left: lift.left,
                  top: lift.top,
                  width: lift.width,
                  height: lift.height,
                  "--w": `${lift.width}px`,
                  "--h": `${lift.height}px`,
                  "--lean": "0deg",
                  transform: lift.returning
                    ? `translate3d(${lift.dx}px, ${lift.dy}px, 0) scale(1)`
                    : undefined,
                } as CSSProperties
              }
            >
              <SpineFace
                book={lift.book}
                spineStyle={spineStyleName(lift.book)}
                generatedSpine={generatedSpines[lift.book.id]}
              />
            </div>
          )}
        </div>
      ) : null}
      {books.length === 0 ? (
        <div className="wall-actions" data-testid="empty-library-actions">
          <p className="wall-note">
            No volumes yet. The room is ready when you are.
          </p>
          <div className="wall-buttons">
            <button type="button" className="primary-action" onClick={onAddBooks}>
              Add books
            </button>
            <button type="button" className="secondary-action" onClick={onFindBook}>
              Find a book
            </button>
          </div>
        </div>
      ) : null}
    </main>
  );
}

