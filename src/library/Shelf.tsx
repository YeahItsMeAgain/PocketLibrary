import type { Book, Shelf, ShelfObject, ShelfStack } from "../platform";
import {
  Fragment,
  memo,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";import {
  SPINE_GOLD,
  SPINE_INK,
  STATUS_LABELS,
  paintsArt,
  shelfSpineStyle,
  spineStyleName,
  type SpineStyleName,
} from "./spine";
import {
  LABEL_CHIP,
  artScrimCss,
  planAuthorFoot,
  planLabelChips,
  type AuthorPlan,
  type TitlePlan,
} from "./spine/layout";
import {
  spineFurnitureClass,
  spineFurnitureVars,
  spineReserveVars,
} from "./spineVars";
import { spineWear } from "./spine/dressing";
import {
  boardObjectsByAnchor,
  objectScalePct,
} from "./shelfObjectPlan";
import {
  StackItem,
  pileTopFaceOf,
  stackTopBandsOf,
  stackedBookIds,
} from "./StackLayer";
import {
  BoardObjectSlot,
  ObjectResizeHandles,
  ShelfObjectView,
  clampBoardObjectPaint,
  useAnchorObjects,
  useShelfObjectDrag,
  type ShelfObjectChange,
} from "./ShelfObjects";
import { ShelfRemoveTrash } from "./ShelfRemoveTrash";
import { applyFootOffsets } from "./spine/footPaint";
import { poseShelfLeans, shelfBookPoses } from "./spine/shelfLeans";
import { domTypeMeasure, fitSpineTitle } from "./spine/titleFit";
import { textDirection } from "./spineRenderer";
import type { SpineBookState } from "./spineActivity";

export interface BandPreview {
  bookId: number;
  yawDeg: number;
  dxPx: number;
}

interface ShelfCaseProps {
  shelf: Shelf;
  books: Book[];
  draggedBookId: number | null;
  /** The playing Book, else the last one opened; one brass frame on the wall. */
  currentBookId: number | null;
  generatedSpines: Record<number, string>;
  spineJobs: Record<number, SpineBookState>;
  onOpen: (book: Book) => void;
  onPress: (book: Book, event: ReactPointerEvent<HTMLLIElement>) => void;
  /** A press on a band of a pile, so the wall can lift it. */
  onBandPress?: (
    bookId: number,
    stackId: number,
    event: ReactPointerEvent<SVGGElement>,
  ) => void;
  /** The wall is in Edit mode: a drag poses a book instead of moving it. */
  editMode?: boolean;
  /** A band's provisional turn/stagger, painted live while it is dragged. */
  bandPreview?: BandPreview | null;
  onObjectLifted?: (lifted: boolean) => void;
  /** The wall has one shelf: it wears no trash, however empty it stands. */
  isOnlyShelf?: boolean;
  /** A trash tap: this empty shelf goes at once, with its Undo toast. */
  onRemoveShelf?: (shelf: Shelf) => void;
  /** The objects standing on this shelf, in creation order. */
  objects: ShelfObject[];
  /** The stacks lying on this shelf, bands bottom-first. */
  stacks?: ShelfStack[];
  /** A committed object move or removal, so the wall can fold it in. */
  onObjectChanged: (change: ShelfObjectChange) => void;
  onObjectNotice: (message: string | null) => void;
  /** Offer a committed object move or removal to the wall's Undo ledger. */
  onObjectCommitted?: (before: ShelfObject, after: ShelfObject | null) => void;
  /** Open the Edit picture page for a framed photo on this shelf. */
  onEditPicture?: (object: ShelfObject) => void;
  /** The object just added, so it can settle with a visible flash. */
  justAddedObjectId?: number | null;
  /** A pinned object depth bar owns the wall's dock while it is open. */
  onDepthBarPinned?: (pinned: boolean) => void;
}

// The style names live in spine.ts beside the style it selects; re-exported
// here for the wall's existing imports.
export { spineStyleName, paintsArt, type SpineStyleName } from "./spine";

/** Art's deep scrim foot exists when there is anything to put in it. */
export function hasFootContent(book: Book): boolean {
  return Boolean(book.authors[0]) || book.labels.length > 0;
}

