import {
  clampPoses,
  leanFootOut,
  planLeanRow,
  type BookPoses,
  type PoseRoom,
  type SpineBox,
} from "./dressing";

/**
 * The row a book was last posed in, kept so the reader's control can ask the
 * same clamp the shelf will apply. Keyed by book id; a re-pose overwrites.
 */
interface RowSnapshot {
  boxes: readonly SpineBox[];
  availableWidth: number;
  gap: number;
  poses: BookPoses;
}

const lastRows = new Map<number, RowSnapshot>();

/** What a chosen angle would become, and the room behind the answer. */
export interface LeanRoom {
  /** The signed angle the row can actually apply. */
  appliedDeg: number;
  /** The wedge the requested angle needs, px. */
  needPx: number;
  /** The room the row can give leans, px. */
  freePx: number;
}

/**
 * The largest angle the mounted row can render for one book.
 *
 * Runs the same whole-row clamp the shelf runs, with the reader's proposed
 * angle in place of the stored one. `null` means this book's shelf is not
 * mounted (the wall windows its cases), so the caller cannot promise a fit.
 */
export function affordableLean(
  bookId: number,
  wantedDeg: number,
): LeanRoom | null {
  const row = lastRows.get(bookId);
  if (!row) return null;
  const poses = new Map(row.poses);
  poses.set(bookId, wantedDeg);
  const room = clampPoses(row.boxes, row.availableWidth, row.gap, poses);
  const applied = room.row.get(bookId) ?? 0;
  // Fold to 0.1° and treat anything under half a degree as upright, matching
  // the render clamp exactly: never store an angle the shelf will shrink.
  const tenths = Math.trunc(Math.abs(applied) * 10) / 10;
  const appliedDeg =
    tenths < 0.5 ? 0 : Math.sign(applied) * tenths;
  const box = row.boxes.find((item) => item.id === bookId);
  return {
    appliedDeg,
    needPx: box ? leanFootOut(box.height, Math.abs(wantedDeg)) : 0,
    freePx: room.freePx,
  };
}


/**
 * The gap the mounted row actually leaves between two spines. The planner must
 * count that real space rather than assume the stylesheet's usual 1px, because
 * a recycled case or a different shelf can be laid out with another gap.
 */
function measuredGap(spines: readonly HTMLElement[]): number {
  for (let index = 1; index < spines.length; index += 1) {
    const previous = spines[index - 1];
    const current = spines[index];
    // Only a pair standing directly beside each other measures the flex
    // seam: a board object's slot between two spines is row spend the
    // caller already subtracts (`objectSpend`), never seam gap. Counting
    // it as gap made the whole lean plan depend on where a board piece
    // happened to stand, so margins (and every seat measured from them)
    // shifted when the piece moved to another seam.
    if (previous.nextElementSibling !== current) continue;
    const gap =
      current.offsetLeft - (previous.offsetLeft + previous.offsetWidth);
    if (gap >= 0) return gap;
  }
  // No two spines stand beside each other (a slot between every pair):
  // the stylesheet's own column gap is the seam the planner assumes.
  const strip = spines[0]?.parentElement;
  return strip
    ? Number.parseFloat(getComputedStyle(strip).columnGap) || 0
    : 0;
}

/**
 * The reader's stored leans for one shelf, keyed by book id.
 *
 * Absence is upright; the shelf passes the whole book list so a pose on a book
 * that has just moved into this case is picked up on the next layout.
 */
export function shelfBookPoses(books: readonly { id: number; leanDeg?: number }[]): BookPoses {
  const poses = new Map<number, number>();
  for (const book of books) {
    if (book.leanDeg) poses.set(book.id, book.leanDeg);
  }
  return poses;
}

