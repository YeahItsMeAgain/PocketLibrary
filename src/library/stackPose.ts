/**
 * The camera and the pure geometry of a pile of books lying flat.
 *
 * A stack is drawn with its own orthographic camera, pitched 10° above the
 * board, while the standing spines stay straight on (`stack-pose.md`). This
 * module is the port of the sixty lines in `prototype/stack-pose/two-pitch.html`
 * that two rewrites lost — `project()`, `yawNormal()` and the bottom-first paint
 * order — and the numbers the room rule needs. It has no DOM in it, so the
 * wall, the drag and the unit tests all ask one question.
 *
 * `core/src/stack_pose.rs` carries the same table for the Rust side; change
 * both.
 */

import type { Book, ShelfStack } from "../platform";
import { shelfSpineStyle } from "./spine.ts";

/** The pile's camera pitch. The uprights have their own camera and stay at 0. */
export const STACK_PITCH_DEG = 10;

/** A lying book's depth as a fraction of its length. */
export const STACK_DEPTH_RATIO = 0.7;

/**
 * A lying book's painted length against its standing spine, owner-set after
 * the cf0a6b9 pile spanned ~80% of the case: at full standing height a lying
 * book reads enormous on a phone case, so length paints at 0.8× (thickness
 * stays the spine-width identity; depth follows the scaled length). Room
 * math charges this painted footprint (`bandOf`), so the smaller pile is
 * also the honest one. Mirrors `core/src/stack_pose.rs`.
 */
export const STACK_LENGTH_SCALE = 0.8;

/** The tallest a pile may paint: the cavity's 264 px less a little air. */
export const STACK_MAX_HEIGHT_PX = 256;

/** The turn a hand-placed pile uses, in the order the reader stacks it. */
export const STACK_YAW_STEPS = [18, -9, 18] as const;

/**
 * The reference turn the pile layout anchors to: the widest default step.
 * `pileAnchorLeft` measures every band at this yaw, never at its stored yaw,
 * so turning a band — which widens its projected box about its own centre —
 * cannot move the layout origin. A pure turn therefore holds every band's
 * centre (and every neighbour's) exactly where drag start put it; only the
 * box's rightward extent, charged to the row, follows the wider paint.
 * Mirrors `PILE_REFERENCE_YAW_DEG` in `core/src/stack_pose.rs`.
 */
export const PILE_REFERENCE_YAW_DEG = 18;

/** The furthest a band may be turned from the shelf's own axis. */
export const MAX_BAND_YAW_DEG = 45;

/** The furthest a band may slide sideways inside its pile, CSS pixels. */
export const MAX_BAND_DX_PX = 80;

/** The furthest a band may be pushed into or out of the room, CSS pixels. */
export const MAX_BAND_DZ_PX = 160;

const D2R = Math.PI / 180;

export interface Point3 {
  x: number;
  y: number;
  z: number;
}

export interface Point2 {
  x: number;
  y: number;
  /** Bigger is nearer, for sorting faces. */
  depth: number;
}

/** One band's physical facts, as the geometry and the room rule need them. */
export interface Band {
  /** The book's length along the shelf: its standing spine's height. */
  width: number;
  /** Its thickness: its standing spine's width. */
  thickness: number;
  /** Its depth into the room. */
  depth: number;
  /** Turn in the shelf plane, signed degrees. */
  yaw: number;
  /** Sideways slide inside the pile. */
  dx: number;
  /** Toward or away from the room. */
  dz: number;
}

/** The eight corners of a box, in the prototype's own order. */
const CORNERS: ReadonlyArray<readonly [number, number, number]> = [
  [-1, -1, -1],
  [1, -1, -1],
  [1, 1, -1],
  [-1, 1, -1],
  [-1, -1, 1],
  [1, -1, 1],
  [1, 1, 1],
  [-1, 1, 1],
];

/** Each face by the corner indices in the prototype's winding. */
export const FACES: Record<FaceName, readonly number[]> = {
  front: [4, 5, 6, 7],
  back: [1, 0, 3, 2],
  left: [0, 4, 7, 3],
  right: [5, 1, 2, 6],
  top: [3, 7, 6, 2],
  bottom: [0, 1, 5, 4],
};

export type FaceName = "front" | "back" | "left" | "right" | "top" | "bottom";

