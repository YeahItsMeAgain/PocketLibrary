/**
 * Fuzz mode: N realistic random drags per variant, invariant checks after
 * each, refusal-rate and state-corruption accounting. This is how
 * "doesn't allow me to move stuff a lot of times" gets a number.
 *
 *   node fuzz.mjs --variant b [--variant2 c] [--profile phone|desktop]
 *                 [--n 40] [--seed 7] [--host] [--base URL] [--reset-each]
 *
 * Default: phone profile (touch), 40 drags, no reset between drags — one
 * continuous play session, like the user on the couch. The scene is only
 * reset when an invariant breaks (corruption) so the fuzz can continue.
 */
import {
  launch, newContext, attachErrorRecorder, snap, writeReport, PROFILES,
} from "./session.mjs";
import { installProbe, drainProbe, summarizeProbe } from "./probe.mjs";
import { openTarget, remeasure, sceneToView } from "./targets.mjs";
import {
  touchDriver, mouseDriver, slowDrag, fastFling, dragWithPause,
  dragChangeDirection, longPressThenDrag, makeRng,
} from "./gestures.mjs";
import * as inv from "./invariants.mjs";

const args = process.argv.slice(2);
const arg = (name, dflt) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const variants = arg("variant", "both") === "both" ? ["b", "c"] : [arg("variant", "b")];
const profileName = arg("profile", "phone");
const N = Number(arg("n", 40));
const SEED = Number(arg("seed", 7));
const viaHost = args.includes("--host");
const resetEach = args.includes("--reset-each");
const BASE = arg("base", process.env.SHELF_PROTO_BASE || "http://192.168.31.221:8765");

const profile = PROFILES[profileName];

/* ------------------------------------------------------- item selection */

function pickItem(items, weights, rng) {
  const pool = items.filter((i) => i.visible && i.view.width >= 3 && i.view.height >= 3);
  const weighted = [];
  for (const it of pool) {
    const w = weights[it.kind] ?? 0;
    if (w <= 0) continue;
    for (let k = 0; k < Math.round(w * 20); k++) weighted.push(it);
  }
  if (!weighted.length) return null;
  return weighted[Math.floor(rng() * weighted.length)];
}

const B_WEIGHTS = { book: 0.40, band: 0.15, object: 0.15, front: 0.20, top: 0.10, back: 0.05 };
// grips excluded on purpose: they are invisible on touch (see run.mjs
// b-grip-unreachable-on-touch) — a real user never finds them.
const C_WEIGHTS = { book: 0.45, object: 0.25, band: 0.20, "stack-cover": 0.10 };

const GESTURES = [
  ["slowDrag", slowDrag, 0.50],
  ["fling", fastFling, 0.10],
  ["pause", dragWithPause, 0.10],
  ["dirChange", dragChangeDirection, 0.15],
  ["longPress", longPressThenDrag, 0.15],
];

function pickGesture(rng) {
  let r = rng(), acc = 0;
  for (const [name, fn, w] of GESTURES) {
    acc += w;
    if (r <= acc) return { name, fn };
  }
  return { name: "slowDrag", fn: slowDrag };
}

/* ------------------------------------------------------------- one fuzz */