/**
 * Plan and apply a row's leans: the reader's poses, then the scatter the row
 * still affords.
 *
 * The reader's angle is the author; the row only clamps. Every pose is scaled
 * by one common factor when the row cannot afford the wedges, so a stored
 * preset never overflows the case while each book looks individually legal. The
 * clamp's room is returned so the caller can say, honestly, what it could not
 * afford.
 *
 * The lean is a property of the row, so this runs after layout, after
 * measuring the spines as they actually sit. Previous leans and margins are
 * cleared first, both so the plan sees natural widths and so a re-plan is
 * deterministic. The transform transition is suspended for the writes: this
 * runs before paint, and a re-plan must not animate the whole row.
 */
export function poseShelfLeans(
  strip: HTMLElement,
  poses: BookPoses = new Map(),
  /**
   * Room a row item about to join the row will spend, px (negative when an
   * item already in the row is about to leave it, gap included). An object
   * drag sets this when its lane changes so the row makes room — or gives
   * room back — *before* the drop measures its anchor: the lean the board
   * change costs is paid while the preview is shown, so the preview's
   * position and the committed position are the same number.
   */
  reservePx = 0,
  /**
   * A provisional angle for one book, written by a lean drag. The row clamps
   * it exactly as it will clamp the stored angle, and the applied value is
   * returned in `room.row`. `record` is false for such a preview, so the
   * next request's `affordableLean` still asks the last *committed* row.
   */
  preview?: { bookId: number; deg: number },
  record = true,
): PoseRoom | null {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  if (spines.length === 0) return null;

  // A board object is a row item too: its slot sits after the spines in the
  // same flex row, so a lean's reserved margin must not push the object's
  // box past the strip's right edge. The seam and the object's widths are
  // computed below, after the previous leverages are cleared.
  const objectItems = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .v4-board-object"),
  );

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

  const boxes = spines.map((spine) => ({
    id: Number(spine.dataset.bookId),
    width: spine.offsetWidth,
    height: spine.offsetHeight,
  }));
  // The seam between the cleared spines (a previous lean's margin is gone).
  const gap = measuredGap(spines);
  // Every board item spends its width and one seam (the flex row gaps
  // *between* all items, so k objects add k seams); a board item about to be
  // dropped spends the same before it lands.
  const objectSpend =
    objectItems.reduce((sum, item) => sum + item.offsetWidth, 0) +
    objectItems.length * gap;
  // A positive reserve is a row item about to join (its width plus its seam
  // gap). A NEGATIVE reserve is a row item about to leave: the caller has
  // already included the gap, and subtracting it gives the spend back, so
  // the plan matches the layout after the piece leaves the board row.
  const reserve = reservePx > 0 ? reservePx + gap : reservePx;
  const availableWidth = strip.clientWidth - objectSpend - reserve;
  const effective = preview
    ? new Map(poses).set(preview.bookId, preview.deg)
    : poses;
  const { leans: plan, room } = planLeanRow(
    boxes,
    availableWidth,
    gap,
    effective,
  );
  // `lastRows` is the clamp a later pose request replays: store the numbers
  // the plan actually ran on, so its answer agrees with the shelf's.
  for (const [index, spine] of spines.entries()) {
    if (record) {
      lastRows.set(Number(spine.dataset.bookId), {
        boxes,
        availableWidth,
        gap,
        poses,
      });
    }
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
    // A lean-side margin reserves the wedge at the FOOT, separating the
    // bottoms by footOut. That is only right when the lean runs into the
    // frame at a row end, where nothing exists for the head to rest on.
    // Mid-row, the head rests toward its neighbour instead: bottoms stay
    // at the plain column gap and the tops meet. (Reserving mid-row left
    // a book-width empty slot wherever a leaning book's neighbour changed
    // — e.g. Killing Kate and a leaning Rock Paper Scissors left 40 px
    // apart after the books between them moved shelves.)
    if (lean.direction > 0) {
      if (index === spines.length - 1) {
        spine.style.marginRight = `${lean.footOut}px`;
      }
    } else if (index === 0) {
      spine.style.marginLeft = `${lean.footOut}px`;
    }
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
  return room;
}

