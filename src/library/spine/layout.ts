/**
 * One layout policy for both faces of a spine.
 *
 * A Spine is drawn twice: as DOM on the Shelf and as canvas in the Studio.
 * The rules that decide how a Book's title, author, label codes and scrim are
 * laid out live here, once. Each face supplies a small `TypeMeasure` adapter
 * for its own text engine (a DOM range or canvas `measureText`), measures the
 * space it actually has, and paints the returned plan.
 *
 * The module is React-free and canvas-free so it can be exercised directly.
 */

import { SPINE_HEIGHT, SPINE_WIDTH } from "../../spineSpec.ts";
import { spineLabelAbbr } from "../spine.ts";

/* ------------------------------------------------------------- geometry */

/** One home for the 52 x 236 strip: `src/spineSpec.ts`. */
export const SPINE_W = SPINE_WIDTH;
export const SPINE_H = SPINE_HEIGHT;

/* ---------------------------------------------------------- type measure */

/**
 * The one thing a face must tell the policy: how long a run of type is in its
 * own text engine, in em at zero tracking. Everything else (sizes, tracking,
 * columns, reserves) is policy.
 */
export interface TypeMeasure {
  /** Natural run length of `text` in em, at zero letter tracking. */
  advance(text: string): number;
}

/** Count the visible characters of a run, collapsing runs of whitespace. */
export function titleChars(text: string): number {
  return Math.max(1, Array.from(text.replace(/\s+/g, " ").trim()).length);
}

/**
 * The balanced two-line split the Art author and the two-column title share.
 * The split minimises the difference in run length, so neither line is left
 * half empty. A one-word run cannot split.
 */
function splitBalanced(
  text: string,
  measure: TypeMeasure,
): { left: string; right: string } | null {
  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length < 2) return null;
  let best: { left: string; right: string; difference: number } | null = null;
  for (let index = 1; index < words.length; index += 1) {
    const left = words.slice(0, index).join(" ");
    const right = words.slice(index).join(" ");
    const difference = Math.abs(measure.advance(left) - measure.advance(right));
    if (!best || difference < best.difference) {
      best = { left, right, difference };
    }
  }
  return best ? { left: best.left, right: best.right } : null;
}

/* ------------------------------------------------------------ the title */

/**
 * The title rules, read down the spine. A single column is preferred down to
 * the readable floor; only a title that cannot fit one column at that size is
 * split across two balanced columns. A title too short to fill the run is not
 * spread into letters: it keeps a hairline track and centres.
 */
export const TITLE = {
  /** A title never sets larger than this, on either face. */
  maxSize: 11.8,
  /** Below this the type stops reading as a title. */
  minSize: 2.8,
  /** The spine's own width caps a narrow book's title. */
  widthFactor: 0.44,
  widthFloor: 9.6,
  /** One column is preferred all the way down to this size. */
  readableSize: 6.4,
  /** A short column tracked to the full run spreads "Man" into "M a n". */
  maxTracking: 0.12,
  /** The canvas's hairline track, kept when a run is too short to fill. */
  shortTracking: 0.012,
  /** A one-column run is filled to this share of the box. */
  runFill: 0.92,
  /** Each two-column half is filled to this share. */
  columnFill: 0.94,
  /** Below this capped fill a run counts as short and keeps its glyphs together. */
  minFill: 0.8,
} as const;

export interface TitleBox {
  /** The length of the title box down the spine, px. */
  run: number;
  /**
   * The title element's full box length, padding and line height included, px.
   * The shelf rhythm is measured against this, not the content box; it defaults
   * to `run` for faces that measure no padding.
   */
  boxRun?: number;
  /** The spine's width, px; caps the glyph size on a narrow book. */
  width: number;
  /** A face may cap the size below the shared 11.8 when its run is thinner. */
  maxSize?: number;
  /**
   * The Art face grows a run that cannot reach the shelf rhythm at the tracking
   * cap, up to a fifth larger. Cloth and Typography keep their centred block,
   * so they leave this off.
   */
  fillRun?: boolean;
}

export interface TitleColumn {
  text: string;
  /** Letter tracking for this column, in em. */
  tracking: number;
}

export interface TitlePlan {
  /** Glyph size, px. */
  size: number;
  /** Letter tracking for a one-column run, in em. */
  tracking: number;
  /** A balanced two-column run, or null for one column. */
  columns: ReadonlyArray<TitleColumn> | null;
  /** A run too short to fill: keep the glyphs together and centre the run. */
  short: boolean;
}

/**
 * Plan the title run for a measured box.
 *
 * One column is preferred. A title that fits the run at the maximum size is
 * tracked out to fill it, up to `maxTracking`; a title too short to reach
 * `minFill` keeps `shortTracking` and is centred instead. Only a title that
 * cannot fit one column at `readableSize` is split into two balanced columns,
 * each tracked independently to the same run.
 */
