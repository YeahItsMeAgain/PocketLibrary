/**
 * Realistic gesture primitives for drag-heavy HTML prototypes.
 *
 * Two input drivers produce the same gesture vocabulary:
 *   - touchDriver(page): real touch through CDP `Input.dispatchTouchEvent`,
 *     so the page sees `pointerType: "touch"`, implicit pointer capture and
 *     browser scroll/pinch arbitration — exactly what a phone produces.
 *   - mouseDriver(page): Playwright's synthesized mouse (`pointerType: "mouse"`).
 *
 * Gestures are parameterized in *viewport* CSS pixels (that is where a finger
 * lives). Targets convert scene coordinates (0..560 shelf units) to viewport
 * coordinates with the current case scale applied — see targets.mjs.
 *
 * Every gesture returns the dispatched path so reports can show what the
 * finger actually did.
 */
import { setTimeout as realDelay } from "node:timers/promises";

/* ----------------------------------------------------------- pacing scale */

/**
 * Gestures pace themselves in real time on purpose: a 700 ms drag must take
 * 700 ms, because the thing under test is whether a *human-speed* gesture
 * survives pointer capture, re-renders and scroll arbitration. That is the
 * whole point of the harness.
 *
 * But a full matrix is ~40 scenarios x (reset + drag + settle) and a fuzz run
 * is 40 more drags, so nearly all of the wall clock is spent asleep, not
 * computing. Swapping Node for Bun changes nothing (measured: 130s vs 131s)
 * because neither runtime is the bottleneck — the sleeps are.
 *
 * SHELF_PROTO_TIME_SCALE divides every sleep inside a gesture. 1 is the
 * realistic default. A value below 1 runs the same event sequence (same
 * number of pointer events, same path, same order) faster. Keep it at 1 when
 * you are validating *touch realism*; lower it when you are iterating on a
 * layout or running a large matrix, and re-confirm the interesting scenarios
 * at 1 before you trust the result.
 *
 * Example: SHELF_PROTO_TIME_SCALE=0.35 bun run.mjs   (~3x faster wall clock)
 */
export const TIME_SCALE = (() => {
  const raw = Number(process.env.SHELF_PROTO_TIME_SCALE);
  return Number.isFinite(raw) && raw > 0 ? raw : 1;
})();

const delay = (ms) => realDelay(ms * TIME_SCALE);


/* ------------------------------------------------------------------ rng */

export function makeRng(seed = 1) {
  let a = seed >>> 0;
  return function rng() {
    a |= 0; a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function gaussian(rng) {
  let u = 0, v = 0;
  while (u === 0) u = rng();
  while (v === 0) v = rng();
  return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v);
}

const round1 = (n) => Math.round(n * 10) / 10;

/* --------------------------------------------------------------- drivers */

/**
 * Touch driver over CDP. Maintains the set of fingers currently down and
 * always dispatches the full touchPoints array, like a real touchscreen.
 */
export async function touchDriver(page) {
  const client = await page.context().newCDPSession(page);
  const fingers = new Map(); // id -> {x,y,radiusX,radiusY,force}
  let nextId = 1;

  const points = () => [...fingers.values()];

  async function send(type) {
    // touchEnd/touchCancel carry the *remaining* points; when all fingers
    // lift the array is empty (repo convention, cross-shelf-drag.spec.ts).
    await client.send("Input.dispatchTouchEvent", { type, touchPoints: points() });
  }

  return {
    kind: "touch",
    async down(p, { radius = 13, force = 1.0 } = {}) {
      const id = nextId++;
      const fp = { x: round1(p.x), y: round1(p.y), id, radiusX: radius, radiusY: radius * 1.3, force };
      fingers.set(id, fp);
      await client.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: points() });
      return id;
    },
    async move(p, id) {
      const fp = fingers.get(id ?? [...fingers.keys()][0]);
      if (!fp) throw new Error("touchDriver.move with no finger down");
      fp.x = round1(p.x); fp.y = round1(p.y);
      fp.force = 0.9 + Math.random() * 0.1;
      await send("touchMove");
    },
    async moveAll(ptsById) {
      for (const [id, p] of Object.entries(ptsById)) {
        const fp = fingers.get(Number(id));
        if (fp) { fp.x = round1(p.x); fp.y = round1(p.y); }
      }
      await send("touchMove");
    },
    async up(id) {
      const key = id ?? [...fingers.keys()][0];
      fingers.delete(key);
      await send("touchEnd");
    },
    async upAll() {
      while (fingers.size) {
        fingers.delete([...fingers.keys()][0]);
        await send("touchEnd");
      }
    },
    /** Simulate the browser stealing the gesture (scroll takeover, palm reject). */
    async cancel() {
      fingers.clear();
      await client.send("Input.dispatchTouchEvent", { type: "touchCancel", touchPoints: [] });
    },
    activeFingers: () => fingers.size,
  };
}