/**
 * Paint one book's provisional lean and return the angle the row can render.
 *
 * The drag calls this on every move. It uses the *stored* poses plus this one
 * override, so a drag never compounds its own clamp, and it does not rewrite
 * `lastRows`: the honest answer to a later request is still the committed row.
 */
export function previewShelfLean(
  strip: HTMLElement,
  poses: BookPoses,
  bookId: number,
  deg: number,
): number {
  const room = poseShelfLeans(
    strip,
    poses,
    0,
    { bookId, deg },
    false,
  );
  return room?.row.get(bookId) ?? 0;
}

/** The row clamp's fit margin, mirrored here for the single-book preview. */
const SINGLE_FIT_MARGIN_PX = 2;

/**
 * Paint ONLY one book's provisional lean, clamped against the room the
 * neighbours' committed poses leave, and return the signed angle applied.
 *
 * The whole-row preview (`previewShelfLean`) rewrites every spine's lean and
 * margins on each move, so a neighbour visibly rotates and slides while a
 * book is being leaned. The drag invariant forbids that: mid-gesture only the
 * source book's own paint may move. This preview therefore freezes every
 * spine's layout exactly as committed — margins are read as spent room,
 * never written, not even the source's (a margin write on the source would
 * push its followers in the flex row) — and the source only rotates about
 * its own foot corner. Its wedge reaches into the neighbour's painted space
 * transiently; the margin that reserves that wedge is written by the
 * whole-row settle when the release commits the stored angle.
 */
export function previewSingleShelfLean(
  strip: HTMLElement,
  bookId: number,
  deg: number,
): number {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  const target = spines.find(
    (spine) => Number(spine.dataset.bookId) === bookId,
  );
  if (!target) return 0;
  const height = target.offsetHeight;
  if (height <= 0) return 0;

  // The flex seam between uprights, read without clearing any margin: the
  // stylesheet's column gap is the upright seam the row clamp assumes.
  const gap = Number.parseFloat(getComputedStyle(strip).columnGap) || 0;
  const objectItems = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .v4-board-object"),
  );
  const objectSpend =
    objectItems.reduce((sum, item) => sum + item.offsetWidth, 0) +
    objectItems.length * gap;
  const availableWidth = strip.clientWidth - objectSpend;
  const upright =
    spines.reduce((sum, spine) => sum + spine.offsetWidth, 0) +
    Math.max(0, spines.length - 1) * gap;
  const marginPx = (element: HTMLElement) => {
    const style = getComputedStyle(element);
    return (
      (Number.parseFloat(style.marginLeft) || 0) +
      (Number.parseFloat(style.marginRight) || 0)
    );
  };
  const othersSpend = spines.reduce(
    (sum, spine) => (spine === target ? sum : sum + marginPx(spine)),
    0,
  );
  const freePx = Math.max(
    0,
    availableWidth - upright - othersSpend - SINGLE_FIT_MARGIN_PX,
  );

  const bounded = Math.max(-10, Math.min(10, deg));
  let applied = Math.abs(bounded) < 0.5 ? 0 : bounded;
  if (applied !== 0 && leanFootOut(height, Math.abs(applied)) > freePx) {
    // footOut is monotone in the angle, so bisect the largest fit.
    let low = 0;
    let high = Math.abs(applied);
    for (let step = 0; step < 24; step += 1) {
      const mid = (low + high) / 2;
      if (leanFootOut(height, mid) <= freePx) low = mid;
      else high = mid;
    }
    applied = Math.sign(applied) * low;
    if (Math.abs(applied) < 0.5) applied = 0;
  }

  const transition = target.style.transition;
  target.style.transition = "none";
  // Margins frozen mid-gesture (see the doc above): only the lean rotation
  // about the source's own foot corner changes.
  if (applied === 0) {
    target.style.setProperty("--lean", "0deg");
    target.style.transformOrigin = "";
  } else {
    target.style.setProperty("--lean", `${applied}deg`);
    target.style.transformOrigin = applied > 0 ? "100% 100%" : "0% 100%";
  }
  void target.offsetWidth;
  target.style.transition = transition;
  return applied;
}
