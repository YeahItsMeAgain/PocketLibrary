/**
 * Type measurement, fitting and the vertical/horizontal run primitives: the
 * ink guard that samples the art under the type and the RTL-aware run
 * direction.
 */

import { clamp, luminance } from "./geometry";
import type { TitlePlan, TypeMeasure } from "./layout";

export const SERIF = '"Iowan Old Style", Palatino, "Book Antiqua", Georgia, serif';
export const SANS = 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif';

const RTL_PATTERN =
  /[\u0590-\u05ff\u0600-\u06ff\u0700-\u074f\u0750-\u077f\u0780-\u07bf\ufb1d-\ufdff\ufe70-\ufeff]/;
const LTR_PATTERN = /[A-Za-z\u00c0-\u024f\u0400-\u052f]/;

/** The direction of the first strong character, as the browser would guess. */
export function textDirection(text: string): "ltr" | "rtl" {
  for (const char of text) {
    if (RTL_PATTERN.test(char)) return "rtl";
    if (LTR_PATTERN.test(char)) return "ltr";
  }
  return "ltr";
}

const CREAM_INK = "#f2e6c9";
const DARK_INK = "#1a130d";
const CREAM_LUMA = luminance(CREAM_INK);
const DARK_LUMA = luminance(DARK_INK);
const MIN_CONTRAST = 4.5;

export interface RegionStats {
  min: number;
  max: number;
  avg: number;
}

