import { memo, useMemo, type CSSProperties, type PointerEvent as ReactPointerEvent } from "react";

import type { Book, ShelfStack } from "../platform";
import { shelfSpineStyle } from "./spine";
import { mix } from "./spine/geometry";
import {
  STACK_PITCH_DEG,
  bandOf,
  layoutPile,
  pileFootprint,
  pileHeight,
  pileTopFace,
  type Band,
  type FaceName,
} from "./stackPose";

/**
 * A stack of books lying flat, drawn as its own projection.
 *
 * The pile has its own camera — pitched 10° above the board — while the
 * standing spines stay flat at 0° (`stack-pose.md`). That split is the whole
 * decision: the cover only exists above φ = 0, so the pile gets a camera the
 * uprights do not, and the uprights pay nothing.
 *
 * A pile is one **row item**, exactly as wide as its footprint, so the flex row
 * places it beside the spines and it cannot paint over a standing book. The
 * uprights remain the flat DOM spines they already are.
 */

/**
 * One band's binding colours, read off the book itself, with the surface
 * treatment the agreed prototype (`free.html`'s `.band`) carries: the front
 * (spine) face is a c1→c2 vertical gradient, the top (cover) face is the
 * board lightened toward cream, and the ends are darkened cover board —
 * never cream page block (the two-pitch README's trap).
 */
interface BandPalette {
  c1: string;
  c2: string;
  top: string;
  end: string;
  frontId: string;
  sheenId: string;
}

function bandPalette(
  book: Book | undefined,
  frontId: string,
  sheenId: string,
): BandPalette {
  const style = book
    ? shelfSpineStyle(book)
    : { c1: "#3a3244", c2: "#141019" };
  return {
    c1: style.c1,
    c2: style.c2,
    top: mix(style.c1, "#f4e6c4", 0.22),
    end: mix(style.c2, "#000000", 0.15),
    frontId,
    sheenId,
  };
}

function bandColours(palette: BandPalette): Record<FaceName, string> {
  return {
    front: `url(#${palette.frontId})`,
    back: palette.end,
    left: palette.end,
    right: palette.end,
    top: palette.top,
    bottom: palette.end,
  };
}

/** The gradient defs one band's faces reference. */
function BandDefs({ palette }: { palette: BandPalette }) {
  return (
    <>
      <linearGradient id={palette.frontId} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor={palette.c1} />
        <stop offset="1" stopColor={palette.c2} />
      </linearGradient>
      <linearGradient id={palette.sheenId} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="rgba(255,255,255,.14)" />
        <stop offset="1" stopColor="rgba(255,255,255,0)" />
      </linearGradient>
    </>
  );
}

/** The cloth weave one pile shares: two 1px stripes in a 2px tile. */
function WeavePattern({ id }: { id: string }) {
  return (
    <pattern id={id} width="2" height="2" patternUnits="userSpaceOnUse">
      <rect width="1" height="2" fill="rgba(255,255,255,.03)" />
      <rect x="1" width="1" height="2" fill="rgba(0,0,0,.05)" />
    </pattern>
  );
}

export { bandOf } from "./stackPose";

/** A pile's bands, bottom-first, in the physical terms the geometry needs. */
export function stackBands(
  stack: ShelfStack,
  byId: ReadonlyMap<number, Book>,
): Band[] {
  return stack.bands.map((band) => bandOf(byId.get(band.bookId), band));
}

export interface StackGeometry {
  /** The pile's footprint: the width it spends in the row. */
  width: number;
  /** How tall it paints from the board, cover included. */
  height: number;
  /** Where an object's chin touches, from the board. */
  topFace: number;
}

/** A pile's three numbers, from the bands it holds. */
export function stackGeometry(
  stack: ShelfStack,
  byId: ReadonlyMap<number, Book>,
): StackGeometry {
  const bands = stackBands(stack, byId);
  return {
    width: pileFootprint(bands),
    height: pileHeight(bands),
    topFace: pileTopFace(bands),
  };
}

/**
 * The painted height of a pile's top face, for a `top` object's seat.
 * `null` when the shelf has no such pile, so no object can float in the air.
 */
export function pileTopFaceOf(
  stacks: readonly ShelfStack[],
  byId: ReadonlyMap<number, Book>,
  stackId: number | null,
): number | null {
  if (stackId === null) return null;
  const stack = stacks.find((candidate) => candidate.stackId === stackId);
  if (!stack) return null;
  return stackGeometry(stack, byId).topFace;
}

