/**
 * Scenario matrix runner for the shelf prototypes.
 *
 *   node run.mjs [--variant b|c|both] [--profile phone|desktop|both]
 *                [--host] [--only <substr>] [--base <url>] [--shots always]
 *
 * Profiles: desktop-mouse 900×1000 (synthesized mouse, pointerType "mouse")
 *           phone-touch  390×844 DPR3 isMobile (CDP touch, pointerType "touch")
 * --host runs against index.html?variant=… (the iframe the real user sees).
 *
 * Every scenario starts from a reset scene, runs one gesture family, checks
 * invariants and records an outcome. Screenshots on failure land in shots/.
 * A JSON report lands in reports/.
 */
import {
  launch, newContext, attachErrorRecorder, snap, writeReport,
  record, summarizeResults, results, PROFILES,
} from "./session.mjs";
import { installProbe, drainProbe, summarizeProbe } from "./probe.mjs";
import { openTarget, remeasure, sceneToView, hitInfoAt } from "./targets.mjs";
import {
  touchDriver, mouseDriver, slowDrag, fastFling, dragWithPause,
  dragChangeDirection, longPressThenDrag, twoFingerScrollAttempt,
  dragThenForceCancel, tap, makeRng, dragThenTarget,
} from "./gestures.mjs";
import * as inv from "./invariants.mjs";

/* ------------------------------------------------------------------ args */

const args = process.argv.slice(2);
const arg = (name, dflt) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const variantArg = arg("variant", "both");
const profileArg = arg("profile", "both");
const onlyArg = arg("only", "");
const viaHost = args.includes("--host");
const shotsAlways = arg("shots", "") === "always";
const BASE = arg("base", process.env.SHELF_PROTO_BASE || "http://192.168.31.221:8765");

const variants = variantArg === "both" ? ["b", "c"] : [variantArg];
const profiles = profileArg === "both" ? ["desktop", "phone"] : [profileArg];

/* ------------------------------------------------------------- utilities */

function rngFor(id) { return makeRng(id * 7919 + 13); }

async function prepare(ctx, { reset = true } = {}) {
  if (reset) await ctx.target.reset(ctx.frame);
  await ctx.target.settle();
  ctx.geom = await remeasure(ctx.target, ctx.frame, ctx.offset);
  await drainProbe(ctx.frame);
  ctx.errors.length = 0;
}

async function scrollCaseIntoView(ctx) {
  await ctx.frame.evaluate(() =>
    document.querySelector("#caseFit")?.scrollIntoView({ block: "center", behavior: "instant" }));
  await ctx.page.waitForTimeout(250);
}

async function finish(ctx, sc, extra = {}) {
  const drain = await drainProbe(ctx.frame);
  const probeSummary = summarizeProbe(drain);
  const violations = extra.violations ?? [];
  if (ctx.errors.length) violations.push(...ctx.errors.map((e) => `${e.kind}: ${e.text}`));
  return { drain, probeSummary, violations };
}

/* ------------------------------------------------------- B scenario impls */

/** Shared B drag: returns {before, after, debug, toast, cls, promise}. */
async function bDrag(ctx, fromItem, toPoint, gesture = slowDrag, gopts = {}) {
  const { target, frame, page, geom } = ctx;
  const before = await target.readState(frame);
  let debugAtRelease = null;
  const rng = gopts.rng ?? Math.random;
  const onBeforeUp = async () => {
    debugAtRelease = await target.dragDebug(frame);
    gopts.captureDevText && (gopts.captureDevText.value = (await target.readState(frame)).devText);
  };
  await gesture(ctx.input, fromItem, toPoint, { ...gopts, rng, onBeforeUp });
  await target.settle();
  const after = await target.readState(frame);
  const cls = inv.bClassify(before, after, {
    toast: after.toastShown ? after.toast : "",
    debugAtRelease,
    probeSummary: gopts.probeSummary ?? null,
  });
  return { before, after, debugAtRelease, cls };
}

/* Checks that are about a mechanism both variants share (the drag ghost
   is built the same way in both files), so both spread it rather than one
   variant owning the guarantee. */
const SHARED_SCENARIOS = [
  {
    id: "all-svg-references-resolve",
    title: "no object silently loses its fill: every url(#id) resolves",
    profiles: ["phone", "desktop"],
    evidence: false,
    async run(ctx) {
      // A redraw replaced the page-level <defs> block and dropped the plant's
      // two gradients while `plantSVG()` kept filling its leaves with
      // `url(#plLeaf)`. Every leaf rendered as nothing and the plant became
      // bare stems - and no check noticed, because the SVG is still present,
      // has a size and sits inside the shelf. A missing paint server is
      // invisible to geometry, so assert the references against the document.
      const { frame } = ctx;
      const res = await frame.evaluate(() => {
        const missing = [];
        const seen = new Set();
        for (const el of document.querySelectorAll("*")) {
          for (const attr of ["fill", "stroke"]) {
            const v = el.getAttribute && el.getAttribute(attr);
            if (!v) continue;
            const m = /^url\(["']?#([^"')]+)["']?\)$/.exec(v.trim());
            if (!m) continue;
            const id = m[1];
            const key = attr + ":" + id;
            if (seen.has(key)) continue;
            seen.add(key);
            // getElementById is the resolution Chromium itself performs.
            if (!document.getElementById(id)) {
              missing.push({ attr, id, tag: el.tagName.toLowerCase(), cls: String(el.className.baseVal ?? el.className).slice(0, 40) });
            }
          }
        }
        // A gradient that resolves but has no stops paints nothing either.
        const emptyStops = [];
        for (const g of document.querySelectorAll("linearGradient, radialGradient")) {
          if (!g.querySelector("stop")) emptyStops.push(g.id || "(no id)");
        }
        return { missing, emptyStops, checked: seen.size };
      });
      const issues = [];
      for (const m of res.missing) issues.push(`${m.attr}="url(#${m.id})" on ${m.tag}.${m.cls} has no such element`);
      for (const g of res.emptyStops) issues.push(`gradient #${g} has no <stop>`);
      // The plant is the object that made this bug visible; assert it actually
      // paints ink rather than assuming the reference check is enough.
      const plantInk = await frame.evaluate(() => {
        const el = document.querySelector(".object-wrap.plant, .item.object.obj-plant");
        if (!el) return null;
        const svg = el.querySelector("svg");
        if (!svg) return { note: "plant has no svg" };
        let leaf = 0, whole = 0;
        for (const p of svg.querySelectorAll("path, ellipse, rect")) {
          const fill = (p.getAttribute("fill") || "").trim();
          let bb;
          try { bb = p.getBBox(); } catch { continue; }
          const a = bb.width * bb.height;
          whole += a;
          // Leaves are the gradient-filled paths. A pot is a flat dark fill.
          if (fill.startsWith("url(")) leaf += a;
        }
        // Report the leaf share of the whole drawing, not an absolute area: C's
        // plant is 52 scene px wide against B's 72, so an absolute px² floor
        // fails a perfectly healthy C. A plant that lost its foliage keeps only
        // the hay-like stems, which is a few percent of the drawing.
        return { leafArea: Math.round(leaf), wholeArea: Math.round(whole),
          share: whole ? +(leaf / whole).toFixed(3) : 0 };
      });
      if (plantInk && plantInk.share < 0.25) {
        issues.push(`the plant's gradient-filled leaves are only ${(plantInk.share * 100).toFixed(0)}% of the drawing — it has lost its foliage`);
      }
      return {
        status: issues.length ? "fail" : "pass",
        detail: issues.length ? issues.join("; ")
          : `${res.checked} paint references resolve${plantInk?.share ? `, plant foliage ${(plantInk.share * 100).toFixed(0)}% of its drawing` : ""}`,
        data: { ...res, plantInk },
      };
    },
  },
  {
    id: "ghost-holds-the-grabbed-art",
    title: "the drag ghost paints under the finger: no jump, no offset silhouette",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // The user's report: "when long pressing they jump and I'm able to move
      // only a silhouette". The ghost was a clone of the live element, and the
      // live element is absolutely positioned INSIDE its parent, so the clone
      // kept `left:49px` (candle) / `bottom:95px` (skull) and painted outside
      // its own box. Mid-drag screenshots did not catch it because the ghost is
      // gone by the time the drop is inspected, and every rect-level invariant
      // asks about the committed scene.
      //
      // Measures the promise directly: with the finger held still nothing may
      // appear; once moving, the painted art must sit inside the ghost box and
      // that box must follow the finger with no drift.
      const { target, frame, geom } = ctx;
      // One pick per variant: B stores the candle in a stack's front slot and
      // the skull on top of it, while C keeps both as free-standing objects.
      // What matters is that a dark object held over the dark case is visible
      // and under the finger, not which slot it lives in.
      const picks = ctx.variant === "b"
        ? [
            { kinds: ["front"], name: "candle" },
            { kinds: ["top"], name: "skull" },
            { kinds: ["object"], name: "frame" },
          ]
        : [
            { kinds: ["object"], match: /candle/i, name: "candle" },
            { kinds: ["object"], match: /skull/i, name: "skull" },
            { kinds: ["object"], match: /frame/i, name: "frame" },
          ];
      const rows = [];
      let bad = 0;
      for (const pick of picks) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const it = items.find((i) => pick.kinds.includes(i.kind) &&
          (!pick.match || pick.match.test(i.label || "")));
        if (!it) { rows.push({ item: pick.name, skipped: "not in this scene" }); continue; }
        const from = { x: it.view.cx, y: it.view.cy };
        let held = null;
        let mid = null;
        let atStart = null;
        await ctx.input.down(from);
        await ctx.page.waitForTimeout(700);
        held = await frame.evaluate(() => ({
          ghost: !!document.querySelector(".drag-ghost"),
          dragging: document.body.classList.contains("is-dragging"),
        }));
        // Small, deliberate travel: enough to activate, not enough to re-plan.
        for (let i = 1; i <= 8; i++) {
          await ctx.input.move({ x: from.x - (26 * i) / 8, y: from.y - (30 * i) / 8 });
          await ctx.page.waitForTimeout(30);
        }
        await ctx.page.waitForTimeout(200);
        mid = await frame.evaluate(() => {
          const g = document.querySelector(".drag-ghost");
          if (!g) return null;
          const gr = g.getBoundingClientRect();
          // Largest painted descendant: the art itself, whatever the wrapper.
          const painted = [...g.querySelectorAll("svg, .book, .band, .object-wrap, [data-zone]")]
            .map((el) => { const r = el.getBoundingClientRect(); return { w: r.width, h: r.height, l: r.left, t: r.top }; });
          const big = painted.length
            ? painted.reduce((a, b) => (a.w * a.h >= b.w * b.h ? a : b))
            : null;
          return {
            box: [gr.left, gr.top, gr.width, gr.height],
            art: big,
            filter: getComputedStyle(g).filter,
          };
        });
        await ctx.input.upAll();
        await target.settle();

        const grabX = from.x - it.view.left;
        const grabY = from.y - it.view.top;
        const wantX = from.x - 26 - grabX;
        const wantY = from.y - 30 - grabY;
        const issues = [];
        if (held.ghost) issues.push("a still long press created a ghost");
        if (!mid) issues.push("no ghost once moving");
        else {
          const dx = mid.box[0] - wantX, dy = mid.box[1] - wantY;
          if (Math.abs(dx) > 1.5 || Math.abs(dy) > 1.5) {
            issues.push(`ghost corner is ${dx.toFixed(1)},${dy.toFixed(1)} px from the finger's grab point`);
          }
          if (mid.art) {
            // Compare CENTRES, not bounding boxes. A frame is drawn with a
            // small `rotate()` lean, and the bbox of a rotated rect is larger
            // than the rect by 2*h*sin(theta) — ~2px at 1.6deg. That is the
            // art, not a drift, so bbox-vs-box equality would fail a correct
            // ghost. The promise is that the art is centred in the ghost and
            // that the ghost is under the finger.
            const artCx = mid.art.l + mid.art.w / 2;
            const artCy = mid.art.t + mid.art.h / 2;
            const boxCx = mid.box[0] + mid.box[2] / 2;
            const boxCy = mid.box[1] + mid.box[3] / 2;
            const offX = artCx - boxCx, offY = artCy - boxCy;
            if (Math.abs(offX) > 1.5 || Math.abs(offY) > 1.5) {
              issues.push(`art is ${offX.toFixed(1)},${offY.toFixed(1)} px off the centre of the ghost`);
            }
          }
          // A dark candle/skull needs a lift to separate it from the case
          // (luminance 22-42 vs a ~20 body). drop-shadow follows the art's
          // alpha; an outline would be a rectangle.
          if (!mid.filter || mid.filter === "none") issues.push("the ghost has no lift, so a dark object vanishes");
        }
        if (issues.length) bad++;
        rows.push({ item: pick.name, ok: !issues.length, held, mid: mid?.box, issues });
      }
      await snap(ctx.page, "b-ghost-fidelity");
      return {
        status: bad ? "fail" : "pass",
        detail: rows.map((r) => r.skipped ? `${r.item}: skipped (${r.skipped})`
          : `${r.item}: ${r.ok ? "holds the finger, art inside the box" : r.issues.join("; ")}`).join(" · "),
        data: { rows },
      };
    },
  },
  {
    id: "long-press-is-not-a-text-gesture",
    title: "a long press on the shelf never selects text or opens the callout menu",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // The user's screenshot showed Android's Copy / Select all menu over the
      // case. On a phone a long press is the start of a drag, so neither the
      // system callout nor a DOM selection may appear. Chromium headless cannot
      // raise the Android callout, so this asserts the mechanisms that cause it:
      // the CSS opt-out is declared and the events are cancelled.
      const { target, frame, geom } = ctx;
      await prepare(ctx);
      const items = await target.items(frame, geom);
      const book = items.find((i) => i.kind === "book");
      if (!book) return { status: "info", detail: "no book in this scene" };
      await ctx.input.down({ x: book.view.cx, y: book.view.cy });
      await ctx.page.waitForTimeout(700);
      const state = await frame.evaluate(() => {
        const cs = getComputedStyle(document.body);
        const targetEl = document.querySelector(".book") || document.body;
        // Dispatch the two events that open the callout / start a selection
        // drag, and record whether the page cancelled them.
        const fire = (type) => {
          const ev = new Event(type, { bubbles: true, cancelable: true });
          targetEl.dispatchEvent(ev);
          return ev.defaultPrevented;
        };
        // Chromium DROPS -webkit-touch-callout at parse time, so it can never be
        // read back from computed style or cssRules. Assert the declaration in
        // the stylesheet text instead; that is the only evidence available in
        // this engine, and it is what Android's WebView reads.
        const styles = [...document.querySelectorAll("style")].map((s) => s.textContent).join("\n");
        const state = getComputedStyle(document.documentElement);
        return {
          calloutDeclared: /-webkit-touch-callout\s*:\s*none/.test(styles),
          userSelect: cs.userSelect || cs.getPropertyValue("-webkit-user-select").trim(),
          touchAction: state.touchAction,
          selection: String(window.getSelection()),
          contextmenuCanceled: fire("contextmenu"),
          selectstartCanceled: fire("selectstart"),
        };
      });
      await ctx.input.upAll();
      await target.settle();
      const issues = [];
      if (state.selection) issues.push(`text got selected: "${state.selection.slice(0, 30)}"`);
      if (!state.calloutDeclared) issues.push("the stylesheet does not declare -webkit-touch-callout:none");
      if (state.userSelect !== "none") issues.push(`user-select is "${state.userSelect}"`);
      if (!state.contextmenuCanceled) issues.push("contextmenu is not cancelled");
      if (!state.selectstartCanceled) issues.push("selectstart is not cancelled");
      return {
        status: issues.length ? "fail" : "pass",
        detail: issues.length ? issues.join("; ") : "no selection, callout opted out, both events cancelled",
        data: state,
      };
    },
  },
];

