import type { Book, Shelf } from "../platform";
import {
  memo,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  SPINE_GOLD,
  SPINE_INK,
  STATUS_LABELS,
  shelfMark,
  shelfSpineStyle,
} from "./spine";
import {
  LABEL_CHIP,
  artScrimCss,
  labelChipReserve,
  planAuthorFoot,
  planLabelChips,
  planTitle,
  type AuthorPlan,
  type TitlePlan,
  type TypeMeasure,
} from "./spine/layout";
import { planLeans, spineWear } from "./spine/dressing";
import { textDirection } from "./spineRenderer";
import type { SpineBookState } from "./spineActivity";

/**
 * Plan and apply a row's scattered leans.
 *
 * The lean is a property of the row, so this runs after layout, after
 * measuring the spines as they actually sit. Previous leans and margins are
 * cleared first, both so the plan sees natural widths and so a re-plan is
 * deterministic. The transform transition is suspended for the writes: this
 * runs before paint, and a re-plan must not animate the whole row.
 */
function poseShelfLeans(strip: HTMLElement): void {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  if (spines.length === 0) return;

  const transitions = spines.map((spine) => spine.style.transition);
  for (const spine of spines) spine.style.transition = "none";

  for (const spine of spines) {
    spine.style.setProperty("--lean", "0deg");
    spine.style.transformOrigin = "";
    spine.style.marginLeft = "";
    spine.style.marginRight = "";
  }
  // Commit the cleared row before measuring, so a previous lean's reserve can
  // never make the next measurement narrower than the declared width.
  void strip.offsetWidth;

  const plan = planLeans(
    spines.map((spine) => ({
      id: Number(spine.dataset.bookId),
      width: spine.offsetWidth,
      height: spine.offsetHeight,
    })),
    strip.clientWidth,
  );

  for (const spine of spines) {
    const lean = plan.get(Number(spine.dataset.bookId));
    if (!lean) {
      spine.style.setProperty("--lean", "0deg");
      spine.style.transformOrigin = "";
      continue;
    }
    spine.style.setProperty("--lean", `${lean.direction * lean.degrees}deg`);
    // The pivot is the foot corner on the lean side; the other foot corner
    // lifts, so the lowest corner stays on the board.
    spine.style.transformOrigin =
      lean.direction > 0 ? "100% 100%" : "0% 100%";
    if (lean.direction > 0) spine.style.marginRight = `${lean.footOut}px`;
    else spine.style.marginLeft = `${lean.footOut}px`;
  }

  // Establish the posed row while transitions are off, then restore them.
  // Resolving each spine's computed transform matters: the lean changes no
  // layout, so a layout flush alone can leave the new value uncommitted and
  // the restored transition then animates the whole row.
  for (const spine of spines) void spine.offsetWidth;
  for (const spine of spines) void getComputedStyle(spine).transform;
  spines.forEach((spine, index) => {
    spine.style.transition = transitions[index];
  });
}

interface ShelfCaseProps {
  shelf: Shelf;
  books: Book[];
  draggedBookId: number | null;
  generatedSpines: Record<number, string>;
  spineJobs: Record<number, SpineBookState>;
  onOpen: (book: Book) => void;
  onPress: (book: Book, event: ReactPointerEvent<HTMLLIElement>) => void;
}

const TYPOGRAPHY = "typography" as const;
type SpineStyleName = "art" | "cloth" | typeof TYPOGRAPHY;

/**
 * A missing or unknown style is the Art default.
 */
export function spineStyleName(book: Book): SpineStyleName {
  const value = book.spineStyle as string | undefined;
  return value === "cloth" || value === TYPOGRAPHY ? value : "art";
}

export function paintsArt(spineStyle: SpineStyleName): boolean {
  return spineStyle === "art";
}

/** Art's deep scrim foot exists when there is anything to put in it. */
export function hasFootContent(book: Book): boolean {
  return Boolean(book.authors[0]) || book.labels.length > 0;
}

/** Non-band faces need to know what sits below the title block. */
export function spineFurnitureClass(book: Book): string {
  return `${book.labels.length > 0 ? " has-labels" : ""}${
    book.labels.length > 2 ? " many-labels" : ""
  }`;
}

