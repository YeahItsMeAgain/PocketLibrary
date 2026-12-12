import assert from "node:assert/strict";
import { test } from "node:test";

import {
  FACES,
  STACK_MAX_HEIGHT_PX,
  STACK_PITCH_DEG,
  bandDepth,
  bandHalfExtent,
  bandSpread,
  clampPosition,
  bandLength,
  bandOf,
  corners,
  defaultDxPx,
  defaultDzPx,
  defaultYawDeg,
  eye,
  faceVisible,
  paintOrder,
  pileFitsHeight,
  layoutPile,
  pileAnchorLeft,
  pileExtents,
  pileFootprint,
  pileHeight,
  pileTopBand,
  pileTopFace,
  project,
  projectBand,
  toBottomFirst,
  topObjectLeftPx,
  topObjectSeatAtCentrePx,
  topObjectSeatPx,
  topObjectStoredXPx,
  topObjectTransformCss,
  toTopFirst,
  type Band,
  type FaceName,
} from "../../src/library/stackPose.ts";

/**
 * The pile's projection is a straight port of `two-pitch.html`; these tests pin
 * the maths against a worked example computed by hand, not against the code's
 * own arithmetic, so a rewrite that agrees with itself still fails.
 */

const pitch = (STACK_PITCH_DEG * Math.PI) / 180;
const cos = Math.cos(pitch);
const sin = Math.sin(pitch);

function band(overrides: Partial<Band> = {}): Band {
  return {
    width: 210,
    thickness: 28,
    depth: 147,
    yaw: 0,
    dx: 0,
    dz: 0,
    ...overrides,
  };
}

function round(value: number): number {
  return Math.round(value * 1e6) / 1e6;
}

test("projection puts a nearer point lower and agrees with the formula", () => {
  // Worked example: (1, 2, 3) at 10° → screenY = -(2·cos10) + 3·sin10.
  const point = project({ x: 1, y: 2, z: 3 });
  assert.equal(point.x, 1);
  assert.equal(round(point.y), round(-(2 * cos) + 3 * sin));
  assert.equal(round(point.depth), round(2 * sin + 3 * cos));
  // A point further into the room (bigger z) sits lower on screen.
  assert.ok(project({ x: 0, y: 0, z: 5 }).y > project({ x: 0, y: 0, z: 1 }).y);
});

test("the projection round-trips a point at every pitch", () => {
  // Upside-down of project(): screenY and depth are a rotation of (y, z), so
  // recovering the world point must give the original back every time.
  for (const pitchDeg of [0, 10, 22, 45]) {
    const rad = (pitchDeg * Math.PI) / 180;
    for (const point of [
      { x: 3, y: -2, z: 7 },
      { x: -11, y: 4, z: -6 },
    ]) {
      const screen = project(point, pitchDeg);
      const y = screen.depth * Math.sin(rad) - screen.y * Math.cos(rad);
      const z = screen.depth * Math.cos(rad) + screen.y * Math.sin(rad);
      assert.equal(round(y), round(point.y), `y at ${pitchDeg}°`);
      assert.equal(round(z), round(point.z), `z at ${pitchDeg}°`);
      assert.equal(screen.x, point.x, `x at ${pitchDeg}°`);
    }
  }
});

test("a face is drawn only when its normal faces the eye", () => {
  const view = eye();
  // A front face (normal +z) faces a camera in front of the shelf.
  assert.ok(faceVisible({ x: 0, y: 0, z: 1 }, view));
  // A back face looks away from it.
  assert.ok(!faceVisible({ x: 0, y: 0, z: -1 }, view));
  // At 10° the camera is above the board, so a top face is visible...
  assert.ok(faceVisible({ x: 0, y: 1, z: 0 }, view));
  // ...and a bottom face is not.
  assert.ok(!faceVisible({ x: 0, y: -1, z: 0 }, view));
  // At φ = 0 the top face is exactly edge-on and shows no area.
  assert.ok(!faceVisible({ x: 0, y: 1, z: 0 }, eye(0)));
});