/** Each face's outward normal, before any yaw. */
const NORMALS: Record<FaceName, readonly [number, number, number]> = {
  front: [0, 0, 1],
  back: [0, 0, -1],
  left: [-1, 0, 0],
  right: [1, 0, 0],
  top: [0, 1, 0],
  bottom: [0, -1, 0],
};

/**
 * A band's eight world points: its box centred on (`dx`, `thickness/2`, `dz`)
 * and turned by its own yaw about its centre.
 */
export function corners(band: Band): Point3[] {
  const turn = band.yaw * D2R;
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  const hx = band.width / 2;
  const hy = band.thickness / 2;
  const hz = band.depth / 2;
  return CORNERS.map(([sx, sy, sz]) => {
    const x = sx * hx;
    const y = sy * hy;
    const z = sz * hz;
    return {
      x: x * cos + z * sin + band.dx,
      y: y + band.thickness / 2,
      z: -x * sin + z * cos + band.dz,
    };
  });
}

/** A face normal turned with its band. */
export function yawNormal(
  normal: readonly [number, number, number],
  yaw: number,
): Point3 {
  const turn = yaw * D2R;
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  return {
    x: normal[0] * cos + normal[2] * sin,
    y: normal[1],
    z: -normal[0] * sin + normal[2] * cos,
  };
}

/**
 * The orthographic projection: `screenY = -(y·cos φ) + (z·sin φ)`, nearer
 * points lower, and `depth = y·sin φ + z·cos φ`. Flipping the z sign turns the
 * board's top face inside out and the slab reads as two disconnected boards —
 * the prototype's own warning.
 */
export function project(point: Point3, pitchDeg: number = STACK_PITCH_DEG): Point2 {
  const cos = Math.cos(pitchDeg * D2R);
  const sin = Math.sin(pitchDeg * D2R);
  return {
    x: point.x,
    y: -(point.y * cos) + point.z * sin,
    depth: point.y * sin + point.z * cos,
  };
}

/** The eye direction for a camera pitched `pitchDeg` above the board. */
export function eye(pitchDeg: number = STACK_PITCH_DEG): Point3 {
  return { x: 0, y: Math.sin(pitchDeg * D2R), z: Math.cos(pitchDeg * D2R) };
}

/** A face is drawn only when it faces the eye: `n · eye > 0`. */
export function faceVisible(
  normal: Point3,
  view: Point3 = eye(),
): boolean {
  return normal.x * view.x + normal.y * view.y + normal.z * view.z > 0.0001;
}

export interface ProjectedFace {
  name: FaceName;
  /** Corner points in screen space, in the face's winding. */
  points: Point2[];
  /** Mean depth: bigger is nearer, so a nearer face paints later. */
  depth: number;
}

/** A face already placed in svg coordinates: x right, y down. */
export interface SvgFace {
  name: FaceName;
  points: Array<{ x: number; y: number }>;
  depth: number;
}

export interface ProjectedBand {
  /** The band's own index, bottom-first. */
  index: number;
  /** The faces the camera can see, in this band's own paint order. */
  faces: ProjectedFace[];
}

export interface LaidOutBand {
  /** The band's own index, bottom-first. */
  index: number;
  /** Faces in svg coordinates, in the band's own paint order. */
  faces: SvgFace[];
}

export interface PileLayout {
  /** The pile's footprint, the width it spends in the row. */
  width: number;
  /** How tall it paints, lowest point to highest. */
  height: number;
  /** Where an object's chin touches, measured **up** from the layout's bottom. */
  topFace: number;
  /** Bands in paint order (bottom-first by height), in svg coordinates. */
  bands: LaidOutBand[];
}

/**
 * One band's projected, visible faces.
 *
 * A band's faces sort by mean depth so a nearer face covers a farther one on
 * the same book. Bands themselves sort bottom-first by height, separate from
 * this: from above, a higher band always covers a lower one.
 */
