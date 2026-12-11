import { memo, useMemo, type CSSProperties, type PointerEvent as ReactPointerEvent } from "react";

import type { Book, ShelfStack } from "../platform";
import { paintsArt, shelfSpineStyle, spineStyleName } from "./spine";
import { mix } from "./spine/geometry";
import {
  STACK_PITCH_DEG,
  bandOf,
  layoutPile,
  pileAnchorLeft,
  pileFootprint,
  pileHeight,
  pileTopBand,
  pileTopFace,
  type Band,
  type FaceName,
  type PileTopBand,
} from "./stackPose";

export type { PileTopBand } from "./stackPose";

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
 * treatment the agreed prototypes carry: the front (spine) face is a
 * seam-shaded c1→c2 gradient (dark at both edges, lit at 30% — free.html's
 * `.band` overlay), the top (cover) face is the board's own saturated c1
 * under a slight top light, and the ends are darkened cover board — never
 * cream page block (the two-pitch README's trap). No prototype lightens a
 * cover toward cream; the cf0a6b9 cream mix washed tops to grey lavender.
 */
interface BandPalette {
  c1: string;
  c2: string;
  end: string;
  frontId: string;
  topId: string;
}

function bandPalette(
  book: Book | undefined,
  frontId: string,
  topId: string,
): BandPalette {
  const style = book
    ? shelfSpineStyle(book)
    : { c1: "#3a3244", c2: "#141019" };
  return {
    c1: style.c1,
    c2: style.c2,
    end: mix(style.c2, "#000000", 0.15),
    frontId,
    topId,
  };
}

function bandColours(palette: BandPalette): Record<FaceName, string> {
  return {
    front: `url(#${palette.frontId})`,
    back: palette.end,
    left: palette.end,
    right: palette.end,
    top: `url(#${palette.topId})`,
    bottom: palette.end,
  };
}

/** The gradient defs one band's faces reference. */
function BandDefs({ palette }: { palette: BandPalette }) {
  return (
    <>
      <linearGradient id={palette.frontId} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor={mix(palette.c1, "#000000", 0.28)} />
        <stop offset="0.3" stopColor={palette.c1} />
        <stop offset="1" stopColor={mix(palette.c2, "#000000", 0.12)} />
      </linearGradient>
      <linearGradient id={palette.topId} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor={mix(palette.c1, "#ffffff", 0.1)} />
        <stop offset="1" stopColor={palette.c1} />
      </linearGradient>
    </>
  );
}

/**
 * One band's cloth weave, turned to the band's own angle so the threads run
 * band-local like free.html's `.band` weave (a screen-axis pattern read as
 * corduroy pinstripes on a yawed band). Period ~1.4 css px at the phone's
 * scale, matching free.html's 2 scene px through its ~0.63 case fit.
 */
function WeavePattern({ id, angle }: { id: string; angle: number }) {
  return (
    <pattern
      id={id}
      width="1.4"
      height="1.4"
      patternUnits="userSpaceOnUse"
      patternTransform={`rotate(${angle.toFixed(2)})`}
    >
      <rect width="0.7" height="1.4" fill="rgba(255,255,255,.03)" />
      <rect x="0.7" width="0.7" height="1.4" fill="rgba(0,0,0,.05)" />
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

/**
 * Every pile's host band for its on-top objects, keyed by base book id:
 * the top band's centre, turn and half-depth in pile coordinates (see
 * `pileTopBand`). A provisional band pose (a live turn drag)
 * substitutes its band before the geometry runs, so an object on top
 * rides the drag as it happens and the committed pose paints the same
 * seat at release — one seat, no jump.
 */
export function stackTopBandsOf(
  stacks: readonly ShelfStack[],
  byId: ReadonlyMap<number, Book>,
  preview?: { bookId: number; yawDeg: number; dxPx: number } | null,
): ReadonlyMap<number, PileTopBand> {
  const map = new Map<number, PileTopBand>();
  for (const stack of stacks) {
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
    const top = pileTopBand(stackBands(posed, byId));
    if (top) map.set(stack.stackId, top);
  }
  return map;
}

/** Every book lying flat in a pile, so the row does not draw it as a spine. */
export function stackedBookIds(stacks: readonly ShelfStack[]): Set<number> {
  const ids = new Set<number>();
  for (const stack of stacks) {
    for (const band of stack.bands) ids.add(band.bookId);
  }
  return ids;
}

/** One front face's label geometry, shared by art, weave, rules and text. */
export interface FrontMetrics {
  longEdge: number;
  faceHeight: number;
  angle: number;
  centreX: number;
  centreY: number;
}

/** The front face's true size and slant, from its four projected corners. */
export function frontMetrics(
  faces: ReadonlyArray<{ name: FaceName; points: Array<{ x: number; y: number }> }>,
): FrontMetrics | null {
  const face = faces.find((candidate) => candidate.name === "front");
  if (!face) return null;
  const [a, b, c, d] = face.points;
  const longEdge = Math.hypot(b.x - a.x, b.y - a.y) || 1;
  const triangle = (
    p: { x: number; y: number },
    q: { x: number; y: number },
    r: { x: number; y: number },
  ) => Math.abs((q.x - p.x) * (r.y - p.y) - (r.x - p.x) * (q.y - p.y)) / 2;
  return {
    longEdge,
    faceHeight: (triangle(a, b, c) + triangle(a, c, d)) / longEdge,
    angle: (Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI,
    centreX: (a.x + b.x + c.x + d.x) / 4,
    centreY: (a.y + b.y + c.y + d.y) / 4,
  };
}

interface StackItemProps {
  stack: ShelfStack;
  byId: ReadonlyMap<number, Book>;
  /** The band the reader is lifting, so it fades in place. */
  liftedBookId?: number | null;
  /** One band's provisional pose while a lean drag turns it. */
  preview?: { bookId: number; yawDeg: number; dxPx: number } | null;
  /** Generated spine strips by book id: art books paint their strip into the
   * lying front face, as their uprights do. */
  spineStrips?: Record<number, string | undefined>;
  /** Called when the reader presses a band, to lift it out or reorder it. */
  onBandPress?: (
    bookId: number,
    stackId: number,
    event: ReactPointerEvent<SVGGElement>,
  ) => void;
  /** Called on a quick tap (click) on a band, as a spine tap opens its book. */
  onBandTap?: (bookId: number) => void;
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
  spineStrips,
  onBandPress,
  onBandTap,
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
    // bands paint anchored at the committed layout origin, bottom-aligned,
    // and may overflow the box; the committed footprint takes over at
    // release. Anchoring — not centring the preview pile in the box — is
    // what holds every unmoved band's centre still mid-drag: centring
    // shifted the whole pile by half the preview's width change.
    const committed =
      posed === stack ? bands : stackBands(stack, byId);
    const base = posed === stack ? laid : layoutPile(committed);
    const geometry = stackGeometry(stack, byId);
    return {
      width: base.width,
      height: base.height,
      topFace: base.topFace,
      offsetX: pileAnchorLeft(bands) - pileAnchorLeft(committed),
      offsetY: base.height - laid.height,
      bands: laid.bands.map((band) => {
        const bookId = stack.bands[band.index].bookId;
        const palette = bandPalette(
          byId.get(bookId),
          `stack-front-${stack.stackId}-${band.index}`,
          `stack-top-${stack.stackId}-${band.index}`,
        );
        return {
          ...band,
          bookId,
          palette,
          colours: bandColours(palette),
          metrics: frontMetrics(band.faces),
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
  // The contact shadow follows the bottom band's own front-bottom edge: a
  // yawed band's edge slopes, and a centred ellipse under the pile reads as
  // the pile floating off the board at its raised far corner.
  const bottomBand =
    layout.bands.find((band) => band.index === 0) ?? layout.bands[0];
  const bottomFront = bottomBand?.faces.find((face) => face.name === "front");
  const [edgeA, edgeB] = bottomFront?.points ?? [];
  const edgeCx = edgeA && edgeB ? (edgeA.x + edgeB.x) / 2 : layout.width / 2;
  const edgeCy = edgeA && edgeB ? (edgeA.y + edgeB.y) / 2 : layout.height - 4;
  const edgeAngle = bottomBand?.metrics?.angle ?? 0;
  const edgeLong =
    edgeA && edgeB ? Math.hypot(edgeB.x - edgeA.x, edgeB.y - edgeA.y) : layout.width;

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
        {/* Ambient contact pool under the whole pile, plus the edge-aligned
            shadow inside the bands group below. */}
        <ellipse
          cx={layout.width / 2}
          cy={layout.height - 3}
          rx={layout.width * 0.46}
          ry={6.5}
          fill="rgba(0,0,0,.32)"
        />
        <defs>
          {layout.bands.map((band) => (
            <BandDefs key={band.index} palette={band.palette} />
          ))}
          {layout.bands.map((band) => (
            <WeavePattern
              key={`weave-${band.index}`}
              id={`stack-weave-${stack.stackId}-${band.index}`}
              angle={band.metrics?.angle ?? 0}
            />
          ))}
        </defs>
        <g
          transform={
            layout.offsetX || layout.offsetY
              ? `translate(${layout.offsetX.toFixed(2)} ${layout.offsetY.toFixed(2)})`
              : undefined
          }
        >
        <ellipse
          data-testid="stack-contact-shadow"
          cx={edgeCx}
          cy={edgeCy}
          rx={edgeLong * 0.44}
          ry={4}
          fill="rgba(0,0,0,.55)"
          transform={`rotate(${edgeAngle.toFixed(2)} ${edgeCx.toFixed(2)} ${edgeCy.toFixed(2)})`}
        />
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
                ? (event) => {
                    // The band is a drag surface: never let the press start
                    // a WebView text selection or callout on its lettering.
                    event.preventDefault();
                    onBandPress(band.bookId, stack.stackId, event);
                  }
                : undefined
            }
            onClick={
              onBandTap ? () => onBandTap(band.bookId) : undefined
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
            {/* Cloth weave on the front (spine) face only, turned to the
                band: the prototypes put no weave on the cover. */}
            {band.faces
              .filter((face) => face.name === "front")
              .map((face) => (
                <polygon
                  key="weave-front"
                  points={face.points
                    .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                    .join(" ")}
                  fill={`url(#stack-weave-${stack.stackId}-${band.index})`}
                  stroke="none"
                  pointerEvents="none"
                />
              ))}
            {/* While lifted, the ghost carries this band's lettering (below),
                so the faded source slot paints no second copy of it. */}
            {liftedBookId === band.bookId
              ? null
              : renderBandLabel(
                  stack,
                  band.index,
                  band.faces,
                  byId,
                  band.metrics,
                  spineStrips?.[band.bookId] ||
                    byId.get(band.bookId)?.spineDataUrl ||
                    undefined,
                )}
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
  metrics: FrontMetrics | null,
  strip?: string,
) {
  const book = byId.get(stack.bands[index].bookId);
  if (!book) return null;
  return renderBandLabelContent(
    book,
    faces,
    metrics,
    `stack-clip-${stack.stackId}-${index}`,
    strip,
  );
}

/**
 * One band's whole front-face dressing — spine art (when the book paints it),
 * the gold end rules and the title/author lettering — clipped to the front
 * parallelogram and rotated onto its long axis. Shared verbatim by the settled
 * pile band and the drag ghost, so the book in the reader's hand wears exactly
 * the lettering it wore in the pile, at the same metrics.
 */
function renderBandLabelContent(
  book: Book,
  faces: Array<{ name: FaceName; points: Array<{ x: number; y: number }> }>,
  metrics: FrontMetrics | null,
  clipId: string,
  strip?: string,
) {
  const face = faces.find((candidate) => candidate.name === "front");
  if (!face || !metrics) return null;
  const { longEdge, faceHeight, angle, centreX, centreY } = metrics;
  if (faceHeight < 6) return null;
  // An art book's generated spine strip paints into the front face, rotated
  // so its long axis runs along the band — the lying book's spine, exactly
  // as its upright shows it. The title still overlays, as uprights do.
  const artStrip =
    strip && paintsArt(spineStyleName(book)) ? strip : undefined;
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
          {artStrip ? (
            <image
              href={artStrip}
              x={-faceHeight / 2}
              y={-longEdge / 2}
              width={faceHeight}
              height={longEdge}
              preserveAspectRatio="none"
              transform="rotate(90)"
            />
          ) : null}
          <line
            x1={-ruleInset}
            y1={-ruleHalf}
            x2={-ruleInset}
            y2={ruleHalf}
            stroke="rgba(232,203,143,.72)"
            strokeWidth={1.25}
          />
          <line
            x1={ruleInset}
            y1={-ruleHalf}
            x2={ruleInset}
            y2={ruleHalf}
            stroke="rgba(232,203,143,.72)"
            strokeWidth={1.25}
          />
          <text
            textAnchor="middle"
            fontFamily="Georgia, serif"
            fontSize={titleSize.toFixed(2)}
            fontWeight={600}
            fill="#f4e6c4"
            opacity={0.95}
            stroke="rgba(0,0,0,.6)"
            strokeWidth={Math.max(0.4, titleSize * 0.05)}
            paintOrder="stroke"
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
 * out of the pile — lettering included: it carries the settled band's own label
 * (art, gold rules, title, author) while the source slot fades blank.
 */
export const BandGhost = memo(function BandGhost({
  book,
  band,
  strip,
}: {
  book: Book;
  band: ShelfStack["bands"][number];
  /** The book's generated spine strip, painted into the front face. */
  strip?: string | null;
}) {
  const layout = useMemo(() => layoutPile([bandOf(book, band)]), [book, band]);
  // The ghost shares the pile's surface treatment; its gradient ids are
  // keyed by the book so a ghost never collides with a pile's defs.
  const palette = bandPalette(
    book,
    `stack-front-ghost-${book.id}`,
    `stack-top-ghost-${book.id}`,
  );
  const colours = bandColours(palette);
  const weaveId = `stack-weave-ghost-${book.id}`;
  const laid0 = layout.bands[0];
  const metrics = laid0 ? frontMetrics(laid0.faces) : null;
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
        <WeavePattern id={weaveId} angle={metrics?.angle ?? 0} />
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
            .filter((face) => face.name === "front")
            .map((face) => (
              <polygon
                key="weave-front"
                points={face.points
                  .map((point) => `${point.x.toFixed(2)},${point.y.toFixed(2)}`)
                  .join(" ")}
                fill={`url(#${weaveId})`}
                stroke="none"
                pointerEvents="none"
              />
            ))}
          {/* The settled band's own label, at this ghost's metrics: spine art
              over the gradient front (when the book paints art), gold end
              rules, title and author — clipped and rotated onto the front
              face exactly as the pile paints them. */}
          {renderBandLabelContent(
            book,
            laid.faces,
            metrics,
            `stack-clip-ghost-${book.id}`,
            strip || undefined,
          )}
        </g>
      ))}
    </svg>
  );
});