test("a visible band shows its front, its top, and one turned side", () => {
  const straight = projectBand(band(), 0);
  // A band square to the camera shows exactly its front and its top: the
  // flanks are edge-on (dot product zero) and the back faces away.
  assert.deepEqual(
    straight.faces.map((face) => face.name).sort(),
    ["front", "top"],
  );

  const turned = projectBand(band({ yaw: 30 }), 1);
  const turnedNames = turned.faces.map((face) => face.name);
  assert.ok(turnedNames.includes("top"));
  // Positive yaw turns x into −z at the right flank (`yawNormal`:
  // x·cos + z·sin, −x·sin + z·cos), so the left flank swings out to the camera
  // and the right one turns away.
  const left = turned.faces.find((face) => face.name === "left");
  assert.ok(left, "a turned band shows its left flank");
  assert.ok(!turnedNames.includes("right"));
  // The mirror image shows the other flank.
  const mirror = projectBand(band({ yaw: -30 }), 1);
  assert.ok(mirror.faces.some((face) => face.name === "right"));
  assert.ok(!mirror.faces.some((face) => face.name === "left"));
});

test("faces on one band sort by depth, so nearer covers farther", () => {
  const projected = projectBand(band({ yaw: 18 }), 0);
  const depths = projected.faces.map((face) => face.depth);
  const sorted = [...depths].sort((left, right) => left - right);
  assert.deepEqual(depths, sorted);
});

test("the paint order is bottom-first by height, not by depth", () => {
  // Three bands, each lifted by the running thickness below it.
  const bands = [
    band({ thickness: 28, dz: 0 }),
    band({ thickness: 34, dz: 40 }),
    band({ thickness: 30, dz: -20 }),
  ];
  assert.deepEqual(paintOrder(bands), [0, 1, 2]);
  // A deep band in the middle does not jump the pile: height wins.
  const deep = [band({ thickness: 28 }), band({ thickness: 28, dz: 100 })];
  assert.deepEqual(paintOrder(deep), [0, 1]);
  // A thicker base than the band above still paints first.
  assert.deepEqual(paintOrder([band({ thickness: 34 }), band({ thickness: 28 })]), [0, 1]);
});

test("the footprint is the union of the layers, never the first band", () => {
  const bands = [
    band({ width: 210, depth: 147, yaw: 0, dx: 0 }),
    band({ width: 150, depth: 105, yaw: 40, dx: 60 }),
  ];
  const first = 2 * bandHalfExtent(bands[0]);
  assert.equal(first, 210);
  // ±(75·cos40 + 52.5·sin40) + 60 → −31.2 … 151.2; union with ±105 is 257 wide.
  // The box also reaches from the reference anchor (−122.6, the 210 band at
  // the 18° reference turn) to the right edge 151.2, so it charges 274.
  assert.equal(pileFootprint(bands), 274);
  assert.ok(pileFootprint(bands) > first, "the shifted band widens the pile");
});

test("a shifted band paints inside the pile's box, never twice its dx", () => {
  // Regression: `corners()` puts `dx` into every world point, and the layout
  // used to add it again, so a band at dx=60 painted 60px further right, past
  // the footprint and over the neighbour. The box must hold the band exactly.
  for (const dx of [0, 60, -60]) {
    const bands = [band({ width: 210, depth: 150, yaw: 0, dx })];
    const pile = layoutPile(bands);
    const xs = pile.bands.flatMap((item) =>
      item.faces.flatMap((face) => face.points.map((point) => point.x)),
    );
    assert.ok(
      Math.min(...xs) >= -0.01 && Math.max(...xs) <= pile.width + 0.01,
      `dx=${dx} paints ${Math.min(...xs).toFixed(1)}..${Math.max(...xs).toFixed(1)} ` +
        `inside a ${pile.width}px box`,
    );
  }
});

test("layoutPile's shift agrees with the footprint's own extents", () => {
  const bands = [
    band({ width: 210, depth: 147, yaw: 0, dx: 0 }),
    band({ width: 150, depth: 105, yaw: 40, dx: 60 }),
  ];
  const extents = pileExtents(bands);
  // The union's edges are the outermost band edges, computed here by hand from
  // each band's own half-extent and dx — not read back from the function.
  assert.ok(Math.abs(extents.left - (0 - bandHalfExtent(bands[0]))) < 1e-9);
  assert.ok(Math.abs(extents.right - (60 + bandHalfExtent(bands[1]))) < 1e-9);
  // The anchor is the leftmost band at the 18° reference turn, by hand:
  // −(105·cos18 + 73.5·sin18) = −122.57… — no stored yaw feeds it.
  const ref = (18 * Math.PI) / 180;
  const anchor = -((210 / 2) * Math.cos(ref) + (147 / 2) * Math.sin(ref));
  assert.ok(Math.abs(pileAnchorLeft(bands) - anchor) < 1e-9);
  // The charged width reaches from that anchor to the paint's right edge.
  assert.equal(
    pileFootprint(bands),
    Math.ceil(Math.max(extents.right - extents.left, extents.right - anchor)),
  );
});