export function planTitle(
  title: string,
  box: TitleBox,
  measure: TypeMeasure,
): TitlePlan {
  const chars = titleChars(title);
  const maxSize = Math.min(
    box.maxSize ?? TITLE.maxSize,
    Math.max(TITLE.widthFloor, box.width * TITLE.widthFactor),
  );
  const target = box.run * TITLE.runFill;
  const columnTarget = box.run * TITLE.columnFill;
  const boxRun = box.boxRun ?? box.run;
  // One pixel of headroom: the range measurement rounds down by a fraction.
  const minRun = boxRun * TITLE.minFill + 1;
  const trainingTo = (em: number) =>
    Math.min(TITLE.maxTracking, Math.max(0, em));
  const advance = measure.advance(title);
  const naturalMax = advance * maxSize;

  if (naturalMax <= target) {
    // On the Art face the run is measured against the full box. A title whose
    // capped run still falls short of the shelf rhythm is grown, by at most a
    // fifth, rather than left as a short centred block; Cloth and Typography
    // keep the hairline track and centre.
    const short = box.fillRun
      ? naturalMax / boxRun < 0.36
      : naturalMax < target * 0.75;
    if (short) {
      // A genuinely short title keeps its glyphs together, but on the Art face
      // it still grows into the shelf's glyph size: hairline tracking spreads
      // `Found` into letters, a larger size does not.
      const size = box.fillRun
        ? maxSize * Math.min(1.2, minRun / Math.max(1, naturalMax))
        : maxSize;
      return {
        size,
        tracking: TITLE.shortTracking,
        columns: null,
        short: true,
      };
    }
    const runTarget = box.fillRun ? minRun : target;
    const tracking = trainingTo((runTarget - naturalMax) / (chars * maxSize));
    const filled = naturalMax + tracking * chars * maxSize;
    if (box.fillRun && filled < minRun) {
      // The cap cannot reach the shelf rhythm at this width; grow the glyphs
      // just enough.
      const size = maxSize * Math.min(1.2, minRun / Math.max(1, filled));
      return {
        size,
        tracking: TITLE.maxTracking,
        columns: null,
        short: false,
      };
    }
    return { size: maxSize, tracking, columns: null, short: false };
  }

  // One column, shrunk just enough for the run to fit at the readable floor.
  const needed = maxSize * (target / naturalMax);
  if (needed >= TITLE.readableSize) {
    const size = Math.min(maxSize, needed);
    const natural = advance * size;
    return {
      size,
      tracking: trainingTo(
        ((box.fillRun ? minRun : target) - natural) / (chars * size),
      ),
      columns: null,
      short: false,
    };
  }

  // Two columns: shrink until the whole run is two columns long, then split
  // at the word boundary that balances the two halves.
  let size = maxSize;
  let natural = naturalMax;
  const twoColumnLimit = columnTarget * 2;
  for (let attempt = 0; attempt < 4 && natural > twoColumnLimit; attempt += 1) {
    size = Math.max(TITLE.minSize, size * (twoColumnLimit / natural) * 0.98);
    natural = advance * size;
  }

  const parts = splitBalanced(title, measure);
  if (!parts) {
    // A single long word cannot become two columns. Shrink one column until
    // it fits rather than returning a run that overflows the title box.
    let single = size;
    for (
      let attempt = 0;
      attempt < 12 && advance * single > target;
      attempt += 1
    ) {
      single *= 0.97;
    }
    // The floor is a legibility goal, not a licence to clip: if the word still
    // overflows at 2.8px, the last resort is smaller type.
    for (
      let attempt = 0;
      attempt < 40 && advance * single > target;
      attempt += 1
    ) {
      single *= 0.94;
    }
    return {
      size: single,
      tracking: trainingTo(
        ((box.fillRun ? minRun : target) - advance * single) / (chars * single),
      ),
      columns: null,
      short: false,
    };
  }

  // A short word at the split can make one half longer than the run; shrink
  // until both halves fit.
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const longest =
      Math.max(measure.advance(parts.left), measure.advance(parts.right)) *
      size;
    if (longest <= target) break;
    size = Math.max(TITLE.minSize, size * (target / longest) * 0.99);
  }

  const leftText = `${parts.left} `;
  const rightText = parts.right;
  const leftLength = measure.advance(leftText) * size;
  const rightLength = measure.advance(rightText) * size;
  const columnTracking = (length: number, text: string) =>
    trainingTo(
      ((box.fillRun ? minRun : columnTarget) - length) / (titleChars(text) * size),
    );
  return {
    size,
    tracking: 0,
    columns: [
      // The trailing space keeps the title's text content intact across the
      // column break; it is invisible in the rendered run.
      { text: leftText, tracking: columnTracking(leftLength, leftText) },
      { text: rightText, tracking: columnTracking(rightLength, rightText) },
    ],
    short: false,
  };
}

/* ----------------------------------------------------------- the author */

/**
 * The Art foot's author: the full name over two balanced lines, horizontal.
 * It starts at 6.2px and drops in 0.2px steps only when a line would overflow.
 */
export const AUTHOR = {
  size: 6.2,
  step: 0.2,
  /** The smallest size either face sets the foot author at. */
  floor: 4.2,
  /** Glyphs are fitted to this share of the foot width. */
  fill: 0.96,
  lineHeight: 1.02,
} as const;