/** Mouse driver — the synthesized input previous prototype testing used. */
export function mouseDriver(page) {
  return {
    kind: "mouse",
    async down(p) { await page.mouse.move(p.x, p.y); await page.mouse.down(); },
    async move(p) { await page.mouse.move(p.x, p.y); },
    async up() { await page.mouse.up(); },
    async cancel() { throw new Error("mouse driver cannot simulate pointercancel"); },
    async upAll() { /* no-op */ },
    activeFingers: () => 0,
  };
}

/* ------------------------------------------------------------ path model */

/**
 * Build a realistic finger path from `from` to `to` in viewport pixels:
 * eased progression, low-frequency wobble (finger roll, mostly vertical),
 * per-step gaussian jitter, optional lateral arc, optional pause, optional
 * via-point (direction change). `opts.at` fractions carry timestamps so the
 * walker can pace itself.
 */
export function buildPath(from, to, opts = {}) {
  const {
    durationMs = 700,
    wobbleAmp = 2.4,        // px, low-frequency vertical roll
    wobblePeriod = 260,     // ms
    jitterSigma = 0.9,      // px, per-sample noise
    arc = 0,                // px, lateral bulge at mid-path (signed)
    via = null,             // {x,y} intermediate point (direction change)
    pauseAt = null,         // fraction 0..1 where the finger stops
    pauseMs = 0,
    rng = Math.random,
    settleOvershoot = 0,    // px beyond `to` before correcting back (release curl)
  } = opts;

  // Every step is one CDP round-trip, measured at ~16ms with no page logic
  // at all — that, not the sleeps, is the harness's real cost. 16ms (60Hz) is
  // what a finger produces, so it stays the default: touch realism is the
  // point. SHELF_PROTO_STEP_MS widens the interval for iteration, cutting the
  // number of pointer events while keeping the same path, order and endpoint.
  const frameMs = (() => {
    const n = Number(process.env.SHELF_PROTO_STEP_MS);
    return Number.isFinite(n) && n > 0 ? n : 16;
  })();
  const steps = Math.max(4, Math.round(durationMs / frameMs));
  const phase = rng() * Math.PI * 2;
  const wobbleDir = rng() < 0.5 ? 1 : -1;
  const dx = to.x - from.x, dy = to.y - from.y;
  const len = Math.hypot(dx, dy) || 1;
  const nx = -dy / len, ny = dx / len; // normal for arc

  const segments = via ? [{ f: from, t: via, w: 0.5 }, { f: via, t: to, w: 0.5 }]
                       : [{ f: from, t: to, w: 1 }];

  const pts = [];
  let tAcc = 0;
  for (const seg of segments) {
    const segSteps = Math.max(3, Math.round(steps * seg.w));
    for (let i = 0; i <= segSteps; i++) {
      const u = i / segSteps;
      // ease-in-out so start/release are slower, like a real hand
      const e = u < 0.5 ? 2 * u * u : 1 - Math.pow(-2 * u + 2, 2) / 2;
      let x = seg.f.x + (seg.t.x - seg.f.x) * e;
      let y = seg.f.y + (seg.t.y - seg.f.y) * e;
      // arc bulge (only for single-segment paths)
      if (!via && arc) {
        const b = Math.sin(Math.PI * u) * arc;
        x += nx * b; y += ny * b;
      }
      // wobble + jitter, suppressed at the very start (finger setting down)
      const live = Math.min(1, u * 6);
      const t = (tAcc / Math.max(1, durationMs)) * (2 * Math.PI * (durationMs / wobblePeriod));
      y += wobbleDir * Math.sin(t + phase) * wobbleAmp * live;
      x += gaussian(rng) * jitterSigma * live;
      y += gaussian(rng) * jitterSigma * live;
      // release curl: overshoot near the end then come back
      if (settleOvershoot && u > 0.85) {
        y += settleOvershoot * ((u - 0.85) / 0.15);
      }
      pts.push({ x: round1(x), y: round1(y), tMs: Math.round(tAcc) });
      tAcc += frameMs * (0.85 + rng() * 0.3);
    }
  }
  // guarantee the exact endpoint (finger stops where the user meant)
  const last = pts[pts.length - 1];
  last.x = round1(to.x); last.y = round1(to.y);

  if (pauseAt != null && pauseMs > 0) {
    const idx = Math.min(pts.length - 1, Math.round(pts.length * pauseAt));
    for (let k = 0; k < Math.round(pauseMs / frameMs); k++) {
      pts.splice(idx, 0, { x: round1(pts[idx].x + gaussian(rng) * 0.3), y: round1(pts[idx].y + gaussian(rng) * 0.3), tMs: pts[idx].tMs });
    }
  }
  return pts;
}