function contrastLuma(a: number, b: number): number {
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

export function samplePixels(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
): RegionStats {
  const fallback: RegionStats = { min: 0.2, max: 0.2, avg: 0.2 };
  try {
    const canvas = ctx.canvas;
    // CSS coordinates are transformed by the canvas DPR scale; getImageData
    // wants the backing-store pixels.
    const transform = ctx.getTransform();
    const scaleX = Math.abs(transform.a) || 1;
    const scaleY = Math.abs(transform.d) || 1;
    const dx = transform.e;
    const dy = transform.f;
    const sx = clamp(
      Math.floor(x * scaleX + dx),
      0,
      Math.max(0, canvas.width - 1),
    );
    const sy = clamp(
      Math.floor(y * scaleY + dy),
      0,
      Math.max(0, canvas.height - 1),
    );
    const sw = clamp(Math.ceil(width * scaleX), 1, canvas.width - sx);
    const sh = clamp(Math.ceil(height * scaleY), 1, canvas.height - sy);
    const data = ctx.getImageData(sx, sy, sw, sh).data;
    let min = 1;
    let max = 0;
    let sum = 0;
    let count = 0;
    for (let index = 0; index < data.length; index += 4) {
      const r = data[index] / 255;
      const g = data[index + 1] / 255;
      const b = data[index + 2] / 255;
      const channel = (value: number) =>
        value <= 0.03928
          ? value / 12.92
          : Math.pow((value + 0.055) / 1.055, 2.4);
      const luma = 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
      min = Math.min(min, luma);
      max = Math.max(max, luma);
      sum += luma;
      count += 1;
    }
    if (count === 0) return fallback;
    return { min, max, avg: sum / count };
  } catch {
    return fallback;
  }
}

/**
 * Choose ink and a hairline halo from the pixels behind the type. The ink is
 * whichever of cream or dark clears the better worst-case contrast; when the
 * art is mid-tone and no raw ink clears 4.5:1, the opposite extreme becomes a
 * thin halo around the glyphs. Nothing is filled behind the type.
 */
export function guardInk(stats: RegionStats): {
  ink: string;
  halo: string;
  contrast: number;
  usedHalo: boolean;
} {
  const creamWorst = Math.min(
    contrastLuma(CREAM_LUMA, stats.max),
    contrastLuma(CREAM_LUMA, stats.min),
  );
  const darkWorst = Math.min(
    contrastLuma(DARK_LUMA, stats.max),
    contrastLuma(DARK_LUMA, stats.min),
  );
  const useCream = creamWorst >= darkWorst;
  const best = Math.max(creamWorst, darkWorst);
  const inkLuma = useCream ? CREAM_LUMA : DARK_LUMA;
  const haloLuma = useCream ? DARK_LUMA : CREAM_LUMA;
  const haloContrast = contrastLuma(inkLuma, haloLuma);
  // A mid-tone backdrop cannot give either raw ink 4.5:1, so the halo carries
  // the contrast. Light and dark art still report their measured raw contrast.
  const usedHalo = best < MIN_CONTRAST;
  return {
    ink: useCream ? CREAM_INK : DARK_INK,
    halo: useCream ? DARK_INK : CREAM_INK,
    contrast: usedHalo ? haloContrast : best,
    usedHalo,
  };
}

/* ------------------------------------------- canvas + measured type --- */

interface TextMetrics {
  adv: number;
  ink: number;
}

/** One measured run of spine type. `height` runs down the spine. */
export interface SpineBlock {
  x: number;
  y: number;
  width: number;
  height: number;
  fs: number;
  lines: number;
  /** Letter tracking in em, as painted. Optional for older callers. */
  track?: number;
}

/** What a renderer reports for the canvas data attributes and the tests. */
export interface RenderMeta {
  direction: "ltr" | "rtl";
  scrim: boolean;
  /** The deepest painted scrim alpha, 0 when none. */
  scrimAlpha: number;
  /** The scrim's head and tail alphas, when it is a gradient. */
  scrimHead?: number;
  scrimTail?: number;
  contrast: number;
  /** The union of the title and author runs. */
  block: { x: number; y: number; width: number; height: number };
  /** The title run filling the spine, from the head to the author. */
  title: SpineBlock;
  /** The author run below the title, or null when the book has no author. */
  author: SpineBlock | null;
  /** The rule and initials at the base. */
  colophon: { x: number; y: number; width: number; height: number };
  /** True when the title and author run down the spine. */
  vertical: boolean;
  /**
   * The Art foot zone: the scrim's deepest portion that holds the author and
   * chips. It is not an opaque band.
   */
  foot?: { top: number; bottom: number };
  /** The art's painted bounds (full height on S1), 0 when no art is painted. */
  art?: { top: number; bottom: number };
  /** The clear head band reserved by the status mark at the head. */
  headReserve?: number;
  /** The status mark, when the book has one and the face can paint it. */
  mark?: {
    kind: "gold-ribbon" | "reading-ribbon";
    x: number;
    y: number;
    width: number;
    height: number;
  };
  /**
   * Which way the glyphs face down the spine. Typography uses the shelf face
   * (`top-down`); the older cloth treatment reads `bottom-up`.
   */
  textOrientation?: "top-down" | "bottom-up";
  /** The exact text painted in the Art label chips, in paint order. */
  labelChips?: string[];
}

let measureContext: CanvasRenderingContext2D | null = null;

export function metrics(
  text: string,
  family: string,
  weight: number,
  track: number,
): TextMetrics {
  if (!measureContext) {
    measureContext = document.createElement("canvas").getContext("2d");
  }
  if (!measureContext) {
    const length = Math.max(1, String(text).length);
    return { adv: length * 0.5 + track * length, ink: 0.8 };
  }
  measureContext.font = `${weight || 400} 100px ${family}`;
  const measured = measureContext.measureText(text);
  const ascent =
    typeof measured.actualBoundingBoxAscent === "number"
      ? measured.actualBoundingBoxAscent
      : 72;
  const descent =
    typeof measured.actualBoundingBoxDescent === "number"
      ? measured.actualBoundingBoxDescent
      : 20;
  const chars = Math.max(1, String(text).length);
  return {
    adv: measured.width / 100 + track * chars,
    ink: (ascent + descent) / 100,
  };
}

/**
 * The canvas face's `TypeMeasure` adapter. The policy asks only for the run
 * length in em at zero tracking; the canvas's own font metrics supply it.
 */
export function canvasMeasure(family: string, weight: number): TypeMeasure {
  return { advance: (text) => metrics(text, family, weight, 0).adv };
}

interface VerticalFit {
  fs: number;
  lines: string[];
  stacked: boolean;
  limiting: number;
  /** The longest line, measured down the spine. */
  length: number;
  /** The run's thickness across the spine. */
  thickness: number;
  /** Per-line letter tracking in em, when the plan tracks each column. */
  tracks?: number[];
}

/** Turn a shared title plan into a canvas vertical run. */
export function planToVertical(
  plan: TitlePlan,
  title: string,
  family: string,
  weight: number,
): VerticalFit {
  const lines = plan.columns?.map((column) => column.text.replace(/\s+$/, "")) ?? [
    title,
  ];
  const tracks =
    plan.columns?.map((column) => column.tracking) ?? [plan.tracking];
  const measured = lines.map((line, index) =>
    metrics(line, family, weight, tracks[index]),
  );
  const ink = Math.max(...measured.map((entry) => entry.ink));
  const lineGap = 1.08;
  return {
    fs: plan.size,
    lines,
    stacked: lines.length > 1,
    limiting: 1,
    length: Math.max(...measured.map((entry) => entry.adv)) * plan.size,
    thickness: (lines.length > 1 ? 2 * lineGap : 1) * ink * plan.size,
    tracks,
  };
}

export function fitVertical(
  text: string,
  options: {
    family: string;
    weight: number;
    track: number;
    thick: number;
    length: number;
    maxSize: number;
    minSize: number;
  },
): VerticalFit {
  const one = metrics(text, options.family, options.weight, options.track);
  const byThickness = (options.thick * 0.965) / Math.max(0.05, one.ink);
  const byLength = (options.length * 0.968) / Math.max(0.05, one.adv);
  let fs = Math.min(options.maxSize, byThickness, byLength);
  fs = Math.max(options.minSize, Math.floor(fs * 40) / 40);
  let adv = one.adv * fs;
  // The floor is a legibility goal, not a licence to clip: if a single long
  // word still overflows at the minimum, shrink it until the run fits.
  for (let attempt = 0; attempt < 24 && adv > options.length * 0.999; attempt += 1) {
    fs *= 0.96;
    adv = one.adv * fs;
  }
  const thickNeed = one.ink * fs;
  return {
    fs,
    lines: [text],
    stacked: false,
    limiting: Math.max(adv / options.length, thickNeed / options.thick),
    length: adv,
    thickness: thickNeed,
  };
}

export function setTracking(ctx: CanvasRenderingContext2D, value: string) {
  const spaced = ctx as CanvasRenderingContext2D & { letterSpacing?: string };
  if ("letterSpacing" in spaced) spaced.letterSpacing = value;
}

export function drawVertical(
  ctx: CanvasRenderingContext2D,
  fit: VerticalFit,
  cx: number,
  cy: number,
  color: string,
  options: {
    family: string;
    weight: number;
    track: number;
    lineGap?: number;
  },
) {
  const lineGap = options.lineGap ?? 1.08;
  ctx.save();
  ctx.translate(cx, cy);
  ctx.rotate(-Math.PI / 2);
  ctx.fillStyle = color;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.font = `${options.weight} ${fit.fs}px ${options.family}`;
  const lineHeight = fit.fs * lineGap;
  fit.lines.forEach((line, index) => {
    const track = fit.tracks?.[index] ?? options.track;
    setTracking(ctx, `${(track * fit.fs).toFixed(2)}px`);
    ctx.fillText(line, 0, (index - (fit.lines.length - 1) / 2) * lineHeight);
  });
  ctx.restore();
}

/**
 * Draw a fitted run down the spine, first character at the top.
 *
 * LTR rotates +90 degrees (the `vertical-rl` turn): right becomes down, so the
 * logical first glyph stays at the head. RTL rotates -90 degrees with a right
 * anchor, which maps the right-to-left run onto the same top-to-bottom flow
 * without reversing the glyphs. Both keep the run centred on the spine's
 * width; `centerY` centres the measured run in its band.
 */
export function drawVerticalRun(
  ctx: CanvasRenderingContext2D,
  fit: VerticalFit,
  cx: number,
  centerY: number,
  color: string,
  options: {
    family: string;
    weight: number;
    track: number;
    direction: "ltr" | "rtl";
    lineGap?: number;
    /** A hairline outline drawn under the fill, never a block. */
    halo?: { color: string; width: number };
  },
) {
  const lineGap = options.lineGap ?? 1.08;
  const rtl = options.direction === "rtl";
  const spacing = fit.fs * lineGap;
  ctx.save();
  ctx.direction = options.direction;
  ctx.fillStyle = color;
  ctx.font = `${options.weight} ${fit.fs}px ${options.family}`;
  ctx.textAlign = rtl ? "right" : "left";
  ctx.textBaseline = "middle";
  fit.lines.forEach((line, index) => {
    const track = fit.tracks?.[index] ?? options.track;
    const length = metrics(line, options.family, options.weight, track).adv * fit.fs;
    // vertical-rl stacks lines right-to-left, so the first line is the right
    // column for both LTR and RTL. Direction changes the inline run, not the
    // column order.
    const offset = (index - (fit.lines.length - 1) / 2) * spacing;
    ctx.save();
    ctx.translate(cx - offset, centerY - length / 2);
    ctx.rotate(rtl ? -Math.PI / 2 : Math.PI / 2);
    setTracking(ctx, `${(track * fit.fs).toFixed(2)}px`);
    if (options.halo) {
      ctx.save();
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.lineWidth = options.halo.width;
      ctx.strokeStyle = options.halo.color;
      ctx.strokeText(line, 0, 0);
      ctx.restore();
    }
    ctx.fillText(line, 0, 0);
    ctx.restore();
  });
  ctx.restore();
}

interface HorizontalFit {
  fs: number;
  lines: string[];
  family: string;
  weight: number;
  track: number;
}

export function drawHorizontal(
  ctx: CanvasRenderingContext2D,
  fit: HorizontalFit,
  x: number,
  y: number,
  color: string,
  options: { align?: CanvasTextAlign; gap?: number } = {},
) {
  const gap = options.gap ?? 1.05;
  ctx.save();
  ctx.fillStyle = color;
  ctx.textAlign = options.align ?? "left";
  ctx.textBaseline = "top";
  ctx.font = `${fit.weight} ${fit.fs}px ${fit.family}`;
  setTracking(ctx, `${((fit.track || 0) * fit.fs).toFixed(2)}px`);
  fit.lines.forEach((line, index) =>
    ctx.fillText(line, x, y + index * fit.fs * gap),
  );
  ctx.restore();
}