/** The ink, board and age variables shared by a shelf spine and its drag ghost. */
export function spinePaletteVars(book: Book): CSSProperties {
  const style = shelfSpineStyle(book);
  const wear = spineWear(book);
  const spineStyle = spineStyleName(book);
  const foil = "#ecd7a4";
  // Art's scrim standardises the strip, so its ink is always cream. Cloth has
  // no window; its foil is fixed and tested against the board colour.
  // Typography keeps the original cream board lettering.
  const ink = spineStyle === "cloth" ? foil : SPINE_INK;
  const inkDim = spineStyle === "cloth" ? "#cbb78c" : "#dccba4";
  return {
    "--c1": style.c1,
    "--c2": style.c2,
    "--gold": SPINE_GOLD,
    "--ink": SPINE_INK,
    "--fs": style.fontSize,
    "--spine-ink": ink,
    "--spine-ink-dim": inkDim,
    "--foil": foil,
    // Wear is seeded from the same binding identity as the palette, so the
    // lifted copy is exactly as old as the one on the shelf.
    "--wear": String(wear.wear),
    "--fade": String(wear.fade),
    // The scrim's stops have one home in the layout module; the canvas and
    // this gradient both read them.
    "--scrim-gradient": artScrimCss(),
  } as CSSProperties;
}

/** The layout module returns a TitlePlan; the shelf only needs to compare it. */
type TitleLayout = TitlePlan;

function sameLayout(left: TitleLayout | null, right: TitleLayout): boolean {
  if (!left) return false;
  if (left.size !== right.size || left.tracking !== right.tracking) {
    return false;
  }
  if (Boolean(left.short) !== Boolean(right.short)) return false;
  if (!left.columns !== !right.columns) return false;
  if (!left.columns || !right.columns) return true;
  return left.columns.every(
    (column, index) =>
      column.text === right.columns?.[index]?.text &&
      column.tracking === right.columns?.[index]?.tracking,
  );
}

function sameAuthorPlan(
  left: AuthorPlan | null,
  right: AuthorPlan | null,
): boolean {
  if (left === right) return true;
  if (!left || !right) return false;
  return (
    left.size === right.size &&
    left.lines.length === right.lines.length &&
    left.lines.every((line, index) => line === right.lines[index])
  );
}