export function projectBand(band: Band, index: number): ProjectedBand {
  const points = corners(band);
  const projected = points.map((point) => project(point));
  const normalTurn = band.yaw;
  const view = eye();
  const faces: ProjectedFace[] = [];
  for (const name of Object.keys(FACES) as FaceName[]) {
    const indices = FACES[name];
    const normal = yawNormal(NORMALS[name], normalTurn);
    if (!faceVisible(normal, view)) continue;
    const facePoints = indices.map((at) => projected[at]);
    faces.push({
      name,
      points: facePoints,
      depth: facePoints.reduce((sum, point) => sum + point.depth, 0) / facePoints.length,
    });
  }
  faces.sort((left, right) => left.depth - right.depth);
  return { index, faces };
}

/**
 * The paint order for a pile: **bottom-first by height**, not by depth.
 *
 * From a camera above the board a higher band always covers a lower one, so
 * the top book must paint last. Depth only breaks a tie between two bands at
 * the same height. This is the rule the prototype's `place()` got right and the
 * rewrites lost.
 */
export function paintOrder(bands: readonly Band[]): number[] {
  return bands
    .map((band, index) => ({
      index,
      // The base of each band sits on the running thickness below it.
      base: bands
        .slice(0, index)
        .reduce((sum, lower) => sum + lower.thickness, 0),
      dz: band.dz,
    }))
    .sort((left, right) => left.base - right.base || left.dz - right.dz)
    .map((entry) => entry.index);
}

/**
 * Lay a whole pile out in svg coordinates: origin at the box's top-left, x to
 * the right, y downwards, with the pile's lowest painted pixel on the box's
 * bottom edge and its footprint filling the box's width.
 *
 * This is where the bands are stacked: each band's corners are lifted by the
 * thicknesses below it (so the top book really sits on the pile, not inside the
 * base), and the whole group is then shifted so the *near lower front edge* —
 * the lowest point a camera above the board sees — rests on the board line.
 * `zoomWidth`/`zoomHeight` scale it to the row's own css px, which equal the
 * scene's here (a spine is 27–34 css px wide at 390).
 */
export function layoutPile(bands: readonly Band[]): PileLayout {
  if (bands.length === 0) {
    return { width: 0, height: 0, topFace: 0, bands: [] };
  }
  // The layout origin is the pile's reference left edge (see
  // `pileAnchorLeft`), never the current bounds' left edge: a band's `dx` is
  // already inside `corners()`, so the layout shifts by the anchor and never
  // adds `dx` again (doing both painted a shifted band a full `2·dx` from its
  // slot), and anchoring to the *current* bounds would let a turn drag every
  // centre sideways as the turned band's half-extent grows. The box is wide
  // enough for the paint on the right (`pileFootprint`); paint may pass the
  // box's left edge only when a band is turned past the reference yaw, and
  // then by at most that turn's excess half-extent (a few px, inside the
  // row gap).
  const anchor = pileAnchorLeft(bands);
  const width = pileFootprint(bands);
  // Each band's own corners, lifted by the thickness below it.
  const lifted = bands.map((band, index) => {
    const base = bands
      .slice(0, index)
      .reduce((sum, lower) => sum + lower.thickness, 0);
    const points = corners(band).map((point) => ({ ...point, y: point.y + base }));
    return { band, index, points };
  });
  const projected = lifted.map((entry) => ({
    ...entry,
    screen: entry.points.map((point) => project(point)),
  }));
  // `project()` already returns a **down-positive** screen y (a nearer or
  // lower point is bigger), which is exactly the svg's own convention, so the
  // layout only shifts the topmost pixel to zero.
  let highest = Number.POSITIVE_INFINITY;
  let lowest = Number.NEGATIVE_INFINITY;
  for (const entry of projected) {
    for (const point of entry.screen) {
      highest = Math.min(highest, point.y);
      lowest = Math.max(lowest, point.y);
    }
  }
  const height = lowest - highest;
  const end = layoutOrder(bands);
  const laid: LaidOutBand[] = end.map((index) => {
    const entry = projected[index];
    const view = projectBand(bands[index], index);
    return {
      index,
      faces: view.faces.map((face) => ({
        name: face.name,
        points: face.points.map((_, at) => {
          const screen = entry.screen[
            FACES[face.name][at]
          ];
          return { x: screen.x - anchor, y: screen.y - highest };
        }),
        depth: face.depth,
      })),
    };
  });
  return {
    width,
    height,
    topFace: pileTopFace(bands),
    bands: laid,
  };
}