test("a pile is taller than its bands' flat sum by the top cover", () => {
  const bands = [band({ thickness: 28 }), band({ thickness: 28 }), band({ thickness: 28 })];
  const height = pileHeight(bands);
  assert.ok(Math.abs(height - (3 * 28 * cos + 147 * sin)) < 1e-9);
  assert.ok(pileTopFace(bands) < height, "the cover paints above the top face");
  assert.ok(Math.abs(pileTopFace(bands) - 3 * 28 * cos) < 1e-9);
});

test("a turned band paints taller than its declared thicknesses", () => {
  const straight = band({ width: 238, depth: 167, thickness: 34 });
  const turned = band({ width: 238, depth: 167, thickness: 34, yaw: 45 });
  assert.ok(pileHeight([turned]) > pileHeight([straight]));
  // The spread is the depth axis's share of the same turn.
  assert.ok(Math.abs(bandSpread(straight) - 167) < 1e-9);
  assert.ok(Math.abs(bandSpread(band({ width: 200, depth: 0, yaw: 90 })) - 200) < 1e-9);
  // A depth shift moves the whole pile, so it cannot change its height.
  const shifted = band({ width: 238, depth: 167, thickness: 34, dz: 160 });
  assert.ok(Math.abs(pileHeight([shifted]) - pileHeight([straight])) < 1e-9);
});

test("the tallest legal pile fits the cavity even fully turned", () => {
  // The worst legal turn and the widest legal binding. Six 34 px bands fit;
  // the seventh is refused, and the guard is on the projection so a turned
  // pile cannot secretly paint past the 264 px cavity.
  const shape = { width: 238, depth: 167, thickness: 34, yaw: 45, dz: 160 };
  const legal = Array.from({ length: 6 }, () => band(shape));
  const illegal = Array.from({ length: 7 }, () => band(shape));
  assert.ok(pileFitsHeight(pileHeight(legal)));
  assert.ok(!pileFitsHeight(pileHeight(illegal)));
  assert.ok(pileHeight(legal) < 264, "the legal pile fits the 264 px cavity");
  assert.ok(STACK_MAX_HEIGHT_PX < 264);
});

test("index conversion round-trips in both directions", () => {
  // The prototype's one-directional test passed while the mirror was broken.
  for (const count of [2, 3, 4, 7]) {
    for (let top = 0; top < count; top += 1) {
      const bottom = toBottomFirst(top, count);
      assert.equal(toTopFirst(bottom, count), top, `round trip at ${top}/${count}`);
      assert.equal(bottom, count - 1 - top);
    }
  }
  // A four-band pile: the top band in DOM order is the last stored position.
  assert.equal(toBottomFirst(0, 4), 3);
  assert.equal(toTopFirst(3, 4), 0);
});

test("a drop position clamps to the pile instead of throwing", () => {
  assert.equal(clampPosition(-2, 3), 0);
  assert.equal(clampPosition(9, 3), 3);
  assert.equal(clampPosition(2, 3), 2);
});

test("the default pile turns 18, then −9, then 18 again", () => {
  assert.equal(defaultYawDeg(0), 18);
  assert.equal(defaultYawDeg(1), -9);
  assert.equal(defaultYawDeg(2), 18);
  assert.equal(defaultYawDeg(3), 18);
  assert.equal(bandDepth(220), 154);
});

test("bandOf paints at the 0.8 length scale, thickness identity kept", () => {
  assert.equal(bandLength(220), 176);
  const book = {
    id: 1,
    contentHash: "stack-hash-1",
    format: "epub",
    title: "T",
    authors: [],
    series: null,
    language: null,
    description: null,
    publisher: null,
    publishedDate: null,
    identifier: null,
    pageCount: null,
    addedAt: 0,
    shelfId: 1,
    slotIndex: 0,
    readingStatus: "unread",
    labels: [],
  } as Parameters<typeof bandOf>[0];
  const band = bandOf(book, {
    bookId: 1,
    position: 0,
    yawDeg: 0,
    dxPx: 0,
    dzPx: 0,
  });
  // Length is 0.8x the standing height (198-238 -> 158-190), depth follows
  // the scaled length, thickness is the spine width unchanged (27-34).
  assert.ok(band.width >= 158 && band.width <= 191, `scaled length ${band.width}`);
  assert.equal(band.depth, Math.round(band.width * 0.7));
  assert.ok(band.thickness >= 27 && band.thickness <= 34, "thickness identity");
});