export function spineFurnitureVars(book: Book): CSSProperties {
  const chips = planLabelChips(book.labels).length;
  return { "--label-count": chips } as CSSProperties;
}

/** Reserved layout space; a missing author/labels collapses the foot. */
export function spineReserveVars(book: Book): CSSProperties {
  // Cloth and Typography reserve the space actually occupied by their chips,
  // so the title+author group can centre in what is left instead of a guessed
  // 50px. Art's foot is the scrim's darkest 30%, so it needs no reserve.
  const chips = planLabelChips(book.labels).length;
  const chipRow =
    chips > LABEL_CHIP.maxRows
      ? LABEL_CHIP.compactRowHeight
      : LABEL_CHIP.rowHeight;
  return {
    "--lower-reserve": `${labelChipReserve(chips)}px`,
    // The band and chip row sizes have one home in the layout module; the
    // stylesheet reads them from here.
    "--band-row": `${LABEL_CHIP.bandRowHeight}px`,
    "--band-gap": `${LABEL_CHIP.bandGap}px`,
    "--band-inset": `${LABEL_CHIP.bandInset}px`,
    "--chip-row": `${chipRow}px`,
    "--chip-gap": `${LABEL_CHIP.gap}px`,
  } as CSSProperties;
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

/**
 * The DOM face's `TypeMeasure` adapter: a detached, unwrapped probe at 100px
 * in the node's own font, measured on the axis the run is painted on. The
 * space itself (clientHeight/clientWidth) is measured by the caller; the
 * policy is the layout module's.
 */
function domTypeMeasure(
  element: HTMLElement,
  axis: "vertical" | "horizontal",
): { measure: TypeMeasure; dispose: () => void } {
  const style = getComputedStyle(element);
  // A detached probe measures the unwrapped run at any candidate size without
  // disturbing the rendered title (and works before the columns exist).
  const probe = document.createElement("span");
  probe.setAttribute("aria-hidden", "true");
  probe.style.position = "absolute";
  probe.style.top = "0";
  probe.style.left = "-9999px";
  probe.style.visibility = "hidden";
  probe.style.pointerEvents = "none";
  probe.style.writingMode =
    axis === "vertical" ? "vertical-rl" : "horizontal-tb";
  probe.style.textOrientation = "mixed";
  probe.style.whiteSpace = "nowrap";
  probe.style.fontFamily = style.fontFamily;
  probe.style.fontSize = "100px";
  probe.style.fontWeight = style.fontWeight;
  probe.style.fontStyle = style.fontStyle;
  probe.style.fontVariantCaps = style.fontVariantCaps;
  probe.style.direction = style.direction === "rtl" ? "rtl" : "ltr";
  probe.style.unicodeBidi = "isolate";
  probe.style.letterSpacing = "0px";
  document.body.appendChild(probe);
  return {
    measure: {
      advance(text: string): number {
        probe.textContent = text;
        const range = document.createRange();
        range.selectNodeContents(probe);
        const rect = range.getBoundingClientRect();
        return (axis === "vertical" ? rect.height : rect.width) / 100;
      },
    },
    dispose: () => probe.remove(),
  };
}

/**
 * Measure the rendered title box, then let the shared policy decide the run.
 * The DOM face still measures real space; the rule is not duplicated here.
 */
function fitSpineTitle(
  element: HTMLSpanElement,
  title: string,
  fillRun: boolean,
): TitleLayout | null {
  const spine = element.closest<HTMLElement>(".spine");
  if (!spine) return null;
  const run = element.clientHeight;
  if (run < 24) return null;
  const width = spine.clientWidth || 30;
  // The shelf rhythm is measured against the title element's full box, which is
  // taller than its content box (padding/line height).
  const boxRun = element.getBoundingClientRect().height || run;
  const { measure, dispose } = domTypeMeasure(element, "vertical");
  try {
    return planTitle(title, { run, boxRun, width, fillRun }, measure);
  } finally {
    dispose();
  }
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
        <i className="dh" />
        <i className="df" />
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
      dir={textDirection(book.title) === "rtl" ? "rtl" : undefined}
      data-spine-state={spineState?.state ?? "waiting"}
      data-dragging={dragging || undefined}
      title={`${book.title} — ${statusLabel} — ${spineNote}`}
      aria-label={`${book.title}, ${statusLabel}, ${spineNote}`}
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
    </li>
  );
}, areSpineEqual);