/** The paint order as indices, separated so `layoutPile` can reuse it. */
function layoutOrder(bands: readonly Band[]): number[] {
  return paintOrder(bands);
}

/** Half the width a band paints when turned `yaw` about its own centre. */
export function bandHalfExtent(band: Band): number {
  const turn = band.yaw * D2R;
  return (
    (band.width * Math.abs(Math.cos(turn)) + band.depth * Math.abs(Math.sin(turn))) /
    2
  );
}

/**
 * The full extent a turned band presents along the room's depth axis.
 *
 * The same turn that widens the footprint on x also folds part of the book's
 * length into z: `width·|sin θ| + depth·|cos θ|`. This is the depth the pitched
 * camera sees as the band's cover, and the number the height guard must use —
 * a turned band paints taller than a square one.
 */
export function bandSpread(band: Band): number {
  const turn = band.yaw * D2R;
  return band.width * Math.abs(Math.sin(turn)) + band.depth * Math.abs(Math.cos(turn));
}

/**
 * The width a pile occupies on the board: the union of its bands' x-extents,
 * never the first band's own box. This is the bug the memory note records.
 */
/** The horizontal span every band's painted box covers, in scene px. */
export function pileExtents(bands: readonly Band[]): { left: number; right: number } {
  if (bands.length === 0) return { left: 0, right: 0 };
  let left = Number.POSITIVE_INFINITY;
  let right = Number.NEGATIVE_INFINITY;
  for (const band of bands) {
    const half = bandHalfExtent(band);
    left = Math.min(left, band.dx - half);
    right = Math.max(right, band.dx + half);
  }
  return { left, right };
}

/**
 * The layout origin: the pile's leftmost edge with every band measured at
 * {@link PILE_REFERENCE_YAW_DEG} instead of its stored yaw. Because no stored
 * yaw feeds it, turning any band leaves the origin — and therefore every
 * band's centre in layout coordinates (`dx - anchor`) — exactly where it
 * was. A slide still moves the slid band's centre by its `dx` change unless
 * the slid band itself held the reference-leftmost edge, in which case the
 * origin follows it and the *relative* alignment is what moves.
 */
export function pileAnchorLeft(bands: readonly Band[]): number {
  if (bands.length === 0) return 0;
  let anchor = Number.POSITIVE_INFINITY;
  for (const band of bands) {
    anchor = Math.min(
      anchor,
      band.dx - bandHalfExtent({ ...band, yaw: PILE_REFERENCE_YAW_DEG }),
    );
  }
  return anchor;
}

/**
 * The width a pile occupies on the board and paints inside its box: the union
 * of its bands' current x-extents, widened when the reference anchor sits
 * left of that union so the paint never spills past the box's right edge.
 * Mirrors `pile_footprint_px` in `core/src/stack_pose.rs`.
 */
export function pileFootprint(bands: readonly Band[]): number {
  if (bands.length === 0) return 0;
  const { left, right } = pileExtents(bands);
  return Math.ceil(Math.max(right - left, right - pileAnchorLeft(bands)));
}

/**
 * The pile's screen-space extents in the projection's own down-positive `y`:
 * `[lowest, highest]`. Every band is lifted by the thicknesses below it, then
 * projected; a turned band's near corner hangs lower, which is the part a sum
 * of declared thicknesses misses. A depth shift moves every band together, so
 * it cancels in the height but matters to the lower/upper edges themselves.
 */
export function pileScreenExtents(bands: readonly Band[]): [number, number] {
  const cos = Math.cos(STACK_PITCH_DEG * D2R);
  const sin = Math.sin(STACK_PITCH_DEG * D2R);
  let lowest = Number.NEGATIVE_INFINITY;
  let highest = Number.POSITIVE_INFINITY;
  let base = 0;
  for (const band of bands) {
    const spread = bandSpread(band);
    lowest = Math.max(lowest, -(base * cos) + (spread / 2 + band.dz) * sin);
    highest = Math.min(
      highest,
      -((base + band.thickness) * cos) - (spread / 2 - band.dz) * sin,
    );
    base += band.thickness;
  }
  return [lowest, highest];
}

/**
 * How tall a pile paints, in CSS pixels: from its lowest painted pixel to its
 * highest. This is the honest version of the sum of thicknesses — the pitch,
 * every band's turn and the depth shift all count.
 */