/** Walk a path through a driver with real pacing (scaled by TIME_SCALE). */
async function walk(input, pts, { onBeforeUp = null, holdEndMs = 50 } = {}) {
  const t0 = Date.now();
  for (const p of pts) {
    const wait = p.tMs * TIME_SCALE - (Date.now() - t0);
    if (wait > 0) await delay(wait);
    await input.move(p);
  }
  if (holdEndMs > 0) await delay(holdEndMs);
  if (onBeforeUp) await onBeforeUp();
  await input.up();
  return pts;
}

/* -------------------------------------------------------------- gestures */

export async function tap(input, p, { holdMs = 70 } = {}) {
  await input.down(p);
  await delay(holdMs);
  await input.up();
  return [p];
}

export async function slowDrag(input, from, to, opts = {}) {
  const {
    holdBeforeMs = 90, settleMs = 60, onBeforeUp = null, rng = Math.random,
    ...pathOpts
  } = opts;
  await input.down(from);
  await delay(holdBeforeMs);
  const pts = buildPath(from, to, { rng, durationMs: pathOpts.durationMs ?? 700, ...pathOpts });
  await walk(input, pts, { onBeforeUp, holdEndMs: settleMs });
  return pts;
}

/**
 * Two-phase drag: pick an item up, let the UI open whatever it opens (a depth
 * bar, a drop zone), then travel to a target that only exists *now*.
 *
 * This is the gesture the harness was missing. Every other primitive takes a
 * fixed `to`, so a control that appears mid-drag could never be reached
 * correctly: tests aimed at where the control would be, which is not where it
 * is. `resolveTarget` runs after pickup and returns the live point.
 */
export async function dragThenTarget(input, from, resolveTarget, opts = {}) {
  const { holdBeforeMs = 90, settleMs = 60, onBeforeUp = null, rng = Math.random } = opts;
  await input.down(from);
  await delay(holdBeforeMs);
  // Move enough to pass the activation threshold and let the UI open.
  const nudge = opts.nudge ?? 18;
  for (let i = 1; i <= 6; i++) {
    await input.move({ x: from.x + (nudge * i) / 6, y: from.y });
    await delay(16);
  }
  await delay(opts.openWaitMs ?? 140);
  const to = await resolveTarget();
  if (!to) throw new Error("dragThenTarget: resolveTarget returned nothing");
  const pts = buildPath({ x: from.x + nudge, y: from.y }, to, {
    rng, durationMs: opts.durationMs ?? 600, ...opts.path,
  });
  await walk(input, pts, { onBeforeUp, holdEndMs: settleMs });
  return { to, pts };
}

