import { memo, useMemo, type CSSProperties, type PointerEvent as ReactPointerEvent } from "react";

import type { Book, ShelfStack } from "../platform";
import { shelfSpineStyle } from "./spine";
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

/** The colours one band paints, read off the book's own binding. */
function bandColours(book: Book | undefined): Record<FaceName, string> {
  if (!book) {
    return {
      front: "#2a2433",
      back: "#141019",
      left: "#141019",
      right: "#141019",
      top: "#3a3244",
      bottom: "#141019",
    };
  }
  const style = shelfSpineStyle(book);
  return {
    // The cover is the top face, lit slightly above the boards.
    top: style.c1,
    front: style.c2,
    back: style.c2,
    left: style.c2,
    right: style.c2,
    bottom: style.c2,
  };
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
    const geometry = stackGeometry(stack, byId);
    return {
      width: laid.width,
      height: laid.height,
      topFace: laid.topFace,
      bands: laid.bands.map((band) => ({
        ...band,
        bookId: stack.bands[band.index].bookId,
        colours: bandColours(byId.get(stack.bands[band.index].bookId)),
      })),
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
            {renderBandLabel(stack, band.index, band.faces, byId)}
          </g>
        ))}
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
  const maxWidth = longEdge * 0.88;
  const need = book.title.length * 0.52 * titleSize;
  if (need > maxWidth) titleSize = Math.max(4, titleSize * (maxWidth / need));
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
  const colours = bandColours(book);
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
      {layout.bands.map((laid) =>
        laid.faces.map((face) => (
          <polygon
            key={`${laid.index}-${face.name}`}
            points={face.points
              .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
              .join(" ")}
            fill={colours[face.name]}
            stroke="rgba(0,0,0,.45)"
            strokeWidth={0.55}
          />
        )),
      )}
    </svg>
  );
});