const B_SCENARIOS = [
  ...SHARED_SCENARIOS,
  {
    id: "b-touch-survival-reorder",
    title: "touch drag survives shelf re-renders; edge reorder is accepted",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const items = await ctx.target.items(ctx.frame, ctx.geom);
      const b2 = items.find((i) => i.kind === "book" && i.id === "b2");
      const b4 = items.find((i) => i.kind === "book" && i.id === "b4");
      // drop on b4's LEFT edge zone → bookReorder before b4 (accepted)
      const edge = Math.min(14, Math.max(5, b4.view.width * 0.3));
      const to = { x: b4.view.left + edge * 0.4, y: b4.view.cy };
      const r = await bDrag(ctx, { x: b2.view.cx, y: b2.view.cy }, to, slowDrag, { rng: rngFor(1), durationMs: 650 });
      const { probeSummary, violations } = await finish(ctx, this);
      const ok = r.cls.outcome === "moved" && !probeSummary.hasCancel && violations.length === 0;
      return {
        status: ok ? "pass" : "fail",
        detail: `outcome=${r.cls.outcome} plan=${r.debugAtRelease?.plan?.kind} cancels=${probeSummary.hasCancel} lostCapture=${probeSummary.lostCapture} seqChanged=${r.cls.diff.seqChanged} moved=${JSON.stringify(r.cls.diff.movedBooks)}`,
        data: { violations, notes: r.cls.notes, stream: probeSummary.line.slice(0, 600) },
      };
    },
  },
  {
    id: "b-refusal-grid",
    title: "what fraction of book drops refuse, from the default 529/560 scene",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      const { target, frame, geom } = ctx;
      const rows = [];
      let refused = 0, accepted = 0;
      const byPlan = {};
      // drop b3 across 21 x positions spanning the shelf, at book mid height
      const N = 21;
      for (let i = 0; i < N; i++) {
        await prepare(ctx);
        const g = ctx.geom;
        const items = await target.items(frame, g);
        const b3 = items.find((x) => x.kind === "book" && x.id === "b3");
        const sceneX = 8 + (544 * i) / (N - 1);
        const sceneY = 150;
        const to = sceneToView(g, { x: sceneX, y: sceneY });
        if (to.y < 4 || to.y > ctx.page.viewportSize().height - 4) continue;
        const r = await bDrag(ctx, { x: b3.view.cx, y: b3.view.cy }, to, slowDrag, {
          rng: rngFor(100 + i), durationMs: 480,
        });
        const plan = r.debugAtRelease?.plan;
        const isRefused = r.debugAtRelease?.refused === true;
        byPlan[plan?.kind ?? "none"] = byPlan[plan?.kind ?? "none"] ?? { n: 0, refused: 0 };
        byPlan[plan?.kind ?? "none"].n++;
        if (isRefused) { refused++; byPlan[plan?.kind ?? "none"].refused++; }
        else accepted++;
        rows.push({ i, sceneX: Math.round(sceneX), plan: plan?.kind, target: plan?.targetBookId ?? plan?.index ?? null, refused: isRefused, previewTotal: r.debugAtRelease?.previewTotal });
      }
      const { violations } = await finish(ctx, this);
      const rate = refused / (refused + accepted);
      await snap(ctx.page, `b-refusal-grid-${ctx.profileName}`);
      return {
        status: "info",
        detail: `refusal rate ${refused}/${refused + accepted} = ${(rate * 100).toFixed(0)}% of book drops across the shelf; byPlan=${JSON.stringify(byPlan)}`,
        data: { rows, violations },
      };
    },
  },
  {
    id: "b-book-on-book-always-refuses",
    title: "every book-on-book (stack) drop refuses from the default scene",
    profiles: ["phone"],
    evidence: true,
    async run(ctx) {
      const { target, frame } = ctx;
      const pairs = [["b1", "b4"], ["b2", "b5"], ["b4", "b2"], ["b6", "b1"], ["b5", "b6"]];
      const out = [];
      for (const [srcId, dstId] of pairs) {
        await prepare(ctx);
        const items = await target.items(frame, ctx.geom);
        const src = items.find((x) => x.kind === "book" && x.id === srcId);
        const dst = items.find((x) => x.kind === "book" && x.id === dstId);
        // Aim at the target's HEAD, not its centre. Centre-to-centre is a pure
        // HORIZONTAL drag, which must reorder rather than stack: stacking is a
        // lift-and-lay-on, and "above" now requires a deliberate vertical
        // gesture (see computeBookPlan). This scenario is about whether a
        // book-on-book drop is refused for width reasons, so it has to perform
        // the stack gesture, not a sideways shove that happens to end on a spine.
        // Measured: with this aim all five pairs still plan "above" and still
        // refuse (totals 739,728,727,747,740 vs 560).
        const r = await bDrag(ctx, { x: src.view.cx, y: src.view.cy },
          { x: dst.view.cx, y: dst.view.top + dst.view.height * 0.22 },
          slowDrag, { rng: rngFor(2), durationMs: 550 });
        out.push({
          pair: `${srcId}→${dstId}`,
          plan: r.debugAtRelease?.plan?.kind,
          refused: r.debugAtRelease?.refused === true,
          previewTotal: r.debugAtRelease?.previewTotal,
          outcome: r.cls.outcome,
          toast: r.after.toastShown ? r.after.toast : "",
        });
      }
      const allAbove = out.every((o) => o.plan === "above");
      const allRefused = out.every((o) => o.refused && o.outcome === "refused");
      await snap(ctx.page, "b-book-on-book-refusals");
      return {
        status: allAbove && allRefused ? "info" : "fail",
        detail: `${out.length}/${out.length} book-on-book drops planned "above", ${out.filter((o) => o.refused).length} refused (previewTotals ${out.map((o) => o.previewTotal).join(",")} vs 560) — model consequence of honest widths`,
        data: { out },
      };
    },
  },
  {
    id: "b-grip-unreachable-on-touch",
    title: "every group has a move affordance that touch can find (rail tab, else grip)",
    profiles: ["phone"],
    evidence: true,
    async run(ctx) {
      await prepare(ctx);
      const items = await ctx.target.items(ctx.frame, ctx.geom);
      const rails = items.filter((i) => i.kind === "rail");
      if (rails.length) {
        // The rail replaced the hover grips: one visible tab per group is the
        // whole point. Check it is actually visible and finger-sized.
        const rows = rails.map((r) => ({
          tab: `${r.label}:${r.id}`,
          opacity: r.opacity,
          viewPx: `${Math.round(r.view.width)}×${Math.round(r.view.height)}`,
        }));
        const invisible = rails.filter((r) => r.opacity < 0.5 || !r.visible).length;
        const tiny = rails.filter((r) => r.view.width < 24 || r.view.height < 24).length;
        const bad = invisible > 0 || tiny > 0;
        await snap(ctx.page, "b-rail-reachability");
        return {
          status: bad ? "fail" : "pass",
          detail: `${rails.length} rail tabs: ${invisible} invisible, ${tiny} smaller than 24px on screen${bad ? "" : " — every group is movable on touch without hover"}`,
          data: { rows },
        };
      }
      const grips = items.filter((i) => i.kind === "grip");
      if (!grips.length) {
        return { status: "fail", detail: "no move affordance at all: no .rail-cell and no .grip in the shelf — nothing on touch can move a group" };
      }
      const rows = grips.map((g) => ({
        grip: g.id,
        opacity: g.opacity,
        viewPx: `${Math.round(g.view.width)}×${Math.round(g.view.height)}`,
      }));
      const invisible = grips.filter((g) => g.opacity < 0.1).length;
      const tiny = grips.filter((g) => g.view.width < 24 || g.view.height < 24).length;
      // prove hover-only: no hover on touch; check computed rule reacts to :hover only
      const hoverRule = await ctx.frame.evaluate(() => {
        let found = false;
        for (const sheet of document.styleSheets)
          for (const rule of sheet.cssRules)
            if (rule.selectorText?.includes(":hover") && rule.selectorText?.includes(".grip") && /opacity/.test(rule.cssText)) found = true;
        return found;
      });
      const bad = invisible > 0 && tiny === grips.length && hoverRule;
      await snap(ctx.page, "b-grip-reachability");
      return {
        status: bad ? "fail" : "info",
        detail: `${grips.length} grips: ${invisible} fully invisible without hover, ${tiny}/${grips.length} smaller than 24px on screen, hover-only CSS rule present=${hoverRule} → moving runs/stacks/gaps is impossible to discover on touch`,
        data: { rows },
      };
    },
  },
  {
    id: "b-stack-handle-blind-drag",
    title: "the stack is movable from its always-visible rail tab",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const items = await ctx.target.items(ctx.frame, ctx.geom);
      // Prefer the rail tab (always visible); fall back to the old grip.
      const handle = items.find((i) => i.kind === "rail" && i.label === "stack")
        ?? items.find((i) => i.kind === "grip" && i.id.includes("stack-handle"));
      if (!handle) {
        return { status: "fail", detail: "no stack affordance found (neither .rail-cell nor .stack-handle)" };
      }
      const before = await ctx.target.readState(ctx.frame);
      const to = { x: handle.view.cx - 60 * ctx.geom.scale, y: handle.view.cy };
      await slowDrag(ctx.input, { x: handle.view.cx, y: handle.view.cy }, to, { rng: rngFor(3), durationMs: 600 });
      await ctx.target.settle();
      const after = await ctx.target.readState(ctx.frame);
      const { probeSummary, violations } = await finish(ctx, this);
      const moved = before.seq.join("|") !== after.seq.join("|");
      return {
        status: moved ? "pass" : "fail",
        detail: `${handle.kind === "rail" ? "rail tab" : "stack handle"} is ${Math.round(handle.view.width)}×${Math.round(handle.view.height)}px on screen at opacity ${handle.opacity}; blind drag ${moved ? "moved the stack" : "did NOT move the stack"}`,
        data: { violations, cancels: probeSummary.hasCancel },
      };
    },
  },
  {
    id: "b-object-attach-default-front",
    title: "object dropped on a group attaches in front (no width, accepted)",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame } = ctx;
      const items = await target.items(frame, ctx.geom);
      const frameObj = items.find((i) => i.kind === "object" && i.label === "frame");
      const plant = items.find((i) => i.kind === "object" && i.label === "plant");
      const from = { x: frameObj.view.cx, y: frameObj.view.cy };
      const to = { x: plant.view.cx, y: plant.view.bottom - 10 };
      const before = await target.readState(frame);
      let debugAtRelease = null;
      await slowDrag(ctx.input, from, to, { rng: rngFor(4), durationMs: 650, onBeforeUp: async () => { debugAtRelease = await target.dragDebug(frame); } });
      await target.settle();
      const after = await target.readState(frame);
      const { violations } = await finish(ctx, this);
      const plan = debugAtRelease?.plan;
      // An object dropped onto another object must attach to THAT object in
      // front (objects never take a width, and legalSlot forces front for an
      // object target). Checking only kind==="attach" let a wrong-target,
      // wrong-slot plan pass: the drag crossed the run on its way to the
      // plant, and the keep-alive corridor pinned the run as the target.
      const ok = plan?.kind === "attach"
        && plan.targetType === "object"
        && plan.slot === "front"
        && after.seq.join("|") !== before.seq.join("|");
      return {
        status: ok ? "pass" : "fail",
        detail: `plan=${plan?.kind}/${plan?.slot} target=${plan?.targetType}:${plan?.targetGid} refused=${debugAtRelease?.refused} seqChanged=${after.seq.join("|") !== before.seq.join("|")} — dropping on the plant must attach to the plant in front`,
        data: { plan, violations, devAfter: after.devText.slice(0, 400) },
      };
    },
  },
  {
    id: "b-object-top-on-stack-refuses",
    title: "dropping an object On Top of the stack refuses (displaced skull needs 56px)",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const frameObj = items.find((i) => i.kind === "object" && i.label === "frame");
      const band = items.find((i) => i.kind === "band" && i.id === "s3"); // top band
      const to = { x: band.view.cx, y: band.view.top + 2 };
      let debugAtRelease = null;
      await slowDrag(ctx.input, { x: frameObj.view.cx, y: frameObj.view.cy }, to, {
        rng: rngFor(5), durationMs: 650,
        onBeforeUp: async () => { debugAtRelease = await target.dragDebug(frame); },
      });
      await target.settle();
      const after = await target.readState(frame);
      const plan = debugAtRelease?.plan;
      await finish(ctx, this);
      return {
        status: "info",
        detail: `drop on stack top: plan=${plan?.kind}/${plan?.slot ?? "-"} refused=${debugAtRelease?.refused} previewTotal=${debugAtRelease?.previewTotal} toast="${after.toastShown ? after.toast : ""}"`,
        data: { plan },
      };
    },
  },
  {
    id: "b-cancel-commits-phantom-drop",
    title: "pointercancel mid-drag COMMITS the drop (handler = onPointerUp)",
    profiles: ["phone"],
    evidence: true,
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const b2 = items.find((i) => i.kind === "book" && i.id === "b2");
      const b5 = items.find((i) => i.kind === "book" && i.id === "b5");
      const before = await target.readState(frame);
      const edge = Math.min(14, Math.max(5, b5.view.width * 0.3));
      const to = { x: b5.view.left + edge * 0.4, y: b5.view.cy };
      let debugAtCancel = null;
      await dragThenForceCancel(ctx.input, { x: b2.view.cx, y: b2.view.cy }, to, {
        rng: rngFor(6), cancelAt: 0.92, durationMs: 600,
        onBeforeCancel: async () => { debugAtCancel = await target.dragDebug(frame); },
      });
      await target.settle();
      const after = await target.readState(frame);
      const { probeSummary } = await finish(ctx, this);
      const changed = before.seq.join("|") !== after.seq.join("|");
      await snap(ctx.page, "b-cancel-commits");
      return {
        status: changed ? "fail" : "pass",
        detail: changed
          ? `CONFIRMED BUG: browser pointercancel (scroll takeover / system gesture / incoming call) committed a phantom drop — seq changed without any pointerup (plan at cancel: ${JSON.stringify(debugAtCancel?.plan)})`
          : `cancel did not commit (plan at cancel: ${JSON.stringify(debugAtCancel?.plan)})`,
        data: { before: before.seq, after: after.seq, probeSummary: probeSummary.line.slice(0, 400) },
      };
    },
  },
  {
    id: "b-scroll-takeover-above-books",
    title: "touch above the books (group area, touch-action auto) scrolls the page",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { frame, geom } = ctx;
      const p = sceneToView(geom, { x: 120, y: 8 }); // cavity top inside a group row
      const hit = await hitInfoAt(frame, ctx.offset, p);
      const beforeY = await frame.evaluate(() => Math.round(window.scrollY));
      await slowDrag(ctx.input, p, { x: p.x, y: p.y + 220 }, { rng: rngFor(7), durationMs: 500 });
      await frame.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
      const afterY = await frame.evaluate(() => Math.round(window.scrollY));
      const { probeSummary } = await finish(ctx, this);
      return {
        status: "info",
        detail: `touch on ${hit.top?.tag}.${hit.top?.cls} (touch-action ${hit.top?.touchAction}): scrolled ${afterY - beforeY}px, cancel=${probeSummary.hasCancel} — expected page scroll, no drag started`,
      };
    },
  },
  {
    id: "b-two-finger-over-book",
    title: "two-finger scroll attempt starting on a book",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const items = await ctx.target.items(ctx.frame, ctx.geom);
      const b3 = items.find((i) => i.kind === "book" && i.id === "b3");
      const before = await ctx.target.readState(ctx.frame);
      await twoFingerScrollAttempt(ctx.input, { x: b3.view.cx, y: b3.view.cy }, { dy: 160 });
      await ctx.target.settle();
      const after = await ctx.target.readState(ctx.frame);
      const stuck = await ctx.frame.evaluate(() => ({
        ghosts: document.querySelectorAll(".drag-ghost").length,
        bodyDragging: document.body.classList.contains("is-dragging"),
        hintShown: getComputedStyle(document.querySelector("#dragHint")).display !== "none",
      }));
      const { probeSummary } = await finish(ctx, this);
      const changed = before.seq.join("|") !== after.seq.join("|");
      const stuckUi = stuck.ghosts > 0 || stuck.bodyDragging || stuck.hintShown;
      await snap(ctx.page, "b-two-finger");
      return {
        status: stuckUi ? "fail" : "info",
        detail: `two fingers over a book: seqChanged=${changed} cancels=${probeSummary.hasCancel} scrolled=${probeSummary.scrolled}(${probeSummary.scrollDelta}px) stuckUI=${JSON.stringify(stuck)}${stuckUi ? " — second pointerdown hijacks `drag` with no isPrimary guard, orphaning the first ghost" : ""}`,
      };
    },
  },
  {
    id: "b-promise-preview-matches-drop",
    title: "accepted drop equals the previewed scene (promise check)",
    profiles: ["phone", "desktop"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame } = ctx;
      const items = await target.items(frame, ctx.geom);
      const b2 = items.find((i) => i.kind === "book" && i.id === "b2");
      const b6 = items.find((i) => i.kind === "book" && i.id === "b6");
      const edge = Math.min(14, Math.max(5, b6.view.width * 0.3));
      const before = await target.readState(frame);
      let debugAtRelease = null;
      const devRef = {};
      await slowDrag(ctx.input, { x: b2.view.cx, y: b2.view.cy }, { x: b6.view.right - edge * 0.4, y: b6.view.cy }, {
        rng: rngFor(8), durationMs: 650,
        onBeforeUp: async () => {
          debugAtRelease = await target.dragDebug(frame);
          devRef.atRelease = (await target.readState(frame)).devText;
        },
      });
      await target.settle();
      const after = await target.readState(frame);
      const promise = inv.bPromiseCheck({
        devTextBeforeDrag: before.devText,
        devTextAtRelease: devRef.atRelease,
        devTextAfter: after.devText,
        refused: debugAtRelease?.refused === true,
      });
      await finish(ctx, this);
      return {
        status: promise.ok ? "pass" : "fail",
        detail: `${promise.detail} (plan=${debugAtRelease?.plan?.kind})`,
      };
    },
  },
  {
    id: "b-fling-and-pause",
    title: "fast fling + drag-with-pause + direction change behave like slow drag",
    profiles: ["phone"],
    async run(ctx) {
      const out = [];
      for (const [name, gesture, gopts] of [
        ["fling", fastFling, { durationMs: 110 }],
        ["pause", dragWithPause, { pauseAt: 0.5, pauseMs: 400, durationMs: 800 }],
        ["dirChange", dragChangeDirection, { durationMs: 850 }],
        ["longPress", longPressThenDrag, { holdMs: 700, durationMs: 550 }],
      ]) {
        await prepare(ctx);
        const items = await ctx.target.items(ctx.frame, ctx.geom);
        const b3 = items.find((i) => i.kind === "book" && i.id === "b3");
        const b1 = items.find((i) => i.kind === "book" && i.id === "b1");
        const edge = Math.min(14, Math.max(5, b1.view.width * 0.3));
        const to = { x: b1.view.left + edge * 0.4, y: b1.view.cy };
        const r = await bDrag(ctx, { x: b3.view.cx, y: b3.view.cy }, to, gesture, { rng: rngFor(9), ...gopts });
        const { probeSummary } = await finish(ctx, this);
        out.push({ gesture: name, outcome: r.cls.outcome, plan: r.debugAtRelease?.plan?.kind, cancel: probeSummary.hasCancel });
      }
      const ok = out.every((o) => o.outcome === "moved" && !o.cancel);
      return {
        status: ok ? "pass" : "fail",
        detail: out.map((o) => `${o.gesture}=${o.outcome}(${o.plan})`).join(" "),
        data: { out },
      };
    },
  },
  {
    id: "b-micro-press-no-op",
    title: "pressing an item without dragging must not move it (the candle bug)",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // A 3px wobble used to commit a new attachment offset (candle +84 -> +89)
      // because the harness only ever performed real drags.
      const { target, frame, geom } = ctx;
      const rows = [];
      let bad = 0;
      for (const pick of [
        { kind: "front", match: /candle/i, name: "candle (front obj)" },
        { kind: "book", match: /^b3$/, id: true, name: "book b3" },
        { kind: "object", match: /frame/i, name: "frame object" },
      ]) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const it = items.find((i) =>
          i.kind === pick.kind && (pick.id ? i.id === "b3" : pick.match.test(i.label)));
        if (!it) { rows.push({ item: pick.name, skipped: "not found" }); continue; }
        const before = await target.readState(frame);
        const beforeDev = before.devText;
        // Press and move only 3x4 screen px, then release.
        await slowDrag(ctx.input, { x: it.view.cx, y: it.view.cy },
          { x: it.view.cx + 3, y: it.view.cy - 4 }, { rng: rngFor(2), durationMs: 250 });
        await target.settle();
        const after = await target.readState(frame);
        const check = inv.microMoveClean(
          { seq: before.seq, dev: beforeDev, meter: before.meter },
          { seq: after.seq, dev: after.devText, meter: after.meter },
        );
        if (!check.clean) bad++;
        rows.push({
          item: pick.name,
          changed: !check.clean,
          detail: check.clean ? "unchanged" : "state changed without a drag",
        });
      }
      await snap(ctx.page, "b-micro-press");
      return {
        status: bad ? "fail" : "pass",
        detail: rows.map((r) => `${r.item}: ${r.detail ?? r.skipped}`).join(" · "),
        data: { rows },
      };
    },
  },
  {
    id: "b-reorder-does-not-shift-row",
    title: "moving one book must not slide the whole row, in either direction",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // Both ends of the run, because a one-directional check let the mirror
      // case through: moving the LAST book to the front slid all five others
      // right by 20px — the same complaint, just the other way.
      const { target, frame, geom } = ctx;
      const lefts = async () => frame.evaluate(() =>
        [...document.querySelectorAll("#shelf .book")].map((e) => [e.dataset.bookId, Math.round(e.getBoundingClientRect().left)]));
      const cases = [
        { name: "first book to the end", id: "b1", anchor: "b6", side: "right" },
        { name: "last book to the front", id: "b6", anchor: "b1", side: "left" },
      ];
      const rows = [];
      let bad = 0;
      const violations = [];
      let lastData = null;
      for (const c of cases) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const moved = items.find((i) => i.kind === "book" && i.id === c.id);
        const anchor = items.find((i) => i.kind === "book" && i.id === c.anchor);
        const to = c.side === "right"
          ? { x: anchor.view.right - 2, y: anchor.view.cy }
          : { x: anchor.view.left + 2, y: anchor.view.cy };
        const before = await lefts();
        await slowDrag(ctx.input, { x: moved.view.cx, y: moved.view.cy }, to,
          { rng: rngFor(c.side === "right" ? 21 : 51), durationMs: 700 });
        await target.settle();
        const after = await lefts();
        const f = await finish(ctx, this);
        violations.push(...f.violations);
        const shifts = inv.bReorderDisplacement(before, after, c.id);
        const draggedMoved = new Map(before).get(c.id) !== new Map(after).get(c.id);
        // In an ordered row a move shifts only the books between source and
        // target, or swaps one out. What it must never do is move EVERY
        // untouched book the same way at once — that is the shelf jumping
        // under the hand. One displaced book (a swap on a full shelf) is the
        // minimum honest movement, so it is allowed. A legible refusal that
        // leaves the whole scene untouched is also acceptable: it is the
        // other honest way to avoid a row slide on a shelf with no slack.
        const untouched = before.length - 1;
        const allMovedSameWay = shifts.length >= untouched && shifts.length > 0 &&
          (shifts.every((s) => s.dx < 0) || shifts.every((s) => s.dx > 0));
        const refusedCleanly = !draggedMoved && shifts.length === 0;
        const ok = (draggedMoved || refusedCleanly) && !allMovedSameWay;
        if (!ok) bad++;
        rows.push({
          drag: c.name, ok,
          from: new Map(before).get(c.id), to: new Map(after).get(c.id),
          shifted: shifts.length,
          refused: refusedCleanly,
          dir: allMovedSameWay ? (shifts.every((s) => s.dx < 0) ? "LEFT" : "RIGHT") : null,
          maxDx: shifts.length ? Math.max(...shifts.map((s) => Math.abs(s.dx))) : 0,
        });
        lastData = { before, after, shifts, allMovedSameWay };
      }
      await snap(ctx.page, "b-reorder-shift");
      const ok = bad === 0 && violations.length === 0;
      return {
        status: ok ? "pass" : "fail",
        detail: rows.map((r) => r.ok
          ? (r.refused
            ? `${r.drag}: refused cleanly, scene untouched (no slack to hold the row)`
            : `${r.drag}: ${r.from}->${r.to}, ${r.shifted} shifted (row held still)`)
          : `${r.drag}: ROW SLIDE ${r.dir} — ${r.shifted} untouched books moved up to ${r.maxDx}px (${r.from}->${r.to})`).join(" · "),
        data: { rows, ...lastData, violations },
      };
    },
  },
  {
    id: "b-stack-band-reorder",
    title: "dragging a band within its own stack reorders it (B)",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // Same corrections as the C version: the state array is BOTTOM-first
      // (index 0 lowest, last entry the top book — the cover is drawn from
      // books[length-1]), and the old predicate o[0] === o[length-1] could
      // never hold after a real reorder. B also needs an off-centre grab
      // because the front toy car covers the top band's centre.
      const { target, frame, geom } = ctx;
      const order = async () => {
        const s = await target.readState(frame);
        const entry = s.seq.find((x) => x.startsWith("stack"));
        const m = entry && entry.match(/\[(.*)\]/);
        return m ? m[1].split(">") : [];
      };
      const rows = [];
      let bad = 0;
      for (const c of [
        { name: "bottom -> top", movingIdx: 0, expect: (o, id) => o[o.length - 1] === id },
        { name: "top -> bottom", movingIdx: -1, expect: (o, id) => o[0] === id },
      ]) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const bands = items.filter((i) => i.kind === "band");
        const before = await order();
        if (bands.length < 2 || before.length < 2) { rows.push({ drag: c.name, skipped: true }); continue; }
        const movingId = c.movingIdx === 0 ? before[0] : before[before.length - 1];
        const a = bands.find((x) => x.id === movingId);
        if (!a) { rows.push({ drag: c.name, skipped: true }); continue; }
        const tops = bands.map((b) => b.view.top);
        const bots = bands.map((b) => b.view.bottom);
        const to = c.movingIdx === 0
          ? { x: a.view.cx, y: Math.min(...tops) + 2 }
          : { x: a.view.cx, y: Math.max(...bots) - 2 };
        let grab = { x: a.view.cx, y: a.view.cy };
        for (const frac of [0.5, 0.25, 0.75, 0.12, 0.88]) {
          const cand = { x: a.view.left + a.view.width * frac, y: a.view.cy };
          const hit = await frame.evaluate(([x, y]) => {
            const e = document.elementFromPoint(x, y);
            const band = e && e.closest && e.closest(".band");
            return band ? band.dataset.bookId || null : null;
          }, [cand.x, cand.y]);
          if (hit === movingId) { grab = cand; break; }
        }
        await slowDrag(ctx.input, grab, to,
          { rng: rngFor(c.movingIdx === 0 ? 211 : 212), durationMs: 800 });
        await target.settle();
        const after = await order();
        const reordered = JSON.stringify(before) !== JSON.stringify(after);
        const landed = c.expect(after, movingId);
        const ok = reordered && landed && after.length === before.length;
        if (!ok) bad++;
        rows.push({ drag: c.name, moving: movingId, before, after, reordered, landed, ok });
      }
      await snap(ctx.page, "b-band-reorder");
      return {
        status: bad ? "fail" : "pass",
        detail: rows.map((r) => r.skipped ? `${r.drag}: skipped`
          : `${r.drag} (${r.moving}): ${r.before.join(">")} -> ${r.after.join(">")}${r.ok ? "" : " (WRONG ORDER)"}`).join(" · "),
        data: { rows },
      };
    },
  },
];