export interface AuthorBox {
  /** The usable width of the foot, px. */
  width: number;
  /** The author's share of the foot height, px, when the face knows it. */
  height?: number;
}

export interface AuthorPlan {
  /** Glyph size, px. */
  size: number;
  /** One or two lines, balanced at a word boundary. */
  lines: string[];
}

export function planAuthorFoot(
  author: string,
  box: AuthorBox,
  measure: TypeMeasure,
): AuthorPlan | null {
  const text = author.trim();
  if (!text) return null;
  const split = splitBalanced(text, measure);
  const lines = split ? [split.left, split.right] : [text];
  const widest = Math.max(...lines.map((line) => measure.advance(line)));
  const fits = (size: number) =>
    widest * size <= box.width * AUTHOR.fill + 1e-6 &&
    (box.height === undefined ||
      lines.length * size * AUTHOR.lineHeight <= box.height + 1e-6);
  let size = AUTHOR.size;
  while (size > AUTHOR.floor + 1e-9 && !fits(size)) {
    size = Math.round((size - AUTHOR.step) * 10) / 10;
  }
  return { size: Math.max(AUTHOR.floor, size), lines };
}

/* ------------------------------------------------------- the label codes */

/**
 * A label's spine code is a 4-5 letter abbreviation, painted as a full-width
 * row: up to two codes plus a gold `+N` overflow row.
 */
export const LABEL_CHIP = {
  /** Codes shown before the overflow row. */
  maxRows: 2,
  /** Art foot row height and gap, px. */
  rowHeight: 9,
  /** The tighter row when a third, `+N` chip is worn. */
  compactRowHeight: 8,
  gap: 1,
  /** Art chips span the strip less a 4px inset on each side. */
  width: SPINE_WIDTH - 8,
  inset: 4,
  /** Art chip type: shrink to fit, never truncate until the floor. */
  fontMax: 5,
  fontMin: 3.2,
  fontStep: 0.2,
  padding: 3,
  track: 0.02,
  /** The gold `+N` row. */
  moreColour: "#d8b976",
  /** The shelf's Cloth and Typography bands: 13px rows, 2px gaps, 8px inset. */
  bandRowHeight: 13,
  bandGap: 2,
  bandInset: 8,
  bandTail: 2,
  /** The lower reserve when a book wears no labels. */
  emptyReserve: 26,
} as const;

export interface LabelChip {
  /** The visible 4-5 letter code, or `+N`. */
  code: string;
  /** The label's full name, for the DOM's accessible title. */
  name: string;
  colour: string;
  /** True for the gold overflow row. */
  more: boolean;
}

/**
 * The chips a book wears: up to two label codes, then one gold `+N` row when
 * more labels are attached. Both faces paint this same plan.
 */
export function planLabelChips(
  labels: ReadonlyArray<{ name: string; colour: string }>,
): LabelChip[] {
  const entries: LabelChip[] = labels
    .slice(0, LABEL_CHIP.maxRows)
    .map((label) => ({
      code: spineLabelAbbr(label.name),
      name: label.name,
      colour: label.colour,
      more: false,
    }));
  const hidden = labels.length - entries.length;
  if (hidden > 0) {
    entries.push({
      code: `+${hidden}`,
      name: `+${hidden}`,
      colour: LABEL_CHIP.moreColour,
      more: true,
    });
  }
  return entries;
}

/**
 * The lower space a shelf spine must leave for its Cloth/Typography label
 * bands: the bands themselves, their gaps and the 8px inset, or the default
 * reserve when there are none.
 */
export function labelChipReserve(count: number): number {
  if (count <= 0) return LABEL_CHIP.emptyReserve;
  return (
    LABEL_CHIP.bandInset +
    count * LABEL_CHIP.bandRowHeight +
    (count - 1) * LABEL_CHIP.bandGap +
    LABEL_CHIP.bandTail
  );
}

/* ------------------------------------------------------------ the scrim */

/** The warm near-black Art scrim, head to tail. No filter, no blend. */
export const ART_SCRIM = {
  head: 0.64,
  mid: 0.72,
  tail: 0.84,
} as const;

/** The scrim's stops, shared by the canvas gradient and the shelf CSS. */
export const ART_SCRIM_STOPS: ReadonlyArray<{
  at: number;
  colour: string;
}> = [
  { at: 0, colour: `rgba(22, 13, 8, ${ART_SCRIM.head})` },
  { at: 0.45, colour: `rgba(20, 12, 7, ${ART_SCRIM.mid})` },
  { at: 1, colour: `rgba(14, 8, 4, ${ART_SCRIM.tail})` },
];

/** The shelf's `.spine-smoke` background, from the same stops. */
export function artScrimCss(): string {
  const stops = ART_SCRIM_STOPS.map(
    (stop) => `${stop.colour} ${stop.at * 100}%`,
  ).join(", ");
  return `linear-gradient(180deg, ${stops})`;
}