/** Every book lying flat in a pile, so the row does not draw it as a spine. */
export function stackedBookIds(stacks: readonly ShelfStack[]): Set<number> {
  const ids = new Set<number>();
  for (const stack of stacks) {
    for (const band of stack.bands) ids.add(band.bookId);
  }
  return ids;
}

interface StackItemProps {
  stack: ShelfStack;
  byId: ReadonlyMap<number, Book>;
  /** The band the reader is lifting, so it fades in place. */
  liftedBookId?: number | null;
  /** One band's provisional pose while a lean drag turns it. */
  preview?: { bookId: number; yawDeg: number; dxPx: number } | null;
  /** Called when the reader presses a band, to lift it out or reorder it. */
  onBandPress?: (
    bookId: number,
    stackId: number,
    event: ReactPointerEvent<SVGGElement>,
  ) => void;
}

/**
 * One pile as a row item: as wide as its footprint, as tall as it paints, with
 * the board as its floor. A flex item of exactly this size is what makes the
 * pile and the spines share one honest row.
 */
export const StackItem = memo(function StackItem({
  stack,
  byId,
  liftedBookId,
  preview = null,
  onBandPress,
}: StackItemProps) {
  const layout = useMemo(() => {
    // A lean drag poses one band live: substitute its provisional turn and
    // stagger before the pile is projected, so the turn the finger makes is
    // the turn the pile paints, and its footprint follows.
    const posed =
      preview && stack.bands.some((band) => band.bookId === preview.bookId)
        ? {
            ...stack,
            bands: stack.bands.map((band) =>
              band.bookId === preview.bookId
                ? { ...band, yawDeg: preview.yawDeg, dxPx: preview.dxPx }
                : band,
            ),
          }
        : stack;
    const bands = stackBands(posed, byId);
    const laid = layoutPile(bands);
    // Mid-drag the pile's box is the committed box: a provisional turn may
    // widen the painted bands, but the row item must not resize and push its
    // neighbours before the release commits (the drag invariant). The posed
    // bands paint centred in the committed box, bottom-aligned, and may
    // overflow it; the committed footprint takes over at release.
    const base =
      posed === stack ? laid : layoutPile(stackBands(stack, byId));
    const geometry = stackGeometry(stack, byId);
    return {
      width: base.width,
      height: base.height,
      topFace: base.topFace,
      offsetX: (base.width - laid.width) / 2,
      offsetY: base.height - laid.height,
      bands: laid.bands.map((band) => {
        const bookId = stack.bands[band.index].bookId;
        const palette = bandPalette(
          byId.get(bookId),
          `stack-front-${stack.stackId}-${band.index}`,
          `stack-sheen-${stack.stackId}-${band.index}`,
        );
        return {
          ...band,
          bookId,
          palette,
          colours: bandColours(palette),
        };
      }),
      // The geometry is the same numbers; keep it in the object so a caller can
      // read a pile's footprint and top face without recomputing bands.
      geometry,
    };
  }, [stack, byId, preview]);

  const viewBoxWidth = Math.max(1, Math.ceil(layout.width) + 1);
  const viewBoxHeight = Math.max(1, Math.ceil(layout.height) + 1);
  const title = stack.bands
    .map((band) => byId.get(band.bookId)?.title ?? `book ${band.bookId}`)
    .join(", ");

  return (
    <li
      className="v4-stack-item"
      // The pile is addressed by its base book: an object on top names this id,
      // and the anchor walk finds it exactly as it finds a spine.
      data-book-id={stack.stackId}
      data-testid="stack"
      data-stack-id={stack.stackId}
      data-stack-width={layout.width}
      data-stack-height={Math.ceil(layout.height)}
      data-stack-top-face={Math.ceil(layout.topFace)}
      style={{ "--stack-w": `${layout.width}px` } as CSSProperties}
      title={`A stack of ${stack.bands.length} books, bottom first: ${title}`}
    >
      <svg
        className="v4-stack"
        viewBox={`0 0 ${viewBoxWidth} ${viewBoxHeight}`}
        width={viewBoxWidth}
        height={viewBoxHeight}
        preserveAspectRatio="none"
        aria-label={`Stack of ${stack.bands.length} books, bottom first: ${title}`}
        role="img"
      >
        <ellipse
          data-testid="stack-contact-shadow"
          cx={layout.width / 2}
          cy={layout.height - 2}
          rx={layout.width * 0.42}
          ry={5}
          fill="rgba(0,0,0,.55)"
        />
        <defs>
          {layout.bands.map((band) => (
            <BandDefs key={band.index} palette={band.palette} />
          ))}
          <WeavePattern id={`stack-weave-${stack.stackId}`} />
        </defs>
        <g
          transform={
            layout.offsetX || layout.offsetY
              ? `translate(${layout.offsetX.toFixed(2)} ${layout.offsetY.toFixed(2)})`
              : undefined
          }
        >
        {layout.bands.map((band) => (
          <g
            key={band.index}
            className="v4-stack-band"
            data-testid="stack-band"
            data-book-id={band.bookId}
            data-position={band.index}
            opacity={liftedBookId === band.bookId ? 0.2 : 1}
            onPointerDown={
              onBandPress
                ? (event) => onBandPress(band.bookId, stack.stackId, event)
                : undefined
            }
          >
            {band.faces.map((face) => (
              <polygon
                key={face.name}
                points={face.points
                  .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                  .join(" ")}
                fill={band.colours[face.name]}
                stroke="rgba(0,0,0,.45)"
                strokeWidth={0.55}
              />
            ))}
            {/* Cloth weave over front and top, then the cover's sheen. */}
            {band.faces
              .filter((face) => face.name === "front" || face.name === "top")
              .map((face) => (
                <polygon
                  key={`weave-${face.name}`}
                  points={face.points
                    .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                    .join(" ")}
                  fill={`url(#stack-weave-${stack.stackId})`}
                  stroke="none"
                  pointerEvents="none"
                />
              ))}
            {band.faces
              .filter((face) => face.name === "top")
              .map((face) => (
                <polygon
                  key="sheen-top"
                  points={face.points
                    .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                    .join(" ")}
                  fill={`url(#${band.palette.sheenId})`}
                  stroke="none"
                  pointerEvents="none"
                />
              ))}
            {renderBandLabel(stack, band.index, band.faces, byId)}
          </g>
        ))}
        </g>
      </svg>
    </li>
  );
});