export function SpineFace({
  book,
  spineStyle = "art",
  generatedSpine,
}: {
  book: Book;
  spineStyle?: SpineStyleName;
  generatedSpine?: string;
}) {
  const chips = planLabelChips(book.labels);
  const author = book.authors[0];
  const titleRef = useRef<HTMLSpanElement>(null);
  const authorRef = useRef<HTMLSpanElement>(null);
  const [layout, setLayout] = useState<TitleLayout | null>(null);
  const [authorPlan, setAuthorPlan] = useState<AuthorPlan | null>(null);
  const strip = generatedSpine || book.spineDataUrl || undefined;
  const showGenerated = Boolean(strip) && paintsArt(spineStyle);

  useLayoutEffect(() => {
    const title = titleRef.current;
    if (!title) return;
    const fit = () => {
      const next = fitSpineTitle(title, book.title, isArt);
      if (next) {
        setLayout((current) => (sameLayout(current, next) ? current : next));
      }
    };
    fit();
    const spine = title.closest<HTMLElement>(".spine");
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    observer?.observe(title);
    if (spine) observer?.observe(spine);
    // Webfonts change the advance width, and therefore the run, after mount.
    let alive = true;
    void document.fonts?.ready.then(() => {
      if (alive) fit();
    });
    return () => {
      alive = false;
      observer?.disconnect();
    };
  }, [book.title, book.spineStyle]);

  const isArt = spineStyle === "art";

  // The Art author gets the full two-line name at a fixed starting size. The
  // shared policy shrinks it in 0.2px steps only when a line would spill out
  // of the scrim's foot; the floor keeps it legible on the narrowest spine.
  useLayoutEffect(() => {
    if (!author) {
      setAuthorPlan(null);
      return;
    }
    const node = authorRef.current;
    const foot = node?.closest<HTMLElement>(".spine-foot");
    if (!node || !foot) return;
    const chipRows = chips.length;
    const chipRow =
      chipRows > LABEL_CHIP.maxRows
        ? LABEL_CHIP.compactRowHeight
        : LABEL_CHIP.rowHeight;
    const chipsHeight = chipRows
      ? chipRows * chipRow + (chipRows - 1) * LABEL_CHIP.gap
      : 0;
    const fit = () => {
      const { measure, dispose } = domTypeMeasure(node, "horizontal");
      try {
        const next = planAuthorFoot(
          author,
          {
            width: foot.clientWidth,
            // The foot's 4/7px padding and 2px gap are CSS: give the policy
            // only the height the author can actually occupy.
            height:
              foot.clientHeight - 11 - (chipsHeight ? chipsHeight + 2 : 0),
          },
          measure,
        );
        setAuthorPlan((current) =>
          sameAuthorPlan(current, next) ? current : next,
        );
      } finally {
        dispose();
      }
    };
    fit();
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    observer?.observe(foot);
    let alive = true;
    void document.fonts?.ready.then(() => {
      if (alive) fit();
    });
    return () => {
      alive = false;
      observer?.disconnect();
    };
  }, [author, book.spineStyle, book.labels, chips.length, isArt]);

  const labelBands =
    book.labels.length > 0 ? (
      <span className="bands">
        {chips.map((chip, index) =>
          chip.more ? (
            <span
              key={`more-${index}`}
              className="lb more"
              data-testid="spine-label-more"
            >
              {chip.code}
            </span>
          ) : (
            <span
              key={`${chip.code}-${index}`}
              className="lb"
              data-testid="spine-label-band"
              data-short={chip.code}
              style={
                {
                  "--lc": chip.colour,
                  "--li": "#f8edd6",
                  backgroundColor: chip.colour,
                } as CSSProperties
              }
              title={chip.name}
            >
              <span className="lb-name">{chip.name}</span>
            </span>
          ),
        )}
      </span>
    ) : null;

  return (
    <>
      {showGenerated && strip ? (
        <img
          className="spine-generated"
          data-testid="spine-generated"
          src={strip}
          alt=""
          draggable={false}
        />
      ) : null}
      {showGenerated ? (
        <span className="spine-smoke" data-testid="spine-scrim" aria-hidden="true" />
      ) : null}
      <span className="dust" data-testid="spine-dust" aria-hidden="true">
        <i className="dust-head" />
        <i className="dust-foot" />
      </span>
      {hasFootContent(book) ? (
        <span className="spine-foot" data-testid="spine-foot">
          {author ? (
            <span
              className="sa"
              ref={authorRef}
              style={
                authorPlan ? { fontSize: `${authorPlan.size}px` } : undefined
              }
            >
              {(authorPlan?.lines ?? [author]).map((line, index, lines) => (
                // The trailing space keeps the full name intact for assistive
                // technology across the two visual lines.
                <span key={index}>
                  {index < lines.length - 1 ? `${line} ` : line}
                </span>
              ))}
            </span>
          ) : null}
          {labelBands}
        </span>
      ) : null}
      <span className="spine-text">
        <span
          className={`st${layout?.columns ? " has-columns" : ""}${
            layout?.short ? " is-short" : ""
          }`}
          ref={titleRef}
          style={
            {
              ...(layout
                ? {
                    fontSize: `${Math.round(layout.size * 100) / 100}px`,
                    letterSpacing: `${Math.round(
                      layout.size * layout.tracking * 100,
                    ) / 100}px`,
                  }
                : null),
            } as CSSProperties
          }
        >
          {layout?.columns
            ? layout.columns.map((column, index) => (
                <span
                  key={index}
                  className="st-col"
                  style={{
                    letterSpacing: `${
                      Math.round(layout.size * column.tracking * 100) / 100
                    }px`,
                  }}
                >
                  {column.text}
                </span>
              ))
            : book.title}
        </span>
      </span>
      {book.readingStatus === "finished" ? (
        <span
          className="gold-ribbon"
          data-testid="spine-gold-ribbon"
          data-book-id={book.id}
          aria-hidden="true"
        />
      ) : null}
      {book.readingStatus === "reading" ? (
        <span
          className="reading-ribbon"
          data-testid="spine-reading-ribbon"
          data-book-id={book.id}
          aria-hidden="true"
        />
      ) : null}
    </>
  );
}