async function fuzzVariant(variant) {
  const browser = await launch();
  const { context } = await newContext(browser, profileName);
  const page = await context.newPage();
  const errors = attachErrorRecorder(page);
  await installProbe(page);

  let session = await openTarget(page, { variant, base: BASE, viaHost });
  let { target, frame, offset } = session;
  const input = profile.input === "touch" ? await touchDriver(page) : mouseDriver(page);

  const scrollAndMeasure = async () => {
    await frame.evaluate(() =>
      document.querySelector("#caseFit")?.scrollIntoView({ block: "center", behavior: "instant" }));
    await page.waitForTimeout(200);
    return remeasure(target, frame, offset);
  };
  let geom = await scrollAndMeasure();

  const rng = makeRng(SEED * 104729 + variant.charCodeAt(0));
  const tally = {
    moved: 0, refused: 0, noop: 0, dragDied: 0, corrupt: 0, stuckUi: 0, errors: 0,
    othersMoved: 0, depthFlippedUnintended: 0, depthFlippedIntended: 0, canceled: 0,
  };
  const bPlans = {};
  const rows = [];
  const violationsSeen = [];

  const recover = async (reason) => {
    tally.corrupt++;
    await snap(page, `fuzz-${variant}-${profileName}-CORRUPT-${reason}`);
    // full reload: clears any stuck drag state, re-runs the probe init script
    session = await openTarget(page, { variant, base: BASE, viaHost });
    target = session.target; frame = session.frame; offset = session.offset;
    geom = await scrollAndMeasure();
  };

  for (let i = 0; i < N; i++) {
    if (resetEach) await target.reset(frame);
    await target.settle();
    geom = await remeasure(target, frame, offset);
    const items = await target.items(frame, geom);
    const item = pickItem(items, variant === "b" ? B_WEIGHTS : C_WEIGHTS, rng);
    if (!item) { rows.push({ i, note: "no pickable item" }); continue; }

    // --- choose a target point -------------------------------------------
    const mode = rng();
    const grab = { x: item.view.cx, y: item.view.cy };
    let to;
    if (mode < 0.60) {
      // somewhere else on the shelf
      to = sceneToView(geom, { x: 10 + rng() * 540, y: 30 + rng() * 210 });
    } else if (mode < 0.85) {
      // small local adjustment (±35 scene px)
      to = { x: grab.x + (rng() * 70 - 35) * geom.scale, y: grab.y + (rng() * 30 - 15) * geom.scale };
    } else {
      // off the shelf (above/below) — exercises the cancel/put-back path
      const dir = rng() < 0.5 ? -1 : 1;
      to = { x: grab.x + (rng() * 80 - 40), y: geom.view.top + dir * (70 + rng() * 90) + (dir > 0 ? geom.view.height : 0) };
      to.y = Math.max(8, Math.min(profile.viewport.height - 8, to.y));
    }

    const { name: gestureName, fn: gesture } = pickGesture(rng);
    const dxScene = (to.x - grab.x) / geom.scale;
    const dyScene = (to.y - grab.y) / geom.scale;
    const intendedDepth = Math.abs(dyScene) >= 45 && Math.abs(dyScene) >= Math.abs(dxScene) * 0.9;

    const before = await target.readState(frame);
    await drainProbe(frame);
    let debugAtRelease = null;
    const gopts = {
      rng,
      durationMs: 380 + rng() * 620,
      wobbleAmp: 1.5 + rng() * 3,
      jitterSigma: 0.6 + rng() * 1.0,
      onBeforeUp: async () => { debugAtRelease = await target.dragDebug(frame); },
    };
    let crashed = null;
    try {
      await gesture(input, grab, to, gopts);
    } catch (err) { crashed = err.message; }
    try { if (input.activeFingers?.() > 0) await input.upAll(); } catch { /* ignore */ }
    await target.settle();

    const drain = await drainProbe(frame);
    const probe = summarizeProbe(drain);
    const after = await target.readState(frame);
    const stuck = await frame.evaluate(() => ({
      ghosts: document.querySelectorAll(".drag-ghost").length,
      bodyDragging: document.body.classList.contains("is-dragging"),
    }));

    let cls, violations;
    const geomAfter = await remeasure(target, frame, offset);
    if (variant === "b") {
      cls = inv.bClassify(before, after, {
        toast: after.toastShown ? after.toast : "", debugAtRelease, probeSummary: probe,
      });
      violations = inv.bCheckAll(after, geomAfter);
      const pk = debugAtRelease?.plan?.kind ?? "none";
      bPlans[pk] = bPlans[pk] ?? { n: 0, refused: 0 };
      bPlans[pk].n++;
      if (debugAtRelease?.refused) bPlans[pk].refused++;
    } else {
      const srcStackId = before.state.stacks.find((s) => s.books.some((b) => b.id === item.id))?.id;
      cls = inv.cClassify(before, after, {
        id: item.id, kind: item.kind === "band" ? "band" : item.kind === "stack-cover" ? "stack" : item.kind,
        srcStackId, intendedDepthChange: intendedDepth,
      }, { toast: after.toastShown ? after.toast : "", last: after.last });
      violations = inv.cCheckAll(after.state);
    }

    // --- accounting --------------------------------------------------------
    tally[cls.outcome] = (tally[cls.outcome] ?? 0) + 1;
    if (probe.hasCancel) tally.canceled++;
    if (cls.othersMoved?.length) tally.othersMoved++;
    if (variant === "c") {
      if (cls.depthFlipped) {
        if (intendedDepth) tally.depthFlippedIntended++;
        else tally.depthFlippedUnintended++;
      }
    }
    if (stuck.ghosts > 0 || stuck.bodyDragging) tally.stuckUi++;
    if (errors.length) { tally.errors += errors.length; errors.length = 0; }
    if (violations.length) violationsSeen.push({ i, violations });

    rows.push({
      i, item: `${item.kind}:${item.id}`, gesture: gestureName,
      dxScene: Math.round(dxScene), dyScene: Math.round(dyScene),
      intendedDepth, outcome: cls.outcome,
      planB: debugAtRelease?.plan?.kind ?? null,
      refusedFlag: debugAtRelease?.refused ?? null,
      previewTotalB: debugAtRelease?.previewTotal ?? null,
      hudC: debugAtRelease?.hud ?? null,
      othersMoved: cls.othersMoved?.length ?? 0,
      depthFlipped: !!cls.depthFlipped,
      cancel: probe.hasCancel, detached: probe.detachedTargets,
      stuckUi: stuck.ghosts > 0 || stuck.bodyDragging,
      violations, notes: cls.notes, crashed,
      last: variant === "c" ? after.last.slice(0, 70) : after.meter,
    });

    if (violations.length || stuck.ghosts > 0 || stuck.bodyDragging) {
      await recover(`iter${i}`);
    }
  }

  const completed = rows.filter((r) => !r.crashed).length;
  const refusalRate = completed ? tally.refused / completed : 0;
  const report = {
    variant, profile: profile.label, viaHost, n: N, seed: SEED, resetEach,
    tally, refusalRatePct: +(refusalRate * 100).toFixed(1),
    bPlans: variant === "b" ? bPlans : undefined,
    violationsSeen, rows,
  };
  await snap(page, `fuzz-${variant}-${profileName}-final`);
  await context.close();
  await browser.close();
  return report;
}