/**
 * The lettering on one band.
 *
 * A yawed band's face is a slanted parallelogram, so horizontal text can never
 * fit: the label rotates onto the band's long axis, is sized to the face's true
 * perpendicular height, and is clipped by an **untransformed** parent polygon —
 * the clip lives outside the rotation, which is what stops a long title
 * bleeding across the neighbouring book.
 */
function renderBandLabel(
  stack: ShelfStack,
  index: number,
  faces: Array<{ name: FaceName; points: Array<{ x: number; y: number }> }>,
  byId: ReadonlyMap<number, Book>,
) {
  const band = stack.bands[index];
  const book = byId.get(band.bookId);
  if (!book) return null;
  const face = faces.find((candidate) => candidate.name === "front");
  if (!face) return null;
  const [a, b, c, d] = face.points;
  const longEdge = Math.hypot(b.x - a.x, b.y - a.y) || 1;
  const triangle = (
    p: { x: number; y: number },
    q: { x: number; y: number },
    r: { x: number; y: number },
  ) => Math.abs((q.x - p.x) * (r.y - p.y) - (r.x - p.x) * (q.y - p.y)) / 2;
  const faceHeight = (triangle(a, b, c) + triangle(a, c, d)) / longEdge;
  if (faceHeight < 6) return null;
  const angle = (Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI;
  const centreX = (a.x + b.x + c.x + d.x) / 4;
  const centreY = (a.y + b.y + c.y + d.y) / 4;
  const withAuthor = faceHeight >= 22;
  let titleSize = faceHeight * (withAuthor ? 0.42 : 0.54);
  const authorSize = titleSize * 0.54;
  // Shear allowance: on a yawed face the text block's ends ride up/down the
  // parallelogram, so the usable width shrinks by the face's own slant.
  const maxWidth = Math.max(
    longEdge * 0.5,
    longEdge * 0.88 -
      faceHeight * Math.abs(Math.tan((angle * Math.PI) / 180)),
  );
  const need = book.title.length * 0.52 * titleSize;
  if (need > maxWidth) titleSize = Math.max(4.5, titleSize * (maxWidth / need));
  // Gold end rules, 6px in from each end of the spine face — the prototype's
  // hairlines framing the lettering (free.html `.band::after`).
  const ruleInset = longEdge / 2 - 6;
  const ruleHalf = faceHeight / 2;
  const clipId = `stack-clip-${stack.stackId}-${index}`;
  return (
    <>
      <defs>
        <clipPath id={clipId}>
          <polygon
            points={face.points
              .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
              .join(" ")}
          />
        </clipPath>
      </defs>
      <g clipPath={`url(#${clipId})`}>
        <g
          transform={`translate(${centreX.toFixed(2)} ${centreY.toFixed(2)}) rotate(${angle.toFixed(2)})`}
        >
          <line
            x1={-ruleInset}
            y1={-ruleHalf}
            x2={-ruleInset}
            y2={ruleHalf}
            stroke="rgba(232,203,143,.72)"
            strokeWidth={1}
          />
          <line
            x1={ruleInset}
            y1={-ruleHalf}
            x2={ruleInset}
            y2={ruleHalf}
            stroke="rgba(232,203,143,.72)"
            strokeWidth={1}
          />
          <text
            textAnchor="middle"
            fontFamily="Georgia, serif"
            fontSize={titleSize.toFixed(2)}
            fontWeight={600}
            fill="#f4e6c4"
            opacity={0.95}
            y={withAuthor ? -authorSize * 0.1 : titleSize * 0.34}
          >
            {book.title.toUpperCase()}
          </text>
          {withAuthor ? (
            <text
              textAnchor="middle"
              fontFamily="system-ui, sans-serif"
              fontSize={authorSize.toFixed(2)}
              letterSpacing={0.8}
              fill="#dccba4"
              opacity={0.72}
              y={authorSize * 1.4}
            >
              {(book.authors[0] ?? "").toUpperCase()}
            </text>
          ) : null}
        </g>
      </g>
    </>
  );
}

/** The pitch the pile is drawn at, exposed so a test can assert the camera. */
export const STACK_LAYER_PITCH_DEG = STACK_PITCH_DEG;

/**
 * One lying band, drawn for the drag ghost.
 *
 * A band is not a spine: lifting one must not paint a standing book, or the
 * gesture reads as a reorder. The ghost is the same pitched projection the pile
 * uses, so the book the reader is holding looks exactly like the one they took
 * out of the pile.
 */
export const BandGhost = memo(function BandGhost({
  book,
  band,
}: {
  book: Book;
  band: ShelfStack["bands"][number];
}) {
  const layout = useMemo(() => layoutPile([bandOf(book, band)]), [book, band]);
  // The ghost shares the pile's surface treatment; its gradient ids are
  // keyed by the book so a ghost never collides with a pile's defs.
  const palette = bandPalette(
    book,
    `stack-front-ghost-${book.id}`,
    `stack-sheen-ghost-${book.id}`,
  );
  const colours = bandColours(palette);
  const weaveId = `stack-weave-ghost-${book.id}`;
  const width = Math.max(1, Math.ceil(layout.width) + 1);
  const height = Math.max(1, Math.ceil(layout.height) + 1);
  return (
    <svg
      className="v4-stack band-ghost"
      data-testid="stack-band-ghost"
      viewBox={`0 0 ${width} ${height}`}
      width={width}
      height={height}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <defs>
        <BandDefs palette={palette} />
        <WeavePattern id={weaveId} />
      </defs>
      {layout.bands.map((laid) => (
        <g key={laid.index}>
          {laid.faces.map((face) => (
            <polygon
              key={`${laid.index}-${face.name}`}
              points={face.points
                .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                .join(" ")}
              fill={colours[face.name]}
              stroke="rgba(0,0,0,.45)"
              strokeWidth={0.55}
            />
          ))}
          {laid.faces
            .filter((face) => face.name === "front" || face.name === "top")
            .map((face) => (
              <polygon
                key={`weave-${face.name}`}
                points={face.points
                  .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                  .join(" ")}
                fill={`url(#${weaveId})`}
                stroke="none"
                pointerEvents="none"
              />
            ))}
          {laid.faces
            .filter((face) => face.name === "top")
            .map((face) => (
              <polygon
                key="sheen-top"
                points={face.points
                  .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                  .join(" ")}
                fill={`url(#${palette.sheenId})`}
                stroke="none"
                pointerEvents="none"
              />
            ))}
        </g>
      ))}
    </svg>
  );
});