export function pileHeight(bands: readonly Band[]): number {
  if (bands.length === 0) return 0;
  const [lowest, highest] = pileScreenExtents(bands);
  return lowest - highest;
}

/**
 * The painted height of the pile's **top face's near edge**, measured up from
 * the pile's lowest painted pixel.
 *
 * This is the surface an object's chin must touch. The cover paints above and
 * behind this line, so seating at the near edge puts the chin on the front lip
 * of the paper rather than floating over the declared box.
 */
export function pileTopFace(bands: readonly Band[]): number {
  if (bands.length === 0) return 0;
  const top = bands[bands.length - 1];
  const cos = Math.cos(STACK_PITCH_DEG * D2R);
  const sin = Math.sin(STACK_PITCH_DEG * D2R);
  const [lowest] = pileScreenExtents(bands);
  const base = bands.slice(0, -1).reduce((sum, band) => sum + band.thickness, 0);
  const spread = bandSpread(top);
  const nearEdge =
    -((base + top.thickness) * cos) + (spread / 2 + top.dz) * sin;
  return lowest - nearEdge;
}

/**
 * Where an on-top object's host sits inside its pile, in pile coordinates
 * (origin at `pileAnchorLeft`): the top band's centre x, its current turn,
 * and half its depth. `centreX` is turn-independent by construction (the
 * anchor measures every band at the reference yaw), so a pure turn leaves
 * it where it was and only the surface point's rotation moves the object.
 */
export interface PileTopBand {
  centreX: number;
  yawDeg: number;
  halfDepth: number;
  /**
   * The seat of the cover's centre point (`u = 0`, mid-depth): how far
   * above the pile's lowest painted pixel that point sits. The seat of
   * any other point on the cover follows from it by the cover's slope
   * (see {@link topObjectSeatAtCentrePx}).
   */
  coverCentreSeatPx: number;
  /**
   * The empty strip at the foot of the pile's svg viewBox, in px: the
   * box is `ceil(height)+1` tall against a layout `height` tall, and the
   * anchored layer's bottom aligns that box's bottom, not the pile's
   * lowest painted pixel. A CSS `bottom` measured from the layer must
   * add this pad to a layout seat; without it every on-top object sits
   * the pad (1–2px) below its cover point.
   */
  bottomPadPx: number;
  /**
   * The top band's surface extent in stored-x pile coordinates: a
   * stored box `[x, x+width]` inside `[extentLeftPx, extentRightPx]`
   * rests fully on the cover (the range is the band's reference-yaw
   * painted width about its centre, shifted by the stored datum).
   * Commit pinning clamps a drop into this range.
   */
  extentLeftPx: number;
  extentRightPx: number;
}

/** The top band of a pile in pile coordinates, or null for an empty pile. */
export function pileTopBand(bands: readonly Band[]): PileTopBand | null {
  const top = bands[bands.length - 1];
  if (!top) return null;
  const cos = Math.cos(STACK_PITCH_DEG * D2R);
  const sin = Math.sin(STACK_PITCH_DEG * D2R);
  const [lowest] = pileScreenExtents(bands);
  const base = bands.slice(0, -1).reduce((sum, band) => sum + band.thickness, 0);
  const centreX = top.dx - pileAnchorLeft(bands);
  const ref = PILE_REFERENCE_YAW_DEG * D2R;
  // The base stands on the cover's mid-depth line, whose length is the
  // band's own length foreshortened — not its painted bounding box,
  // whose corners reach (depth/2)·sin(ref) further at each end.
  const halfRef = (top.width * Math.abs(Math.cos(ref))) / 2;
  return {
    centreX,
    yawDeg: top.yaw,
    halfDepth: top.depth / 2,
    // The cover centre projects to
    // `-(base+thickness)·cos φ + dz·sin φ`; the seat is its height above
    // the pile's lowest painted pixel.
    coverCentreSeatPx: lowest + (base + top.thickness) * cos - top.dz * sin,
    bottomPadPx: Math.ceil(pileHeight(bands)) + 1 - pileHeight(bands),
    // Stored x is measured at the reference yaw from the near-edge datum
    // (see `topObjectU`), while the painted box at that yaw sits
    // `halfDepth·sin(ref)` left of it — the extent in stored space
    // shifts right by the same datum.
    extentLeftPx: centreX - halfRef + (top.depth / 2) * Math.sin(ref),
    extentRightPx: centreX + halfRef + (top.depth / 2) * Math.sin(ref),
  };
}