async function cDrag(ctx, fromPt, toPt, gesture = slowDrag, gopts = {}) {
  const { target, frame } = ctx;
  const before = await target.readState(frame);
  let debugAtRelease = null;
  await gesture(ctx.input, fromPt, toPt, {
    rng: gopts.rng ?? Math.random,
    ...gopts,
    onBeforeUp: async () => { debugAtRelease = await target.dragDebug(frame); },
  });
  await target.settle();
  const after = await target.readState(frame);
  return { before, after, debugAtRelease };
}

const C_SCENARIOS = [
  ...SHARED_SCENARIOS,
  {
    id: "c-touch-survival-horizontal",
    title: "touch drag survives; horizontal board move into a real gap is accepted",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const b1 = items.find((i) => i.kind === "book" && i.id === "b1");
      // move b1 (w34, x58) ~10 scene px LEFT at constant height — the only
      // board slack in the default scene is between the plant and b1; this
      // must be accepted without a depth change.
      const to = { x: b1.view.cx - 10 * geom.scale, y: b1.view.cy };
      const r = await cDrag(ctx, { x: b1.view.cx, y: b1.view.cy }, to, slowDrag, { rng: rngFor(11), durationMs: 600 });
      const cls = inv.cClassify(r.before, r.after, { id: "b1", kind: "book", intendedDepthChange: false },
        { toast: r.after.toastShown ? r.after.toast : "", last: r.after.last });
      const { probeSummary, violations } = await finish(ctx, this);
      const ok = !probeSummary.hasCancel && violations.length === 0 && cls.outcome !== "noop";
      return {
        status: ok ? "pass" : "fail",
        detail: `outcome=${cls.outcome} cancels=${probeSummary.hasCancel} hud="${r.debugAtRelease?.hud}" last="${r.after.last}"`,
        data: { violations, diff: cls.diff, notes: cls.notes },
      };
    },
  },
  {
    id: "c-refusal-grid",
    title: "what fraction of horizontal book drops refuse on the default board",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      const { target, frame } = ctx;
      const rows = [];
      let refused = 0, moved = 0, stacked = 0, other = 0;
      const N = 17;
      for (let i = 0; i < N; i++) {
        await prepare(ctx);
        const g = ctx.geom;
        const items = await target.items(frame, g);
        const b3 = items.find((x) => x.kind === "book" && x.id === "b3");
        const sceneX = 8 + (544 * i) / (N - 1);
        const to = sceneToView(g, { x: sceneX, y: 170 });
        const r = await cDrag(ctx, { x: b3.view.cx, y: b3.view.cy }, to, slowDrag, { rng: rngFor(200 + i), durationMs: 480 });
        const cls = inv.cClassify(r.before, r.after, { id: "b3", kind: "book", intendedDepthChange: false },
          { toast: r.after.toastShown ? r.after.toast : "", last: r.after.last });
        if (cls.outcome === "refused") refused++;
        else if (cls.diff.added.some((a) => a.t === "stack") || cls.diff.removed.some((x) => x.t === "book")) stacked++;
        else if (cls.outcome === "moved") moved++;
        else other++;
        rows.push({ i, sceneX: Math.round(sceneX), outcome: cls.outcome, othersMoved: cls.diff.changed.filter((c) => c.id !== "b3").length, hud: r.debugAtRelease?.hud, last: r.after.last.slice(0, 60) });
      }
      const { violations } = await finish(ctx, this);
      const total = refused + moved + stacked + other;
      await snap(ctx.page, `c-refusal-grid-${ctx.profileName}`);
      return {
        status: "info",
        detail: `horizontal board drops of b3: refused ${refused}/${total} (${((refused / total) * 100).toFixed(0)}%), stacked-onto ${stacked}, moved ${moved}, other ${other}`,
        data: { rows, violations },
      };
    },
  },
  {
    id: "c-depth-envelope",
    title: "which finger paths flip depth (front/board/back) unintentionally",
    profiles: ["phone"],
    evidence: true,
    async run(ctx) {
      const { target, frame } = ctx;
      // screen-px vectors; scale≈0.61 → depth threshold t=40 scene ≈ 25 screen px
      const vectors = [
        [40, -60], [40, -40], [40, -25], [40, -12], [40, 12], [40, 25], [40, 40], [40, 60],
        [100, -40], [100, -25], [100, 25], [100, 40],
        [160, -30], [160, 30],
        [20, -35], [20, 35],
      ];
      const rows = [];
      let flips = 0;
      for (const [dx, dy] of vectors) {
        await prepare(ctx);
        const g = ctx.geom;
        const items = await target.items(frame, g);
        const b2 = items.find((x) => x.kind === "book" && x.id === "b2");
        const from = { x: b2.view.cx, y: b2.view.cy };
        const r = await cDrag(ctx, from, { x: from.x + dx, y: from.y + dy }, slowDrag,
          { rng: rngFor(300 + dx + dy), durationMs: 520, wobbleAmp: 1.5 });
        const b = r.before.state.books.find((x) => x.id === "b2");
        const a = r.after.state.books.find((x) => x.id === "b2");
        const depthAfter = a?.depth ?? (r.after.state.stacks.flatMap((s) => s.books).find((x) => x.id === "b2") ? "stacked" : "gone");
        const flipped = depthAfter !== b.depth && depthAfter !== "stacked" && depthAfter !== "gone";
        if (flipped) flips++;
        rows.push({ dx, dy, depthBefore: b.depth, depthAfter, outcome: r.after.last.slice(0, 52), flipped });
      }
      await snap(ctx.page, "c-depth-envelope");
      await finish(ctx, this);
      return {
        status: "info",
        detail: `${flips}/${vectors.length} drags changed the depth plane; flips happen for near-vertical moves once |dy| ≥ ~25 screen px (40 scene px) — see rows`,
        data: { rows },
      };
    },
  },
  {
    id: "c-short-flick-changes-depth",
    title: "short drag with release flick (dy≈35px) silently changes depth",
    profiles: ["phone"],
    evidence: true,
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const b5 = items.find((i) => i.kind === "book" && i.id === "b5");
      const from = { x: b5.view.cx, y: b5.view.cy };
      // realistic: tiny horizontal intent, upward curl at release
      const r = await cDrag(ctx, from, { x: from.x + 14, y: from.y - 38 }, slowDrag,
        { rng: rngFor(12), durationMs: 420, wobbleAmp: 2.5 });
      const b = r.before.state.books.find((x) => x.id === "b5");
      const a = r.after.state.books.find((x) => x.id === "b5");
      const changed = a && b && a.depth !== b.depth;
      await snap(ctx.page, "c-flick-depth");
      await finish(ctx, this);
      return {
        status: changed ? "fail" : "info",
        detail: changed
          ? `CONFIRMED: 14px right / 38px up flick moved the book ${b.depth} → ${a.depth} — it now renders ${a.depth === "back" ? "BEHIND the row, dimmed" : "IN FRONT of the row"} ("objects moved behind other objects")`
          : `depth stayed ${b?.depth} (last: "${r.after.last}")`,
        data: { before: b, after: a },
      };
    },
  },
  {
    id: "c-object-drag-repacks-board",
    title: "dragging a board object teleports every other board item (packing)",
    profiles: ["phone"],
    evidence: true,
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const plant = items.find((i) => i.kind === "object" && i.label.includes("plant"));
      const st0 = await target.readState(frame);
      const from = { x: plant.view.cx, y: plant.view.bottom - 10 };
      const to = sceneToView(geom, { x: 250, y: 240 });
      const r = await cDrag(ctx, from, to, slowDrag, { rng: rngFor(13), durationMs: 700 });
      const cls = inv.cClassify(r.before, r.after, { id: plant.id, kind: "object", intendedDepthChange: false },
        { toast: r.after.toastShown ? r.after.toast : "", last: r.after.last });
      const beforeXs = Object.fromEntries([...inv.cLocMap(st0)].map(([id, l]) => [id, l.x]));
      const movedOthers = cls.diff.changed.filter((c) => c.id !== plant.id);
      await snap(ctx.page, "c-repack-teleport");
      const { violations } = await finish(ctx, this);
      return {
        status: movedOthers.length ? "fail" : "info",
        detail: movedOthers.length
          ? `CONFIRMED: one plant drag relocated ${movedOthers.length} untouched items (${movedOthers.map((m) => `${m.id}:${m.x?.[0]}→${m.x?.[1]}`).join(", ")}) — packDepth destroys every gap on the plane`
          : `no collateral movement (outcome=${cls.outcome}, last="${r.after.last}")`,
        data: { beforeXs, violations, diff: cls.diff },
      };
    },
  },
  {
    id: "c-drop-on-existing-stack-works",
    title: "dropping a book on the existing stack is accepted (the one stacking path that fits)",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const b2 = items.find((i) => i.kind === "book" && i.id === "b2");
      const band = items.find((i) => i.kind === "band" && i.id === "b9");
      const r = await cDrag(ctx, { x: b2.view.cx, y: b2.view.cy }, { x: band.view.cx, y: band.view.cy }, slowDrag,
        { rng: rngFor(14), durationMs: 650 });
      const stacked = r.after.state.stacks.some((s) => s.books.some((b) => b.id === "b2"));
      const { violations } = await finish(ctx, this);
      return {
        status: stacked && violations.length === 0 ? "pass" : "fail",
        detail: `book on existing stack: stacked=${stacked} last="${r.after.last}" violations=${violations.length}`,
      };
    },
  },
  {
    id: "c-band-out-reachability",
    title: "dragging a band out of the stack works on touch",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const band = items.find((i) => i.kind === "band" && i.id === "b9");
      const to = sceneToView(geom, { x: 150, y: 60 }); // up-left, into the back plane? aim board gap above books
      const r = await cDrag(ctx, { x: band.view.cx, y: band.view.cy }, to, slowDrag, { rng: rngFor(15), durationMs: 700 });
      const out = r.after.state.books.find((b) => b.id === "b9");
      const srcStackId = r.before.state.stacks[0]?.id;
      const cls = inv.cClassify(r.before, r.after, { id: "b9", kind: "band", srcStackId, intendedDepthChange: false },
        { toast: r.after.toastShown ? r.after.toast : "", last: r.after.last });
      await finish(ctx, this);
      return {
        status: out ? "pass" : "fail",
        detail: `band b9 unstacked=${!!out} at x=${out?.x} depth=${out?.depth}; others moved: ${cls.diff.changed.filter((c) => c.id !== "b9").length}; last="${r.after.last.slice(0, 60)}"`,
        data: { diff: cls.diff },
      };
    },
  },
  {
    id: "c-stack-move-reachability",
    title: "stack drag handles on phone: cover strip + grip sizes; board move outcome",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const items = await ctx.target.items(ctx.frame, ctx.geom);
      const cover = items.find((i) => i.kind === "stack-cover");
      const grip = items.find((i) => i.kind === "stack-grip");
      // try an actual cover drag leftward on the board plane
      const before = await ctx.target.readState(ctx.frame);
      const to = { x: cover.view.cx - 40 * ctx.geom.scale, y: cover.view.cy };
      await slowDrag(ctx.input, { x: cover.view.cx, y: cover.view.cy }, to, { rng: rngFor(16), durationMs: 600 });
      await ctx.target.settle();
      const after = await ctx.target.readState(ctx.frame);
      const s0 = before.state.stacks[0], s1 = after.state.stacks.find((s) => s.id === s0.id);
      const moved = s1 && Math.abs(s1.x - s0.x) > 2;
      await finish(ctx, this);
      const tooSmall = cover.view.height < 12 || grip.view.width < 12;
      return {
        status: tooSmall ? "fail" : "info",
        detail: `handles on screen: cover ${Math.round(cover.view.width)}×${Math.round(cover.view.height)}px, grip ${Math.round(grip.view.width)}×${Math.round(grip.view.height)}px (min touch target ≈ 24–44px); leftward board drag: ${moved ? `moved x ${s0.x}→${s1.x}` : `REFUSED ("${after.last.slice(0, 50)}") — the stack drop path uses placeX only and never packs, so a 220px stack can never move on the full default board`}`,
      };
    },
  },
  {
    id: "c-cancel-is-safe",
    title: "pointercancel mid-drag leaves the scene untouched (contrast with B)",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const b4 = items.find((i) => i.kind === "book" && i.id === "b4");
      const before = await target.readState(frame);
      await dragThenForceCancel(ctx.input, { x: b4.view.cx, y: b4.view.cy },
        { x: b4.view.cx + 50 * geom.scale, y: b4.view.cy }, { rng: rngFor(17), cancelAt: 0.7 });
      await target.settle();
      const after = await target.readState(frame);
      const unchanged = JSON.stringify(inv.cLocMap(before)) === JSON.stringify(inv.cLocMap(after));
      await finish(ctx, this);
      return {
        status: unchanged ? "pass" : "fail",
        detail: `cancel → scene unchanged=${unchanged} (C finishes the drag without committing; B commits)`,
      };
    },
  },
  {
    id: "c-two-finger-over-book",
    title: "two-finger scroll over the shelf cannot scroll the page at all",
    profiles: ["phone"],
    async run(ctx) {
      await prepare(ctx);
      const items = await ctx.target.items(ctx.frame, ctx.geom);
      const b3 = items.find((i) => i.kind === "book" && i.id === "b3");
      const beforeY = await ctx.frame.evaluate(() => Math.round(window.scrollY));
      await twoFingerScrollAttempt(ctx.input, { x: b3.view.cx, y: b3.view.cy }, { dy: 160 });
      await ctx.page.waitForTimeout(200);
      const afterY = await ctx.frame.evaluate(() => Math.round(window.scrollY));
      const stuck = await ctx.frame.evaluate(() => ({
        ghosts: document.querySelectorAll(".drag-ghost").length,
        bodyDragging: document.body.classList.contains("is-dragging"),
        hudShown: document.querySelector("#dragHud")?.classList.contains("show") ?? false,
      }));
      const { probeSummary } = await finish(ctx, this);
      const stuckUi = stuck.ghosts > 0 || stuck.bodyDragging || stuck.hudShown;
      await snap(ctx.page, "c-two-finger");
      return {
        status: stuckUi ? "fail" : "info",
        detail: `two-finger scroll from a book: page moved ${afterY - beforeY}px (a drag that starts on a book owns the gesture: items are touch-action:none; the shelf background is pan-y) cancels=${probeSummary.hasCancel} stuckUI=${JSON.stringify(stuck)}${stuckUi ? " — a second pointerdown hijacked `drag`, orphaning the first ghost" : ""}`,
      };
    },
  },
  {
    id: "c-promise-hud-matches-landing",
    title: "accepted moves land where the HUD promised (x · DEPTH)",
    profiles: ["phone", "desktop"],
    async run(ctx) {
      await prepare(ctx);
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const b1 = items.find((i) => i.kind === "book" && i.id === "b1");
      const from = { x: b1.view.cx, y: b1.view.cy };
      const to = { x: from.x + 8 * geom.scale, y: from.y + 45 * geom.scale }; // downward → front plane, has room
      const r = await cDrag(ctx, from, to, slowDrag, { rng: rngFor(18), durationMs: 650 });
      const beforeLoc = inv.cLocMap(r.before).get("b1");
      const afterLoc = inv.cLocMap(r.after).get("b1");
      const diff = inv.cDiff(r.before, r.after);
      const promise = inv.cPromiseCheck({ hudAtRelease: r.debugAtRelease, afterLoc, beforeLoc, diff });
      await finish(ctx, this);
      return {
        status: promise.ok ? "pass" : "fail",
        detail: `${promise.detail} (hud="${r.debugAtRelease?.hud}")`,
      };
    },
  },
  {
    id: "c-gesture-variety",
    title: "fling / pause / direction-change / long-press on a book",
    profiles: ["phone"],
    async run(ctx) {
      const out = [];
      for (const [name, gesture, gopts] of [
        ["fling", fastFling, { durationMs: 120 }],
        ["pause", dragWithPause, { pauseMs: 400 }],
        ["dirChange", dragChangeDirection, {}],
        ["longPress", longPressThenDrag, { holdMs: 700 }],
      ]) {
        await prepare(ctx);
        const { geom } = ctx;
        const items = await ctx.target.items(ctx.frame, geom);
        const b6 = items.find((i) => i.kind === "book" && i.id === "b6");
        const from = { x: b6.view.cx, y: b6.view.cy };
        const r = await cDrag(ctx, from, { x: from.x - 30 * geom.scale, y: from.y + 40 * geom.scale }, gesture,
          { rng: rngFor(19), ...gopts });
        const cls = inv.cClassify(r.before, r.after, { id: "b6", kind: "book", intendedDepthChange: true },
          { toast: r.after.toastShown ? r.after.toast : "", last: r.after.last });
        out.push({ gesture: name, outcome: cls.outcome, depthFlip: !!cls.depthFlipped, last: r.after.last.slice(0, 40) });
      }
      await finish(ctx, this);
      return {
        status: "info",
        detail: out.map((o) => `${o.gesture}=${o.outcome}${o.depthFlip ? "(depth-flip)" : ""}`).join(" "),
        data: { out },
      };
    },
  },
  {
    id: "c-stack-band-reorder",
    title: "dragging a band within its own stack reorders it (bottom -> top, top -> bottom)",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // "I can't reorganize the stack." Releasing a band on its own stack used
      // to mean "return it unchanged", so the order could never change.
      //
      // The state array is BOTTOM-FIRST: index 0 is the lowest band and the
      // last entry is the top book (stackHTML draws the cover from
      // books[length-1], and .stack-inner is column-reverse). An earlier
      // version of this check assumed the opposite and asserted
      // o[0] === o[o.length-1] — first equals last, which is impossible after
      // any real reorder — so it failed a working feature. Verified against
      // live geometry: index 0 has the largest y.
      const { target, frame, geom } = ctx;
      const order = async () => {
        const s = await target.readState(frame);
        const st = s.state?.stacks?.[0];
        return st ? st.books.map((b) => b.id) : [];
      };
      const rows = [];
      let bad = 0;
      const cases = [
        // Drag the bottom band to the top of the pile: it must end LAST.
        { name: "bottom -> top", movingIdx: 0, expect: (o, id) => o[o.length - 1] === id },
        // Drag the top band to the bottom: it must end FIRST.
        { name: "top -> bottom", movingIdx: -1, expect: (o, id) => o[0] === id },
      ];
      for (const c of cases) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const bands = items.filter((i) => i.kind === "band");
        if (bands.length < 2) { rows.push({ drag: c.name, skipped: "stack has <2 bands" }); continue; }
        const before = await order();
        const movingId = c.movingIdx === 0 ? before[0] : before[before.length - 1];
        const a = bands.find((b) => b.id === movingId);
        if (!a) { rows.push({ drag: c.name, skipped: "moving band not found" }); continue; }
        // Aim at the far end of the pile, in SCREEN space from the live rects.
        const tops = bands.map((b) => b.view.top);
        const bots = bands.map((b) => b.view.bottom);
        const to = c.movingIdx === 0
          ? { x: a.view.cx, y: Math.min(...tops) + 2 }      // above the topmost band
          : { x: a.view.cx, y: Math.max(...bots) - 2 };     // below the lowest band
        // Grab at a point that is not covered by an object in front (B's toy
        // car sits over the top band's centre). Step across the band until
        // elementFromPoint resolves to this band.
        let grab = { x: a.view.cx, y: a.view.cy };
        for (const frac of [0.5, 0.25, 0.75, 0.12, 0.88]) {
          const cand = { x: a.view.left + a.view.width * frac, y: a.view.cy };
          const hit = await frame.evaluate(([x, y]) => {
            const e = document.elementFromPoint(x, y);
            const band = e && e.closest && e.closest(".band");
            return band ? band.dataset.bookId || null : null;
          }, [cand.x, cand.y]);
          if (hit === movingId) { grab = cand; break; }
        }
        await slowDrag(ctx.input, grab, to,
          { rng: rngFor(c.movingIdx === 0 ? 201 : 202), durationMs: 800 });
        await target.settle();
        const after = await order();
        const reordered = JSON.stringify(before) !== JSON.stringify(after);
        const landed = c.expect(after, movingId);
        const ok = reordered && landed && after.length === before.length;
        if (!ok) bad++;
        rows.push({ drag: c.name, moving: movingId, before, after, reordered, landed, ok });
      }
      await snap(ctx.page, "c-band-reorder");
      const failing = rows.filter((r) => r.ok === false);
      return {
        status: failing.length ? "fail" : "pass",
        detail: rows.map((r) => r.skipped ? `${r.drag}: skipped (${r.skipped})`
          : `${r.drag} (${r.moving}): ${r.before.join(">")} -> ${r.after.join(">")}${r.ok ? "" : " (WRONG ORDER)"}`).join(" · "),
        data: { rows },
      };
    },
  },
  {
    id: "c-stack-ghost-is-faithful",
    title: "the drag ghost is a true copy of the stack (the chopped top book bug)",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // The ghost only exists mid-drag. Geometry invariants ran after the drop
      // and screenshots captured the final scene, so a clone rendering its
      // bands at scene size (220px) inside a 134px ghost was invisible to the
      // harness — and to the eye of anyone not watching the drag.
      const { target, frame, geom } = ctx;
      const items = await target.items(frame, geom);
      const cover = items.find((i) => i.kind === "stack-cover");
      let ghost = null;
      await slowDrag(ctx.input, { x: cover.view.cx, y: cover.view.top + 4 },
        { x: cover.view.cx - 60 * geom.scale, y: cover.view.top + 4 },
        {
          rng: rngFor(11), durationMs: 600,
          onBeforeUp: async () => {
            await snap(ctx.page, "c-stack-ghost");
            ghost = await frame.evaluate(() => {
              const read = (root) => {
                const r = root.getBoundingClientRect();
                return [...root.querySelectorAll(".band, .cover")].map((b) => {
                  const br = b.getBoundingClientRect();
                  return {
                    cls: b.className.split(" ").pop(),
                    rectW: Math.round(br.width), rectH: Math.round(br.height),
                    offTop: Math.round(br.top - r.top),
                  };
                });
              };
              const stack = document.querySelector("#stage .item.stack");
              const g = document.querySelector(".drag-ghost");
              return {
                src: stack ? read(stack) : null,
                clone: g?.firstElementChild ? read(g.firstElementChild) : null,
              };
            });
          },
        });
      await target.settle();
      const { violations } = await finish(ctx, this);
      const check = inv.ghostMatchesSource(ghost?.src, ghost?.clone);
      const ok = !!ghost?.clone && check.ok && violations.length === 0;
      return {
        status: ok ? "pass" : "fail",
        detail: !ghost?.clone ? "no ghost found mid-drag"
          : check.ok ? `ghost matches source (${ghost.clone.length} parts, no band collapse)`
            : `ghost differs from source: ${check.issues.slice(0, 4).join("; ")}`,
        data: { ghost, issues: check.issues, violations },
      };
    },
  },
  {
    id: "c-sideways-never-hides",
    title: "a plain sideways drag never sends an item behind the row",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // "How to put stuff behind, it doesn't work well": the left strip flipped
      // books to 'back' on an ordinary leftward drag, so items vanished behind
      // the row. A drag with no deliberate depth gesture must keep the depth.
      const { target, frame, geom } = ctx;
      const rows = [];
      let bad = 0;
      for (const [name, to] of [
        ["left into the old strip", { sx: 20, sy: 36 }],
        ["far left, slight rise", { sx: 8, sy: 30 }],
        ["rightwards", { sx: 200, sy: 30 }],
      ]) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const b3 = items.find((i) => i.kind === "book" && i.id === "b3");
        const before = await target.readState(frame);
        const beforeDepth = before.state?.books?.find((b) => b.id === "b3")?.depth;
        await slowDrag(ctx.input, { x: b3.view.cx, y: b3.view.cy },
          { x: geom.view.left + to.sx * geom.scale, y: geom.view.top + to.sy * geom.scale },
          { rng: rngFor(31), durationMs: 800 });
        await target.settle();
        const after = await target.readState(frame);
        const afterDepth = after.state?.books?.find((b) => b.id === "b3")?.depth;
        const flipped = afterDepth && afterDepth !== beforeDepth;
        if (flipped) bad++;
        rows.push({ drag: name, before: beforeDepth, after: afterDepth, hudLast: after.last });
      }
      await finish(ctx, this);
      return {
        status: bad ? "fail" : "pass",
        detail: rows.map((r) => `${r.drag}: ${r.before}->${r.after}`).join(" · "),
        data: { rows },
      };
    },
  },
  {
    id: "c-depth-bar-reachable",
    title: "the depth bar can be reached and each lane commits its own layer",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // "How to put stuff behind, it doesn't work well." The old tests aimed at
      // where the bar WOULD be, measured before the drag opened it, and never
      // confirmed that moving to a lane actually commits that lane. A person
      // opens the bar by dragging and then reaches for a lane live.
      const { target, frame, geom } = ctx;
      const rows = [];
      let bad = 0;
      for (const zone of ["back", "board", "front"]) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const b3 = items.find((i) => i.kind === "book" && i.id === "b3");
        const from = { x: b3.view.cx, y: b3.view.cy };
        let hud = null;
        const { to } = await dragThenTarget(ctx.input, from, async () => {
          // Read the LIVE lane rect, after the drag opened the bar.
          return frame.evaluate((z) => {
            const l = document.querySelector(`#depthGuide [data-zone="${z}"]`);
            if (!l) return null;
            const r = l.getBoundingClientRect();
            if (!r.width || !r.height) return null;
            return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
          }, zone);
        }, {
          rng: rngFor(41), durationMs: 650,
          onBeforeUp: async () => {
            hud = await frame.evaluate(() => document.querySelector("#dragHud")?.textContent?.trim());
          },
        });
        await target.settle();
        const after = await target.readState(frame);
        const book = after.state?.books?.find((b) => b.id === "b3");
        const ok = book?.depth === zone;
        if (!ok) bad++;
        rows.push({ zone, lane: { x: Math.round(to.x), y: Math.round(to.y) }, hud, depth: book?.depth });
      }
      await snap(ctx.page, "c-depth-bar");
      return {
        status: bad ? "fail" : "pass",
        detail: rows.map((r) => `${r.zone}: ${r.hud} -> ${r.depth}`).join(" · "),
        data: { rows },
      };
    },
  },
  {
    id: "c-objects-read-at-scale",
    title: "shelf objects are drawn at a believable size, not letterboxed into a tiny box",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // The skull shipped at 44x40 scene px next to a 220px standing book — a
      // fifth of a book's height — and its SVG (viewBox 46x40,
      // preserveAspectRatio) was letterboxed inside even that. Nothing checked
      // proportion: the invariants only asked whether the box was inside the
      // shelf and non-overlapping, both true for a trinket.
      const { target, frame, geom } = ctx;
      const before = await target.readState(frame);
      const scale = geom.scale;
      const m = await frame.evaluate(() => {
        const rect = (el) => { const r = el.getBoundingClientRect(); return { w: r.width, h: r.height }; };
        const objEl = (sel) => document.querySelector(sel);
        const out = {};
        const skull = objEl(".obj-skull");
        if (skull) {
          const svg = skull.querySelector("svg");
          const ir = rect(skull);
          const sr = svg ? rect(svg) : null;
          out.skull = {
            itemW: ir.w, itemH: ir.h,
            svgW: sr?.w ?? null, svgH: sr?.h ?? null,
            inlineW: skull.style.width, inlineH: skull.style.height,
          };
        }
        // A standing book in the same scene gives the reference height.
        const book = objEl("#stage .item.book");
        if (book) out.bookH = rect(book).h;
        const stack = objEl("#stage .item.stack");
        if (stack) out.stackH = rect(stack).h;
        return out;
      });
      const bookH = m.bookH ?? 0;
      const skullH = m.skull?.itemH ?? 0;
      // Reference: the real object is nearly as tall as a standing paperback.
      const ratio = bookH ? skullH / bookH : null;
      const issues = [];
      if (m.skull) {
        if (ratio != null && ratio < 0.55) {
          issues.push(`skull is ${(ratio * 100).toFixed(0)}% of a standing book (${Math.round(skullH / scale)}x${Math.round(m.skull.itemW / scale)} scene px vs book ${Math.round(bookH / scale)}px) — reads as a trinket`);
        }
        // The art must fill its declared box, not letterbox inside it.
        if (m.skull.svgW != null) {
          const fill = m.skull.svgW / m.skull.itemW;
          if (fill < 0.92) issues.push(`skull art fills only ${(fill * 100).toFixed(0)}% of its box width (letterboxed)`);
        }
        if (m.skull.inlineW && m.skull.inlineH) {
          const declaredRatio = parseFloat(m.skull.inlineW) / parseFloat(m.skull.inlineH);
          const drawnRatio = m.skull.itemW / m.skull.itemH;
          if (Math.abs(declaredRatio - drawnRatio) > 0.15) {
            issues.push(`declared ${m.skull.inlineW}x${m.skull.inlineH} but drawn ${m.skull.itemW.toFixed(0)}x${m.skull.itemH.toFixed(0)}`);
          }
        }
      }
      await snap(ctx.page, "c-objects-scale");
      return {
        status: issues.length ? "fail" : (m.skull ? "pass" : "info"),
        detail: !m.skull ? "no skull in the scene"
          : issues.length ? issues.join("; ")
            : `skull ${Math.round(skullH / scale)} scene px tall = ${(ratio * 100).toFixed(0)}% of a standing book, art fills its box`,
        data: { measured: m, ratio, issues, scale, groups: before.groups?.length ?? null },
      };
    },
  },
  {
    id: "c-solid-never-inside-a-stack",
    title: "a standing book cannot be placed inside a stack's footprint, on any layer",
    profiles: ["phone", "desktop"],
    evidence: true,
    async run(ctx) {
      // "It allows me to put books in front of other books that are stacked."
      // Releasing a book on the FRONT lane put it at x=456 — inside the stack
      // at [260,480] — so it rendered as a book standing through the stack.
      // Depth labels are decoration: every book and stack still stands on the
      // board, so their footprints may never intersect, whatever the layer.
      const { target, frame, geom } = ctx;
      const overlapsAnywhere = () => frame.evaluate(() => {
        const s = window.__freeShelf.state;
        const solids = [
          ...s.books.map((b) => ({ ...b, t: "book" })),
          ...s.stacks.map((x) => ({ ...x, t: "stack" })),
        ];
        const out = [];
        for (let i = 0; i < solids.length; i++) {
          for (let j = i + 1; j < solids.length; j++) {
            const A = solids[i], B = solids[j];
            if (A.x < B.x + B.w && A.x + A.w > B.x) {
              out.push(`${A.t}:${A.id} [${A.x},${A.x + A.w}] ${A.depth} overlaps ${B.t}:${B.id} [${B.x},${B.x + B.w}] ${B.depth}`);
            }
          }
        }
        return out;
      });
      const rows = [];
      let bad = 0;
      // Drop a book on each depth lane and check the resulting scene.
      for (const zone of ["front", "back", "board"]) {
        await prepare(ctx);
        const items = await target.items(frame, geom);
        const b3 = items.find((i) => i.kind === "book" && i.id === "b3");
        let hud = null;
        await dragThenTarget(ctx.input, { x: b3.view.cx, y: b3.view.cy }, async () =>
          frame.evaluate((z) => {
            const l = document.querySelector(`#depthGuide [data-zone="${z}"]`);
            if (!l) return null;
            const r = l.getBoundingClientRect();
            return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
          }, zone), {
          rng: rngFor(zone === "front" ? 112 : zone === "back" ? 113 : 114), durationMs: 650,
          onBeforeUp: async () => { hud = await frame.evaluate(() => document.querySelector("#dragHud")?.textContent?.trim()); },
        });
        await target.settle();
        const after = await target.readState(frame);
        const overlap = (await overlapsAnywhere());
        rows.push({ zone, hud, last: after.last, overlaps: overlap, ok: overlap.length === 0 });
      }
      await snap(ctx.page, "c-solid-overlap");
      const failures = rows.filter((r) => r.overlaps.length);
      return {
        status: failures.length ? "fail" : "pass",
        detail: failures.length
          ? failures.map((f) => `${f.zone}: ${f.overlaps.join(" | ")}`).join(" · ")
          : rows.map((r) => `${r.zone}: no overlap`).join(" · "),
        data: { rows },
      };
    },
  },
];