test("the default pile staggers sideways and steps back", () => {
  // dx cycles −9, +1, +9; dz steps each band back with the middle proud.
  assert.deepEqual(
    [0, 1, 2, 3].map((position) => defaultDxPx(position)),
    [-9, 1, 9, -9],
  );
  assert.deepEqual(
    [0, 1, 2, 3].map((position) => defaultDzPx(position)),
    [0, 4, -13, -20],
  );
});

test("a band's corners sit on its own box and turn with its yaw", () => {
  const straight = corners(band({ thickness: 30 }));
  assert.equal(straight.length, 8);
  const xs = straight.map((point) => point.x);
  assert.equal(Math.min(...xs), -105);
  assert.equal(Math.max(...xs), 105);
  const ys = straight.map((point) => point.y);
  assert.equal(Math.min(...ys), 0, "the band rests on the board");
  assert.equal(Math.max(...ys), 30);

  // Turning about the centre leaves the centre where it was.
  const turned = corners(band({ yaw: 45, dx: 20 }));
  const centreX = turned.reduce((sum, point) => sum + point.x, 0) / turned.length;
  assert.ok(Math.abs(centreX - 20) < 1e-9);
});

test("turning any band holds every centre in layout coordinates", () => {
  // The turn-in-place invariant: yaw rotates a band about its own centre, so
  // a pure turn must not move any band's painted centre — its own or its
  // neighbours'. The layout origin is measured at the reference turn, never
  // at a stored yaw, which is what makes this hold across the whole sweep.
  const centreOf = (pile: ReturnType<typeof layoutPile>, index: number) => {
    const laid = pile.bands.find((entry) => entry.index === index);
    assert.ok(laid, `band ${index} laid out`);
    const xs = laid.faces.flatMap((face) => face.points.map((point) => point.x));
    return (Math.min(...xs) + Math.max(...xs)) / 2;
  };
  const bottom = band({ width: 190, depth: 133, yaw: 18, dx: -9 });
  const topAt = (yaw: number) =>
    band({ width: 210, depth: 147, yaw, dx: 1, thickness: 30 });
  const baseTop = centreOf(layoutPile([bottom, topAt(-9)]), 1);
  const baseBottom = centreOf(layoutPile([bottom, topAt(-9)]), 0);
  for (const yaw of [-45, -18, 0, 18, 45]) {
    const pile = layoutPile([bottom, topAt(yaw)]);
    assert.ok(
      Math.abs(centreOf(pile, 1) - baseTop) < 1e-9,
      `top centre holds at yaw ${yaw}`,
    );
    assert.ok(
      Math.abs(centreOf(pile, 0) - baseBottom) < 1e-9,
      `bottom centre holds while the top turns to ${yaw}`,
    );
  }
  // Turning the bottom band is equally inert: the pile does not walk.
  const top = topAt(-9);
  const stillTop = centreOf(layoutPile([bottom, top]), 1);
  for (const yaw of [-45, 0, 45]) {
    const pile = layoutPile([band({ ...bottom, yaw }), top]);
    assert.ok(
      Math.abs(centreOf(pile, 1) - stillTop) < 1e-9,
      `top centre holds while the bottom turns to ${yaw}`,
    );
  }
});

test("an on-top object's plane follows the top band's projected base direction", () => {
  // The object's base runs along the band's length. That direction projects
  // to (cosθ, −sinθ·sin10°) on screen, so the painted plane is the bottom
  // edge sheared by that angle and foreshortened by cosθ — at 45° a 30%
  // width error if either is missing. Verticals stay vertical.
  for (const yaw of [-45, -9, 0, 18, 45]) {
    const bands = [band({ yaw: 18 }), band({ yaw })];
    const top = pileTopBand(bands);
    assert.ok(top);
    const css = topObjectTransformCss(top);
    const skew = Number(/skewY\((-?[\d.]+)deg\)/.exec(css)?.[1]);
    const scale = Number(/scaleX\(([\d.]+)\)/.exec(css)?.[1]);
    const rad = (yaw * Math.PI) / 180;
    assert.ok(Math.abs(scale - Math.cos(rad)) < 1e-3, `scaleX at ${yaw}: ${css}`);
    const expectedSkew = (Math.atan2(-Math.sin(rad) * sin, Math.cos(rad)) * 180) / Math.PI;
    assert.ok(Math.abs(skew - expectedSkew) < 1e-3, `skew at ${yaw}: ${css} vs ${expectedSkew}`);
  }
});