interface SpineProps {
  book: Book;
  dragging: boolean;
  current: boolean;
  generatedSpine?: string;
  spineState?: SpineBookState;
  onOpen: (book: Book) => void;
  onPress: (book: Book, event: ReactPointerEvent<HTMLLIElement>) => void;
}

/**
 * One spine. Filtering and slot recycling must not reconcile the other
 * twenty-odd spines on a shelf, so each book is its own memoised leaf.
 * Callbacks are intentionally excluded: their behaviour is ref-stable and
 * recreating them must not invalidate every book.
 */
export const Spine = memo(function Spine({
  book,
  dragging,
  current,
  generatedSpine,
  spineState,
  onOpen,
  onPress,
}: SpineProps) {
  const statusLabel = STATUS_LABELS[book.readingStatus];
  const style = useMemo(() => shelfSpineStyle(book), [book]);
  // Missing/undefined is the documented Art default; only Cloth and
  // Typography suppress generated art.
  const spineStyle = spineStyleName(book);
  // Art paints the generated strip; Cloth and Typography are
  // the typographic spines rendered below. A rejected fallback never reaches
  // here with a strip. The list payload carries the cached strip; the activity
  // map only supplies live updates from the queue or a manual generation.
  const generatedStrip = generatedSpine || book.spineDataUrl || undefined;
  const showGenerated = Boolean(generatedStrip) && paintsArt(spineStyle);
  const spineNote =
    spineState?.state === "working"
      ? `spine preparing, ${spineState.stage} stage`
      : spineState?.state === "ready"
        ? "spine ready"
        : spineState?.state === "needs-attention"
          ? "cloth spine"
          : "spine waiting";
  return (
    <li
      className={`spine book${dragging ? " is-dragging-source" : ""}${
        showGenerated ? " has-generated" : ""
      }${spineFurnitureClass(book)}`}
      data-testid="spine"
      data-book-id={book.id}
      data-slot={book.slotIndex ?? undefined}
      data-status={book.readingStatus}
      data-style={spineStyle}
      data-current={current || undefined}
      dir={textDirection(book.title) === "rtl" ? "rtl" : undefined}
      data-spine-state={spineState?.state ?? "waiting"}
      data-dragging={dragging || undefined}
      title={`${book.title} — ${statusLabel} — ${spineNote}${
        current ? " — current book" : ""
      }`}
      aria-label={`${book.title}, ${statusLabel}, ${spineNote}${
        current ? ", current book" : ""
      }`}
      aria-current={current ? "page" : undefined}
      aria-grabbed={dragging || undefined}
      role="button"
      tabIndex={0}
      style={
        {
          ...spinePaletteVars(book),
          ...spineReserveVars(book),
          ...spineFurnitureVars(book),
          "--w": `${style.width}px`,
          "--h": `${style.height}px`,
        } as CSSProperties
      }
      onPointerDown={(event) => onPress(book, event)}
      onClick={() => onOpen(book)}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onOpen(book);
        }
      }}
    >
      <SpineFace
        book={book}
        spineStyle={spineStyle}
        generatedSpine={generatedStrip}
      />
      {current ? (
        <span
          className="spine-current"
          data-testid="spine-current"
          aria-hidden="true"
        />
      ) : null}
    </li>
  );
}, areSpineEqual);

function areSpineEqual(prev: SpineProps, next: SpineProps): boolean {
  return (
    prev.book === next.book &&
    prev.dragging === next.dragging &&
    prev.current === next.current &&
    prev.generatedSpine === next.generatedSpine &&
    prev.spineState === next.spineState
  );
}