/* ------------------------------------------------------------ host modes */

const HOSTED_SCENARIOS = {
  b: [
    {
      id: "b-hosted-iframe-reorder",
      title: "touch reorder inside the index.html iframe host",
      profiles: ["phone"],
      async run(ctx) {
        await prepare(ctx);
        const items = await ctx.target.items(ctx.frame, ctx.geom);
        const b2 = items.find((i) => i.kind === "book" && i.id === "b2");
        const b5 = items.find((i) => i.kind === "book" && i.id === "b5");
        const edge = Math.min(14, Math.max(5, b5.view.width * 0.3));
        const r = await bDrag(ctx, { x: b2.view.cx, y: b2.view.cy }, { x: b5.view.left + edge * 0.4, y: b5.view.cy }, slowDrag, { rng: rngFor(21), durationMs: 650 });
        const { probeSummary, violations } = await finish(ctx, this);
        const ok = r.cls.outcome === "moved" && !probeSummary.hasCancel && violations.length === 0;
        return {
          status: ok ? "pass" : "fail",
          detail: `hosted iframe touch reorder: outcome=${r.cls.outcome} cancels=${probeSummary.hasCancel} scrolled=${probeSummary.scrolled} violations=${violations.length}`,
        };
      },
    },
  ],
  c: [
    {
      id: "c-hosted-iframe-drag",
      title: "touch drag inside the index.html iframe host",
      profiles: ["phone"],
      async run(ctx) {
        await prepare(ctx);
        const { geom } = ctx;
        const items = await ctx.target.items(ctx.frame, geom);
        const b1 = items.find((i) => i.kind === "book" && i.id === "b1");
        const r = await cDrag(ctx, { x: b1.view.cx, y: b1.view.cy },
          { x: b1.view.cx + 6 * geom.scale, y: b1.view.cy + 40 * geom.scale }, slowDrag, { rng: rngFor(22), durationMs: 600 });
        const cls = inv.cClassify(r.before, r.after, { id: "b1", kind: "book", intendedDepthChange: true },
          { toast: r.after.toastShown ? r.after.toast : "", last: r.after.last });
        const { probeSummary, violations } = await finish(ctx, this);
        return {
          status: cls.outcome === "moved" && !probeSummary.hasCancel && violations.length === 0 ? "pass" : "fail",
          detail: `hosted iframe touch drag: outcome=${cls.outcome} depthFlip=${!!cls.depthFlipped} cancels=${probeSummary.hasCancel} hostScroll=${probeSummary.scrolled}`,
        };
      },
    },
  ],
};