/**
 * An on-top object's fixed point on its host band's cover: `u`, its
 * distance along the band's length from the band's centre. The stored
 * `x` encodes `u` at the reference yaw (measured on the cover's near
 * edge there, as older builds wrote it), so an object stored by any
 * build keeps its place along the book when the contact point moves
 * inset from the lip.
 */
function topObjectU(
  storedX: number,
  objectWidth: number,
  top: PileTopBand,
): number {
  const ref = PILE_REFERENCE_YAW_DEG * D2R;
  return (
    (storedX +
      objectWidth / 2 -
      top.centreX -
      top.halfDepth * Math.sin(ref)) /
    Math.cos(ref)
  );
}

/**
 * The pile-coordinate left edge an on-top object's (untransformed) box
 * paints at, from its stored `x`. The contact point is the object's
 * centre on the cover's **mid-depth line** ({@link topObjectU} along the
 * length, half a depth in from the front lip), so the cover shows in
 * front of the base instead of the object balancing on the lip. Turning
 * the band about its centre carries the object with the surface
 * (`u·cosθ` from the centre) instead of leaving it glued to the pile's
 * left edge while the book moves beneath it. Sliding the band sideways
 * (`dx`) is deliberately not tracked: the stored offset stays
 * pile-relative, so a slide moves the book under the object as it
 * always has — only the turn, which rotates the surface under a static
 * object, is glued.
 */
export function topObjectLeftPx(
  storedX: number,
  objectWidth: number,
  top: PileTopBand,
): number {
  const u = topObjectU(storedX, objectWidth, top);
  const yaw = top.yawDeg * D2R;
  return top.centreX + u * Math.cos(yaw) - objectWidth / 2;
}

/** The stored `x` a previewed on-top centre (pile coordinates) commits. */
export function topObjectStoredXPx(
  centrePx: number,
  objectWidth: number,
  top: PileTopBand,
): number {
  const yaw = top.yawDeg * D2R;
  const u = (centrePx - top.centreX) / Math.cos(yaw);
  const ref = PILE_REFERENCE_YAW_DEG * D2R;
  return (
    top.centreX +
    u * Math.cos(ref) +
    top.halfDepth * Math.sin(ref) -
    objectWidth / 2
  );
}

/**
 * The seat of an on-top object stored at `storedX`: how far above the
 * pile's lowest painted pixel its base centre sits, on the cover's
 * mid-depth line at its own `u`. Each unit along the length moves the
 * projected point by `sinθ·sinφ` in screen height, so the seat slopes
 * with the turn instead of holding one scalar for every x — the old
 * scalar seated the base at the cover's nearest corner.
 */
export function topObjectSeatPx(
  storedX: number,
  objectWidth: number,
  top: PileTopBand,
): number {
  const u = topObjectU(storedX, objectWidth, top);
  const yaw = top.yawDeg * D2R;
  return (
    top.coverCentreSeatPx +
    u * Math.sin(yaw) * Math.sin(STACK_PITCH_DEG * D2R)
  );
}

/** The seat for a previewed on-top centre in pile coordinates. */
export function topObjectSeatAtCentrePx(
  centrePx: number,
  top: PileTopBand,
): number {
  const yaw = top.yawDeg * D2R;
  const u = (centrePx - top.centreX) / Math.cos(yaw);
  return (
    top.coverCentreSeatPx +
    u * Math.sin(yaw) * Math.sin(STACK_PITCH_DEG * D2R)
  );
}

/**
 * The CSS `bottom` for a settled on-top object: its layout seat plus the
 * pile svg's foot pad (see {@link PileTopBand.bottomPadPx}), because the
 * anchored layer's bottom is the svg box's bottom, not the pile's
 * lowest painted pixel.
 */
export function topObjectBottomPx(
  storedX: number,
  objectWidth: number,
  top: PileTopBand,
): number {
  return topObjectSeatPx(storedX, objectWidth, top) + top.bottomPadPx;
}