test("an on-top object's seat centre lies on the cover's mid-depth line", () => {
  // The laid-out top face is a parallelogram; the line joining its short
  // edges' midpoints is where a base standing mid-cover rests. The seat
  // point (centre x from the left edge, height from the seat) must lie on
  // that line at every yaw — the old scalar seat was the nearest corner,
  // off the line by up to ~11px at 45°.
  for (const yaw of [-45, -9, 0, 18, 45]) {
    const bands = [
      band({ yaw: 18, dx: -9, dz: 0 }),
      band({ yaw: -9, dx: 1, dz: 4 }),
      band({ yaw, dx: 9, dz: -6 }),
    ];
    const laid = layoutPile(bands);
    const topFace = laid.bands
      .find((entry) => entry.index === 2)
      ?.faces.find((face) => face.name === "top");
    assert.ok(topFace, `top face at yaw ${yaw}`);
    const [p0, p1, p2, p3] = topFace.points;
    const a = { x: (p0.x + p1.x) / 2, y: (p0.y + p1.y) / 2 };
    const b = { x: (p2.x + p3.x) / 2, y: (p2.y + p3.y) / 2 };
    const top = pileTopBand(bands);
    assert.ok(top);
    for (const [storedX, width] of [
      [0, 70],
      [60, 70],
      [20, 128],
    ] as const) {
      const point = {
        x: topObjectLeftPx(storedX, width, top) + width / 2,
        y: laid.height - topObjectSeatPx(storedX, width, top),
      };
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const distance =
        Math.abs(dy * point.x - dx * point.y + b.x * a.y - b.y * a.x) /
        Math.hypot(dx, dy);
      assert.ok(distance < 1e-6, `yaw ${yaw} x=${storedX} w=${width}: off cover by ${distance}px`);
      // The centre-height seat agrees with the stored-x seat.
      const atCentre = topObjectSeatAtCentrePx(point.x, top);
      assert.ok(
        Math.abs(atCentre - topObjectSeatPx(storedX, width, top)) < 1e-9,
        `yaw ${yaw}: centre seat disagrees`,
      );
    }
  }
});

test("a centred on-top object seats mid-cover, inset from the front lip", () => {
  // At yaw 0 the cover's mid-depth line sits halfDepth·sin10° above the
  // front lip the old scalar seat used — the cover the reader sees in
  // front of the base. A stored x placing the object at u=0 (computed
  // from the reference-yaw datum) must land its centre on the band centre
  // at every current yaw.
  const ref = (18 * Math.PI) / 180;
  for (const yaw of [-45, 0, 18, 45]) {
    const bands = [band({ yaw: 0 }), band({ yaw, dz: 3 })];
    const top = pileTopBand(bands);
    assert.ok(top);
    const width = 70;
    const storedX = top.centreX + top.halfDepth * Math.sin(ref) - width / 2;
    assert.ok(
      Math.abs(topObjectLeftPx(storedX, width, top) + width / 2 - top.centreX) < 1e-9,
      `centre holds at yaw ${yaw}`,
    );
    // The stored-space surface extent is the band at the 18° reference
    // turn, shifted by the near-edge datum (halfDepth·sin18°) the
    // stored x is measured from.
    const halfRef = (210 * Math.cos(ref)) / 2;
    const datum = (147 / 2) * Math.sin(ref);
    assert.ok(
      Math.abs(top.extentLeftPx - (top.centreX - halfRef + datum)) < 1e-9,
    );
    assert.ok(
      Math.abs(top.extentRightPx - (top.centreX + halfRef + datum)) < 1e-9,
    );
    if (yaw === 0) {
      const expected = pileTopFace(bands) + top.halfDepth * sin;
      assert.ok(
        Math.abs(topObjectSeatPx(storedX, width, top) - expected) < 1e-9,
        "yaw 0 seat is inset from the lip by halfDepth·sin10° above it",
      );
    }
  }
});

test("on-top stored x round-trips through the mid-cover contact point", () => {
  for (const yaw of [-45, -9, 0, 18, 45]) {
    const bands = [band({ yaw: 18 }), band({ yaw })];
    const top = pileTopBand(bands);
    assert.ok(top);
    const width = 70;
    const centre = topObjectLeftPx(17, width, top) + width / 2;
    assert.ok(
      Math.abs(topObjectStoredXPx(centre, width, top) - 17) < 1e-9,
      `round trip at yaw ${yaw}`,
    );
  }
});

test("every face name has four corners", () => {
  for (const name of Object.keys(FACES) as FaceName[]) {
    assert.equal(FACES[name].length, 4, name);
  }
});