export async function fastFling(input, from, to, opts = {}) {
  const { holdBeforeMs = 40, onBeforeUp = null, rng = Math.random } = opts;
  await input.down(from);
  await delay(holdBeforeMs);
  const pts = buildPath(from, to, {
    rng, durationMs: opts.durationMs ?? 110, wobbleAmp: 1.2, jitterSigma: 0.6,
  });
  await walk(input, pts, { onBeforeUp, holdEndMs: 10 });
  return pts;
}

export async function dragWithPause(input, from, to, opts = {}) {
  const { holdBeforeMs = 90, onBeforeUp = null, rng = Math.random } = opts;
  await input.down(from);
  await delay(holdBeforeMs);
  const pts = buildPath(from, to, {
    rng, durationMs: opts.durationMs ?? 800,
    pauseAt: opts.pauseAt ?? 0.5, pauseMs: opts.pauseMs ?? 350,
    ...opts.path,
  });
  await walk(input, pts, { onBeforeUp, holdEndMs: 60 });
  return pts;
}

/** Drag that changes direction mid-way (out toward `via`, then to `to`). */
export async function dragChangeDirection(input, from, to, opts = {}) {
  const { holdBeforeMs = 90, onBeforeUp = null, rng = Math.random } = opts;
  const via = opts.via ?? {
    x: from.x + (to.x - from.x) * 0.6 - (to.y - from.y) * 0.5,
    y: from.y + (to.y - from.y) * 0.6 + (to.x - from.x) * 0.5,
  };
  await input.down(from);
  await delay(holdBeforeMs);
  const pts = buildPath(from, to, { rng, durationMs: opts.durationMs ?? 900, via });
  await walk(input, pts, { onBeforeUp, holdEndMs: 60 });
  return pts;
}

export async function longPressThenDrag(input, from, to, opts = {}) {
  const { holdMs = 650, onBeforeUp = null, rng = Math.random } = opts;
  await input.down(from);
  await delay(holdMs);
  const pts = buildPath(from, to, { rng, durationMs: opts.durationMs ?? 600, ...opts.path });
  await walk(input, pts, { onBeforeUp, holdEndMs: 60 });
  return pts;
}

/**
 * Two-finger vertical scroll attempt starting on an item. Touch only.
 * A page that claims the item with touch-action:none will not scroll; the
 * browser may also cancel the first pointer — the probe records which.
 */
export async function twoFingerScrollAttempt(input, center, opts = {}) {
  if (input.kind !== "touch") throw new Error("twoFingerScrollAttempt requires the touch driver");
  const { separation = 70, dy = 180, steps = 8, stepDelayMs = 24 } = opts;
  const p1 = { x: center.x - separation / 2, y: center.y };
  const p2 = { x: center.x + separation / 2, y: center.y };
  const id1 = await input.down(p1);
  await delay(60);
  const id2 = await input.down(p2);
  await delay(80);
  for (let i = 1; i <= steps; i++) {
    const y1 = p1.y + (dy * i) / steps;
    const y2 = p2.y + (dy * i) / steps;
    await input.moveAll({ [id1]: { x: p1.x, y: y1 }, [id2]: { x: p2.x, y: y2 } });
    await delay(stepDelayMs);
  }
  await input.upAll();
  return [p1, p2, { dy }];
}

/**
 * Start a drag, move partway, then force a browser-side touch cancel.
 * Touch only. Used to test what a prototype commits on `pointercancel`.
 */
export async function dragThenForceCancel(input, from, to, opts = {}) {
  if (input.kind !== "touch") throw new Error("dragThenForceCancel requires the touch driver");
  const { cancelAt = 0.5, rng = Math.random } = opts;
  await input.down(from);
  await delay(80);
  const pts = buildPath(from, to, { rng, durationMs: opts.durationMs ?? 500 });
  const cut = Math.max(2, Math.round(pts.length * cancelAt));
  const t0 = Date.now();
  for (const p of pts.slice(0, cut)) {
    const wait = p.tMs * TIME_SCALE - (Date.now() - t0);
    if (wait > 0) await delay(wait);
    await input.move(p);
  }
  await delay(30);
  if (opts.onBeforeCancel) await opts.onBeforeCancel();
  await input.cancel();
  await delay(120);
  return pts.slice(0, cut);
}