export const ShelfCase = memo(function ShelfCase({
  shelf,
  books,
  draggedBookId,
  currentBookId,
  generatedSpines,
  spineJobs,
  onOpen,
  onPress,
  onBandPress,
  editMode = false,
  bandPreview = null,
  isOnlyShelf = false, onRemoveShelf, onObjectLifted,
  objects,
  stacks = [],
  onObjectChanged,
  onObjectNotice,
  onObjectCommitted,
  onEditPicture,
  justAddedObjectId = null,
  onDepthBarPinned,
}: ShelfCaseProps) {
  const empty = books.length === 0 && stacks.length === 0;
  // A book lying flat in a pile is drawn by the pile, never as a spine.
  const stacked = useMemo(() => stackedBookIds(stacks), [stacks]);
  const booksById = useMemo(() => {
    const map = new Map<number, Book>();
    for (const book of books) map.set(book.id, book);
    return map;
  }, [books]);
  /**
   * The row's items in order: a standing spine, or a pile at its base book's
   * place. A pile is **one** item spending its footprint, so it and the spines
   * share one honest width budget.
   */
  const row = useMemo(() => {
    const kindOfBase = new Map<number, ShelfStack>();
    for (const stack of stacks) kindOfBase.set(stack.stackId, stack);
    const items: Array<
      | { kind: "spine"; book: Book; key: string }
      | { kind: "stack"; stack: ShelfStack; key: string }
    > = [];
    for (const book of books) {
      const base = kindOfBase.get(book.id);
      if (base) {
        items.push({
          kind: "stack",
          stack: base,
          key: `stack-${base.stackId}`,
        });
        continue;
      }
      if (stacked.has(book.id)) continue;
      items.push({
        kind: "spine",
        book,
        key: `book-${book.id}-${book.slotIndex ?? 0}`,
      });
    }
    return items;
  }, [books, stacks, stacked]);
  const stripRef = useRef<HTMLUListElement>(null);
  // Room is what the case actually is: object drags and placements clamp
  // to the drawn strip measured at gesture time, and the stored `widthPx`
  // stays the backend's budget for board fits. No leftover count is
  // printed: the reader called that badge useless, and a refusal still
  // names the numbers it needs.
  const objectLayerRef = useRef<HTMLDivElement>(null);
  const cavityRef = useRef<HTMLDivElement>(null);
  /** Where every object is painted, so Edit mode can put a hit box above the
   * books. A behind object is otherwise untouchable: the spines own its
   * pixels. */
  const [objectHits, setObjectHits] = useState<
    Array<{ id: number; left: number; top: number; width: number; height: number }>
  >([]);
  const stackBases = useMemo(() => stacks.map((stack) => stack.stackId), [stacks]);
  // Each pile's painted top face, from the pure geometry. The preview and the
  // committed seat both read this, and the pile renders the same number into
  // `data-stack-top-face`, so a chin can never float over a stale box.
  const stackTopFaces = useMemo(() => {
    const faces = new Map<number, number>();
    for (const stack of stacks) {
      const face = pileTopFaceOf(stacks, booksById, stack.stackId);
      if (face !== null) faces.set(stack.stackId, face);
    }
    return faces;
  }, [stacks, booksById]);
  // Each pile's host band for its on-top objects' lateral seat, from the
  // same pure geometry. A live band preview (a turn drag) feeds
  // through, so an object on top rides the drag as it happens and the
  // committed pose paints the same seat at release.
  const stackTopBands = useMemo(
    () => stackTopBandsOf(stacks, booksById, bandPreview),
    [stacks, booksById, bandPreview],
  );
  // The resize observer outlives any one render, so it reads the newest row.
  const booksRef = useRef(books);
  booksRef.current = books;

  /**
   * Make room for a board object before it is dropped: the lean planner pays
   * the object's width while the preview is shown, so the row the reader sees
   * during the drag is the row the drop paints into.
   */
  const reserveBoardObject = useCallback(
    (widthPx: number) => {
      const strip = stripRef.current;
      if (!strip) return;
      poseShelfLeans(strip, shelfBookPoses(booksRef.current), widthPx);
    },
    [],
  );

  const objectDrag = useShelfObjectDrag({
    objects,
    editMode,
    stackBases,
    stackTopFaces,
    stackTopBands,
    onChanged: onObjectChanged,
    onNotice: onObjectNotice,
    onCommitted: onObjectCommitted,
    onBoardReserve: reserveBoardObject,
    onEditPicture,
  });
  // A pinned depth bar outranks the Edit dock: tell the wall, which
  // suspends the dock (and the toast/hint beneath it) while it is open.
  useLayoutEffect(() => {
    onDepthBarPinned?.(objectDrag.pinned);
    // A case recycled while its bar is pinned must not leave the wall
    // believing a bar is open (the Edit dock would never return).
    return () => {
      if (objectDrag.pinned) onDepthBarPinned?.(false);
    };
  }, [objectDrag.pinned, onDepthBarPinned]);
  // An active object drag (not only a pinned bar) owns the dock's slot too.
  useLayoutEffect(() => {
    const lifted = objectDrag.liftedId !== null;
    onObjectLifted?.(lifted);
    return () => { if (lifted) onObjectLifted?.(false); };
  }, [objectDrag.liftedId, onObjectLifted]);
  const boardObjects = objects.filter((object) => object.depth === "board");
  const anchoredObjects = objects.filter((object) => object.depth !== "board");

  /**
   * Lean and foot are planned in that order: the lean planner owns the
   * margins and writes the row's pose, then the foot offsets settle into the
   * seams that row leaves. Neither is ever stored on the DOM as a margin.
   */
  const settle = useCallback((strip: HTMLElement, books: Book[]) => {
    poseShelfLeans(strip, shelfBookPoses(books));
    const requested = new Map<number, number>();
    for (const book of books) {
      if (book.footOffset) requested.set(book.id, book.footOffset);
    }
    applyFootOffsets(strip, requested);
    clampBoardObjectPaint(strip);
  }, []);

  // Lean is planned from the laid-out row, never from a book's identity. The
  // reader's stored angles are the author; the row only clamps. A layout effect
  // runs before paint, so the shelf never flashes upright.
  useLayoutEffect(() => {
    const strip = stripRef.current;
    if (strip) settle(strip, books);
    // `stacks` too: forming or breaking a pile changes the row's items
    // (spines become/leave a stack item) without the book list changing,
    // and the remaining neighbours must repack in the same commit, not
    // keep the previous row's margins until a reload.
  }, [books, objects, stacks, settle]);

  // A shelf case can be recycled at a new width (rotation, a window resize);
  // the row re-settles then, but never on scroll. The foot seam changes with
  // the width, so the offsets are settled again after the re-plan.
  useLayoutEffect(() => {
    const strip = stripRef.current;
    if (!strip) return;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      const current = stripRef.current;
      if (!current) return;
      settle(current, booksRef.current);
    });
    observer.observe(strip);
    return () => observer.disconnect();
  }, [empty, books, objects]);

  // Anchored objects are placed AFTER the lean settle above, in the same
  // commit: a board join/leave re-plans the margins, and placing against
  // the pre-settle offsets painted the object a lean-shift away from its
  // preview (the release-time jump the drift correction then chased).
  useAnchorObjects(objectLayerRef, objects, stackTopFaces, stackTopBands);

  // Edit mode's object hit layer. It is measured after the object layer has
  // placed the anchored objects, so a behind object's box is its painted box;
  // the overlay itself is above the books and paints only a dashed outline.
  useLayoutEffect(() => {
    const cavity = cavityRef.current;
    if (!editMode || !cavity) {
      setObjectHits((current) => (current.length === 0 ? current : []));
      return;
    }
    const measure = () => {
      const origin = cavity.getBoundingClientRect();
      const next = Array.from(
        cavity.querySelectorAll<HTMLElement>(".shelf-object"),
      ).map((element) => {
        const rect = element.getBoundingClientRect();
        return {
          id: Number(element.dataset.objectId),
          left: rect.left - origin.left,
          top: rect.top - origin.top,
          width: rect.width,
          height: rect.height,
        };
      });
      setObjectHits((current) => {
        const same =
          current.length === next.length &&
          current.every(
            (hit, index) =>
              hit.id === next[index]?.id &&
              Math.abs(hit.left - next[index].left) < 0.5 &&
              Math.abs(hit.top - next[index].top) < 0.5 &&
              Math.abs(hit.width - next[index].width) < 0.5 &&
              Math.abs(hit.height - next[index].height) < 0.5,
          );
        return same ? current : next;
      });
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(cavity);
    return () => observer.disconnect();
  }, [editMode, objects, books, stacks, bandPreview]);

  const rowIdOf = (item: (typeof row)[number]) =>
    item.kind === "spine" ? item.book.id : item.stack.stackId;
  const objectsByAnchor = boardObjectsByAnchor(row.map(rowIdOf), stacks, boardObjects);
  const boardObjectAt = (object: ShelfObject) => (
    <BoardObjectSlot
      key={`object-${object.id}`}
      object={object}
      bind={objectDrag.bind}
      interactive={editMode}
      lifted={objectDrag.liftedId === object.id}
      justAdded={justAddedObjectId === object.id}
    />
  );

  return (
    <section
      className={`v4-shelf${empty ? " v4-empty" : ""}${
        editMode ? " is-edit-mode" : ""
      }`}
      data-shelf-id={shelf.id}
      data-testid={empty ? "empty-shelf" : "shelf"}
      data-edit-mode={editMode || undefined}
      aria-label={empty ? "Empty shelf" : `Shelf, ${books.length} books`}
    >
      <div className="v4-case">
        <div className="v4-crown" aria-hidden="true">
          <span className="v4-crest" />
        </div>
        <div
          className="v4-cavity"
          data-shelf-width={shelf.widthPx}
          ref={cavityRef}
        >
          <div className="v4-back" aria-hidden="true" />
          <div className="v4-pil v4-pil-l" aria-hidden="true" />
          <div className="v4-pil v4-pil-r" aria-hidden="true" />
          <div className="v4-lamp" aria-hidden="true" />
          {empty && objects.length === 0 ? (
            <div className="v4-empty-note">
              <span className="e2">Awaiting its first volume</span>
            </div>
          ) : null}
          {/* The row exists even when it is empty: a board piece can be placed
              at the row's end, and Edit/Decorate need a target on every case. */}
          <ul className={`spines v4-books${empty ? " is-empty" : ""}`} ref={stripRef}>
            {row.map((item, slot) => {
              // Slot keys are deliberate: a recycled case updates its existing
              // spine nodes in place instead of replacing eleven subtrees
              // whenever the window crosses a boundary.
              const id = rowIdOf(item);
              return (
                <Fragment key={slot}>
                  {item.kind === "spine" ? (
                    <Spine
                      book={item.book}
                      dragging={draggedBookId === item.book.id}
                      current={currentBookId === item.book.id}
                      generatedSpine={generatedSpines[item.book.id]}
                      spineState={spineJobs[item.book.id]}
                      onOpen={onOpen}
                      onPress={onPress}
                    />
                  ) : (
                    <StackItem
                      stack={item.stack}
                      byId={booksById}
                      liftedBookId={draggedBookId}
                      preview={bandPreview}
                      spineStrips={generatedSpines}
                      onBandPress={onBandPress}
                      onBandTap={(bookId) => {
                        const book = booksById.get(bookId);
                        if (book) onOpen(book);
                      }}
                    />
                  )}
                  {objectsByAnchor.get(id)?.map(boardObjectAt)}
                </Fragment>
              );
            })}
            {objectsByAnchor.get(null)?.map(boardObjectAt)}
          </ul>
          {/* The anchored layer sits above the books (front) or below them
              (behind). Its own z-index is per-object, so one layer holds both
              and the case's clip still owns them. */}
          <div className="v4-objects" ref={objectLayerRef}>
            {anchoredObjects.map((object) => (
              <ShelfObjectView
                key={`object-${object.id}`}
                object={object}
                bind={objectDrag.bind}
                interactive={editMode}
                lifted={objectDrag.liftedId === object.id}
                justAdded={justAddedObjectId === object.id}
              />
            ))}
            {objectDrag.preview}
          </div>
          {editMode ? (
            <div
              className="v4-object-hits"
              data-testid="object-hits"
              aria-hidden="true"
            >
              {objectHits.map((hit) => {
                const object = objects.find((entry) => entry.id === hit.id);
                if (!object) return null;
                return (
                  <div
                    key={hit.id}
                    className={`object-hit${
                      objectDrag.liftedId === object.id ? " is-lifted" : ""
                    }`}
                    data-testid={`object-hit-${object.id}`}
                    data-object-id={object.id}
                    title={`${object.kind} · Edit: move or take off`}
                    style={{
                      left: hit.left,
                      top: hit.top,
                      width: hit.width,
                      height: hit.height,
                    }}
                    {...objectDrag.bind(object)}
                  >
                    {objectDrag.selectedId === object.id ? (
                      <ObjectResizeHandles
                        object={object}
                        onStart={objectDrag.cornerResizeStart}
                      />
                    ) : null}
                  </div>
                );
              })}
            </div>
          ) : null}
          {objectDrag.control}
          {objectDrag.resizeHud}
          {objectDrag.notice && !objectDrag.control ? (
            <p
              className="shelf-object-notice"
              role="status"
              data-testid="object-notice"
            >
              {objectDrag.notice}
            </p>
          ) : null}
        </div>
        <div className="v4-lip" aria-hidden="true" />
        <div className="v4-board">
          {/* Entering Edit is the wall's global pill (WallEditButton), never
              a per-case control. This board carries the removal trash in
              Edit only, and only on a shelf holding nothing at all — no
              books, no objects, no stacks — that is not the only shelf. */}
          {editMode &&
          !isOnlyShelf &&
          onRemoveShelf &&
          books.length === 0 &&
          objects.length === 0 &&
          stacks.length === 0 ? (
            <ShelfRemoveTrash shelf={shelf} onRemove={onRemoveShelf} />
          ) : null}
        </div>
        <div className="v4-plinth" aria-hidden="true" />
      </div>
    </section>
  );
}, areShelfCaseEqual);