function areSpineEqual(prev: SpineProps, next: SpineProps): boolean {
  return (
    prev.book === next.book &&
    prev.dragging === next.dragging &&
    prev.generatedSpine === next.generatedSpine &&
    prev.spineState === next.spineState
  );
}

export const ShelfCase = memo(function ShelfCase({
  shelf,
  books,
  draggedBookId,
  generatedSpines,
  spineJobs,
  onOpen,
  onPress,
}: ShelfCaseProps) {
  const mark = shelfMark(shelf.ordinal);
  const empty = books.length === 0;
  const full = books.length >= shelf.capacity && shelf.ordinal > 0;
  const stripRef = useRef<HTMLUListElement>(null);

  // Lean is planned from the laid-out row, never from a book's identity. A
  // layout effect runs before paint, so the shelf never flashes upright.
  useLayoutEffect(() => {
    const strip = stripRef.current;
    if (strip) poseShelfLeans(strip);
  }, [books]);

  // A shelf case can be recycled at a new width (rotation, a window resize);
  // the row re-settles then, but never on scroll.
  useLayoutEffect(() => {
    const strip = stripRef.current;
    if (!strip || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      const current = stripRef.current;
      if (current) poseShelfLeans(current);
    });
    observer.observe(strip);
    return () => observer.disconnect();
  }, [empty]);

  return (
    <section
      className={`v4-shelf${empty ? " v4-empty" : ""}`}
      data-shelf-id={shelf.id}
      data-testid={empty ? "empty-shelf" : "shelf"}
      aria-label={
        empty ? `Shelf ${mark}, empty` : `Shelf ${mark}, ${books.length} books`
      }
    >
      <div className="v4-case">
        <div className="v4-crown" aria-hidden="true">
          <span className="v4-crest" />
        </div>
        <div className="v4-cavity">
          <div className="v4-back" aria-hidden="true" />
          <div className="v4-pil v4-pil-l" aria-hidden="true" />
          <div className="v4-pil v4-pil-r" aria-hidden="true" />
          <div className="v4-lamp" aria-hidden="true" />
          {empty ? (
            <div className="v4-empty-note">
              <span className="e1">Shelf {mark}</span>
              <span className="e2">Awaiting its first volume</span>
            </div>
          ) : (
            <ul className="spines v4-books" ref={stripRef}>
              {books.map((book, slot) => (
                // Slot keys are deliberate: a recycled case updates its
                // existing spine nodes in place instead of replacing eleven
                // subtrees whenever the window crosses a boundary.
                <Spine
                  key={slot}
                  book={book}
                  dragging={draggedBookId === book.id}
                  generatedSpine={generatedSpines[book.id]}
                  spineState={spineJobs[book.id]}
                  onOpen={onOpen}
                  onPress={onPress}
                />
              ))}
            </ul>
          )}
        </div>
        <div className="v4-lip" aria-hidden="true" />
        <div className="v4-board">
          <span className="v4-plate">Shelf {mark}</span>
          {full ? (
            <span className="v4-full">
              Full · {books.length}/{shelf.capacity}
            </span>
          ) : null}
        </div>
        <div className="v4-plinth" aria-hidden="true" />
      </div>
    </section>
  );
}, areShelfCaseEqual);

function areShelfCaseEqual(prev: ShelfCaseProps, next: ShelfCaseProps): boolean {
  if (prev.shelf !== next.shelf) return false;
  if (prev.books.length !== next.books.length) return false;
  for (let index = 0; index < prev.books.length; index += 1) {
    if (prev.books[index] !== next.books[index]) return false;
  }
  for (const book of prev.books) {
    if (prev.generatedSpines[book.id] !== next.generatedSpines[book.id]) {
      return false;
    }
    if (prev.spineJobs[book.id] !== next.spineJobs[book.id]) return false;
  }
  const prevHasDragged =
    prev.draggedBookId !== null &&
    prev.books.some((book) => book.id === prev.draggedBookId);
  const nextHasDragged =
    next.draggedBookId !== null &&
    next.books.some((book) => book.id === next.draggedBookId);
  return prevHasDragged === nextHasDragged;
}