/* ------------------------------------------------------------------- run */

const out = { startedAt: new Date().toISOString(), base: BASE, reports: [] };
for (const variant of variants) {
  console.log(`\n=== fuzz ${variant} · ${profile.label}${viaHost ? " · hosted" : ""} · N=${N} seed=${SEED} ===`);
  const report = await fuzzVariant(variant);
  out.reports.push(report);
  console.log(`tally:`, JSON.stringify(report.tally));
  console.log(`refusal rate: ${report.refusalRatePct}%`);
  if (report.bPlans) console.log(`plans:`, JSON.stringify(report.bPlans));
  if (report.violationsSeen.length) {
    console.log(`INVARIANT VIOLATIONS:`);
    for (const v of report.violationsSeen.slice(0, 10)) console.log(`  iter ${v.i}: ${v.violations.join("; ")}`);
  }
  for (const r of report.rows) {
    console.log(`  [${String(r.i).padStart(2)}] ${r.item} ${r.gesture} dx=${r.dxScene} dy=${r.dyScene} → ${r.outcome}${r.othersMoved ? ` othersMoved=${r.othersMoved}` : ""}${r.depthFlipped ? ` DEPTHFLIP${r.intendedDepth ? "(intended)" : "(UNINTENDED)"}` : ""}${r.cancel ? " CANCEL" : ""}${r.stuckUi ? " STUCK-UI" : ""}${r.violations?.length ? " VIOLATIONS:" + r.violations.join(";") : ""}`);
  }
}
out.finishedAt = new Date().toISOString();
const file = await writeReport(`fuzz-${new Date().toISOString().replace(/[:.]/g, "-")}.json`, out);
console.log(`\nreport: ${file}`);