/* ---------------------------------------------------------------- runner */

async function runProfile(variant, profileName) {
  const profile = PROFILES[profileName];
  const browser = await launch();
  const { context } = await newContext(browser, profileName);
  const page = await context.newPage();
  const errors = attachErrorRecorder(page);
  await installProbe(page);

  const { target, frame, offset } = await openTarget(page, { variant, base: BASE, viaHost });
  const input = profile.input === "touch" ? await touchDriver(page) : mouseDriver(page);
  const ctx = { page, frame, offset, target, geom: null, input, errors, profileName, variant, viaHost };
  await scrollCaseIntoView(ctx);
  ctx.geom = await remeasure(target, frame, offset);

  const scenarios = [
    ...(variant === "b" ? B_SCENARIOS : C_SCENARIOS),
    ...(viaHost ? HOSTED_SCENARIOS[variant] : []),
  ].filter((sc) => {
    if (sc.profiles && !sc.profiles.includes(profileName)) return false;
    if (onlyArg && !sc.id.includes(onlyArg)) return false;
    return true;
  });

  for (const sc of scenarios) {
    const label = `${sc.id} [${variant}/${profile.label}${viaHost ? "/hosted" : ""}]`;
    try {
      // fresh geometry per scenario (scroll may have moved)
      await scrollCaseIntoView(ctx);
      ctx.geom = await remeasure(target, frame, offset);
      const out = await sc.run(ctx);
      record({ id: label, title: sc.title, ...out });
      if ((out.status === "fail" || shotsAlways || sc.evidence) ) {
        out.screenshot = await snap(page, `${sc.id}-${profileName}${viaHost ? "-hosted" : ""}`);
      }
      // invariant sweep + console errors after every scenario (re-measure:
      // scenarios may have scrolled the page)
      const sweepGeom = await remeasure(target, frame, offset);
      const state = await target.readState(frame);
      const viols = variant === "b" ? inv.bCheckAll(state, sweepGeom) : inv.cCheckAll(state.state);
      if (viols.length) {
        record({ id: `${label}/invariants`, status: "fail", detail: `scene invariants broken after scenario: ${viols.join("; ")}` });
        await snap(page, `${sc.id}-${profileName}-CORRUPT`);
        await target.reset(frame);
      }
      if (errors.length) {
        record({ id: `${label}/console`, status: "fail", detail: `console/page errors: ${errors.map((e) => e.text).join(" | ").slice(0, 300)}` });
        errors.length = 0;
      }
    } catch (err) {
      record({ id: label, status: "fail", detail: `scenario crashed: ${err.message}` });
      await snap(page, `${sc.id}-${profileName}-CRASH`).catch(() => {});
      // try to recover: release any stuck pointer, reset scene
      try { await input.upAll?.(); } catch { /* ignore */ }
      try { await target.reset(frame); } catch { /* ignore */ }
    }
  }

  await context.close();
  await browser.close();
}

const report = { startedAt: new Date().toISOString(), base: BASE, viaHost, entries: results };
for (const variant of variants) {
  for (const profileName of profiles) {
    if (viaHost && profileName !== "phone") continue; // host mode is the phone story
    console.log(`\n=== ${variant} / ${PROFILES[profileName].label}${viaHost ? " / hosted iframe" : ""} ===`);
    await runProfile(variant, profileName);
  }
}
report.entries = results;
report.finishedAt = new Date().toISOString();
const summary = summarizeResults();
report.summary = summary;
const file = await writeReport(`run-${new Date().toISOString().replace(/[:.]/g, "-")}.json`, report);
console.log(`report: ${file}`);
process.exit(summary.fail > 0 ? 1 : 0);