/** The CSS bottom for a previewed on-top centre (pile coordinates). */
export function topObjectBottomAtCentrePx(
  centrePx: number,
  top: PileTopBand,
): number {
  return topObjectSeatAtCentrePx(centrePx, top) + top.bottomPadPx;
}

/**
 * The CSS transform that turns an on-top object's painted plane to its
 * host band: the base runs along the band's length, which projects to
 * `(cosθ, −sinθ·sinφ)`, so the box shears by that direction's angle
 * (`skewY`, origin at the base centre) and foreshortens by `cosθ`.
 * Vertical edges stay screen-vertical, as they must under this
 * orthographic pitch. At yaw 0 this is the identity.
 */
export function topObjectTransformCss(top: PileTopBand): string {
  const yaw = top.yawDeg * D2R;
  const pitch = STACK_PITCH_DEG * D2R;
  const skewDeg =
    (Math.atan2(-Math.sin(yaw) * Math.sin(pitch), Math.cos(yaw)) * 180) /
    Math.PI;
  return `skewY(${skewDeg.toFixed(4)}deg) scaleX(${Math.cos(yaw).toFixed(4)})`;
}

/** Whether a pile fits under the case's head. */
export function pileFitsHeight(heightPx: number): boolean {
  return heightPx <= STACK_MAX_HEIGHT_PX;
}

/** The turn the default pile gives the band at one position. */
export function defaultYawDeg(position: number): number {
  return STACK_YAW_STEPS[position % STACK_YAW_STEPS.length];
}

/**
 * The sideways slide the default pile gives the band at one position, css px:
 * a small deterministic stagger (−9, +1, +9…) so a fresh pile reads placed
 * by hand instead of centred slabs. Mirrors `core/src/stack_pose.rs`.
 */
export const STACK_DX_STEPS = [-9, 1, 9] as const;

export function defaultDxPx(position: number): number {
  return STACK_DX_STEPS[position % STACK_DX_STEPS.length];
}

/**
 * The depth step the default pile gives the band at one position, css px:
 * each higher band sits a little further back, with the middle band nudged
 * proud — the prototype's `stepBack` stagger, so every spine face stays
 * visible under the pitched camera. Mirrors the Rust table.
 */
export function defaultDzPx(position: number): number {
  return Math.round(-6.6 * position + (position === 1 ? 10.2 : 0));
}

/**
 * A lying book's painted length: its standing spine's height at
 * {@link STACK_LENGTH_SCALE} — a full-length lying book spanned ~80% of the
 * case, so length paints at 0.8× while thickness keeps the spine-width
 * identity.
 */
export function bandLength(heightPx: number): number {
  return Math.round(heightPx * STACK_LENGTH_SCALE);
}

/** A lying book's depth into the room. */
export function bandDepth(lengthPx: number): number {
  return Math.round(lengthPx * STACK_DEPTH_RATIO);
}

/**
 * One stored band in the physical terms the geometry needs. The book's
 * standing height is its length lying flat, and its spine width is the
 * thickness. Shared with the mock's room arithmetic, so a footprint the wall
 * paints and a footprint the service charges cannot drift.
 */
export function bandOf(
  book: Book | undefined,
  band: ShelfStack["bands"][number],
): Band {
  const style = book ? shelfSpineStyle(book) : { width: 30, height: 220 };
  const length = bandLength(style.height);
  return {
    width: length,
    thickness: style.width,
    depth: bandDepth(length),
    yaw: band.yawDeg,
    dx: band.dxPx,
    dz: band.dzPx,
  };
}

/**
 * The index a band takes when another band is dropped above or below it.
 *
 * `position` is bottom-first, so a list rendered top-first (or a drag measured
 * from the top) must mirror. The prototype shipped a one-directional test that
 * passed while this mirror was broken, so both directions live here, side by
 * side, and the unit tests call both.
 */
export function toBottomFirst(topFirstIndex: number, count: number): number {
  return count - 1 - topFirstIndex;
}

/** The inverse of {@link toBottomFirst}. */
export function toTopFirst(bottomFirstIndex: number, count: number): number {
  return count - 1 - bottomFirstIndex;
}

/** Clamp a proposed position to the pile the band is about to join. */
export function clampPosition(position: number, count: number): number {
  return Math.max(0, Math.min(count, position));
}