function areShelfCaseEqual(prev: ShelfCaseProps, next: ShelfCaseProps): boolean {
  if (prev.shelf !== next.shelf) return false;
  if (prev.editMode !== next.editMode) return false;
  if (prev.onRemoveShelf !== next.onRemoveShelf) return false;
  if (prev.isOnlyShelf !== next.isOnlyShelf) return false;
  if (prev.bandPreview !== next.bandPreview) return false;
  if (prev.justAddedObjectId !== next.justAddedObjectId) return false;
  if (prev.currentBookId !== next.currentBookId) return false;
  if (prev.books.length !== next.books.length) return false;
  for (let index = 0; index < prev.books.length; index += 1) {
    if (prev.books[index] !== next.books[index]) return false;
  }
  // A pile change rewrites the row: the books that stopped standing must stop
  // being drawn as spines, and the pile's bands must re-paint. Compare by value
  // because `setStacks` replaces the array but the pile objects are fresh.
  const prevStacks = prev.stacks ?? [];
  const nextStacks = next.stacks ?? [];
  if (prevStacks.length !== nextStacks.length) return false;
  for (let index = 0; index < prevStacks.length; index += 1) {
    const left = prevStacks[index];
    const right = nextStacks[index];
    if (left.stackId !== right.stackId || left.shelfId !== right.shelfId) {
      return false;
    }
    if (left.bands.length !== right.bands.length) return false;
    for (let band = 0; band < left.bands.length; band += 1) {
      const a = left.bands[band];
      const b = right.bands[band];
      if (
        a.bookId !== b.bookId ||
        a.position !== b.position ||
        a.yawDeg !== b.yawDeg ||
        a.dxPx !== b.dxPx ||
        a.dzPx !== b.dzPx
      ) {
        return false;
      }
    }
  }
  for (const book of prev.books) {
    if (prev.generatedSpines[book.id] !== next.generatedSpines[book.id]) {
      return false;
    }
    if (prev.spineJobs[book.id] !== next.spineJobs[book.id]) return false;
  }
  if (prev.objects.length !== next.objects.length) return false;
  for (let index = 0; index < prev.objects.length; index += 1) {
    const left = prev.objects[index];
    const right = next.objects[index];
    if (
      left.id !== right.id ||
      left.kind !== right.kind ||
      left.depth !== right.depth ||
      left.bookId !== right.bookId ||
      (left.afterBookId ?? null) !== (right.afterBookId ?? null) ||
      left.x !== right.x ||
      objectScalePct(left) !== objectScalePct(right)
    ) {
      return false;
    }
  }
  const prevHasDragged =
    prev.draggedBookId !== null &&
    prev.books.some((book) => book.id === prev.draggedBookId);
  const nextHasDragged =
    next.draggedBookId !== null &&
    next.books.some((book) => book.id === next.draggedBookId);
  return prevHasDragged === nextHasDragged;
}
