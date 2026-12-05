/**
 * Target adapters: everything prototype-specific lives here, so gestures,
 * invariants and runners stay generic. A future prototype only has to expose
 * the interface documented in harness/README.md and add an adapter like B/C.
 *
 * Coordinate systems:
 *   scene  — the prototype's own 560px-wide shelf units (unscaled)
 *   view   — viewport CSS pixels the finger/input actually uses
 * The case is CSS-transform-scaled at narrow widths; `geometry()` measures the
 * live rect + scale, and every conversion here applies it.
 */
import { setTimeout as realDelay } from "node:timers/promises";
import { TIME_SCALE } from "./gestures.mjs";

/* Settle waits are animation time, not realism time, but they scale with the
 * same switch: a faster run should not spend 350ms waiting for a 260ms
 * animation to finish on every scenario. */
const delay = (ms) => realDelay(ms * TIME_SCALE);

export const BASE_URL = process.env.SHELF_PROTO_BASE || "http://192.168.31.221:8765";

/* ------------------------------------------------------------ open/reset */

async function resolveFrame(page, { base, variant, viaHost }) {
  if (!viaHost) {
    const file = variant === "b" ? "ordered.html" : "free.html";
    await page.goto(`${base}/${file}`, { waitUntil: "load" });
    return { frame: page.mainFrame(), offset: { x: 0, y: 0 } };
  }
  await page.goto(`${base}/index.html?variant=${variant}`, { waitUntil: "load" });
  const needle = variant === "b" ? "ordered.html" : "free.html";
  let frame = null;
  for (let i = 0; i < 50; i++) {
    frame = page.frames().find((f) => f.url().includes(needle)) ?? null;
    if (frame) break;
    await delay(100);
  }
  if (!frame) throw new Error(`iframe frame for ${needle} never appeared`);
  const hostBox = await page.locator("#scene").boundingBox();
  return { frame, offset: { x: hostBox?.x ?? 0, y: hostBox?.y ?? 0 } };
}

/* -------------------------------------------------------------- geometry */

/** Live stage rect + scale. Scene origin = stage top-left, y down, in scene px. */
async function geometry(frame, offset, stageSel) {
  const rect = await frame.evaluate((sel) => {
    const r = document.querySelector(sel).getBoundingClientRect();
    return { left: r.left, top: r.top, width: r.width, height: r.height };
  }, stageSel);
  const view = {
    left: rect.left + offset.x,
    top: rect.top + offset.y,
    width: rect.width,
    height: rect.height,
    right: rect.left + offset.x + rect.width,
    bottom: rect.top + offset.y + rect.height,
  };
  const scale = rect.width / 560;
  return { view, scale, W: 560, H: 264 };
}

function sceneToView(geom, p) {
  return {
    x: geom.view.left + p.x * geom.scale,
    y: geom.view.top + p.y * geom.scale,
  };
}
function viewToScene(geom, p) {
  return {
    x: (p.x - geom.view.left) / geom.scale,
    y: (p.y - geom.view.top) / geom.scale,
  };
}

/* ------------------------------------------------------------- adapters */

const B = {
  key: "b",
  label: "B — Ordered (ordered.html)",
  stageSel: "#shelf",
  async open(page, opts) {
    const { frame, offset } = await resolveFrame(page, opts);
    await frame.waitForSelector("#shelf .group", { timeout: 10_000 });
    const geom = await geometry(frame, offset, this.stageSel);
    return { frame, offset, geom };
  },
  async settle() { await delay(150); },
  async reset(frame) {
    await frame.click("#resetBtn");
    await delay(250);
  },
  /** Draggable inventory with view+scene boxes and computed touch-action. */
  async items(frame, geom) {
    const raw = await frame.evaluate(() => {
      const out = [];
      const push = (el, kind, id, label) => {
        const r = el.getBoundingClientRect();
        if (!r.width && !r.height) return;
        const cs = getComputedStyle(el);
        out.push({
          kind, id, label,
          view: { left: r.left, top: r.top, right: r.left + r.width, bottom: r.top + r.height, width: r.width, height: r.height, cx: r.left + r.width / 2, cy: r.top + r.height / 2 },
          touchAction: cs.touchAction,
          opacity: parseFloat(cs.opacity),
          visible: r.width > 0 && r.height > 0 && cs.visibility !== "hidden",
          gid: el.closest(".group")?.dataset?.gid ?? null,
        });
      };
      document.querySelectorAll("#shelf .book").forEach((el) =>
        push(el, "book", el.dataset.bookId, el.title || el.dataset.bookId));
      document.querySelectorAll("#shelf .band").forEach((el) =>
        push(el, "band", el.dataset.bookId, el.title || el.dataset.bookId));
      document.querySelectorAll("#shelf .object-wrap").forEach((el, i) =>
        push(el, "object", el.closest(".group")?.dataset?.gid + ":" + i, el.title || "object"));
      document.querySelectorAll("#shelf [data-front]").forEach((el, i) =>
        push(el, "front", "front" + i, el.title || "front object"));
      document.querySelectorAll("#shelf [data-top]").forEach((el, i) =>
        push(el, "top", "top" + i, el.title || "top object"));
      document.querySelectorAll("#shelf [data-back]").forEach((el, i) =>
        push(el, "back", "back" + i, el.title || "back object"));
      document.querySelectorAll("#shelf .grip").forEach((el) =>
        push(el, "grip", el.className, el.title || "grip"));
      // The sequence rail (B's always-visible move affordance): one tab per
      // group, reachable on touch with no hover. `id` is the group id and
      // `label` its type, so a scenario can pick "the stack's tab".
      document.querySelectorAll("#shelf .rail-cell, .sequence-rail .rail-cell").forEach((el) =>
        push(el, "rail", el.dataset.gid || el.dataset.id || "", el.dataset.type || "group"));
      return out;
    });
    return raw.map((it) => ({
      ...it,
      scene: {
        x: (it.view.left - geom.view.left) / geom.scale,
        y: (it.view.top - geom.view.top) / geom.scale,
        w: it.view.width / geom.scale,
        h: it.view.height / geom.scale,
      },
    }));
  },
  /** Full committed state, reconstructed from the rendered shelf (drawShelf
   * renders 1:1 from `state`, so DOM order IS the model order). */
  async readState(frame) {
    const snap = await frame.evaluate(() => {
      const groups = [...document.querySelectorAll("#shelf .group")].map((el) => {
        const r = el.getBoundingClientRect();
        const books = [...el.querySelectorAll(".book, .band")].map((b) => ({
          id: b.dataset.bookId,
          zone: b.dataset.zone,
        }));
        const slot = (sel) => {
          const n = el.querySelector(sel);
          return n ? { title: n.title || n.textContent.trim(), offsetLeft: n.style.left || null } : null;
        };
        return {
          gid: el.dataset.gid,
          type: el.dataset.type,
          kind: el.dataset.kind || null,
          leftView: r.left, rightView: r.right, widthView: r.width,
          books,
          front: slot("[data-front]"),
          top: slot("[data-top]"),
          back: slot("[data-back]"),
        };
      });
      return {
        groups,
        meter: document.querySelector("#roomMeter")?.textContent?.trim() ?? "",
        devMeta: document.querySelector("#devMeta")?.textContent?.trim() ?? "",
        devText: document.querySelector("#devOut")?.textContent ?? "",
        toastShown: document.querySelector("#toast")?.classList.contains("show") ?? false,
        toast: document.querySelector("#toast")?.textContent?.trim() ?? "",
      };
    });
    const m = snap.meter.match(/(-?\d+)\s*\/\s*560/);
    snap.usedPx = m ? Number(m[1]) : null;
    snap.refusedInMeter = /no room/i.test(snap.meter);
    snap.seq = snap.groups.map((g) => {
      if (g.type === "run" || g.type === "stack") return `${g.type}[${g.books.map((b) => b.id).join(">")}]`;
      if (g.type === "object") return `object(${g.kind})`;
      return "gap";
    });
    return snap;
  },
  /** Mid-drag debug hook (only non-null while a drag is live). */
  async dragDebug(frame) {
    return frame.evaluate(() => (window.__shelfDebug ? window.__shelfDebug() : "no-hook"));
  },
  async toast(frame) {
    return frame.evaluate(() => ({
      shown: document.querySelector("#toast")?.classList.contains("show") ?? false,
      text: document.querySelector("#toast")?.textContent?.trim() ?? "",
    }));
  },
};

const C = {
  key: "c",
  label: "C — Free (free.html)",
  stageSel: "#stage",
  async open(page, opts) {
    const { frame, offset } = await resolveFrame(page, opts);
    await frame.waitForSelector("#stage .item", { timeout: 10_000 });
    const geom = await geometry(frame, offset, this.stageSel);
    return { frame, offset, geom };
  },
  async settle() { await delay(350); }, // settle animation is 260ms
  async reset(frame) {
    await frame.click("#resetBtn");
    await delay(300);
  },
  async items(frame, geom) {
    const raw = await frame.evaluate(() => {
      const out = [];
      const push = (el, kind, id, label) => {
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        out.push({
          kind, id, label,
          view: { left: r.left, top: r.top, right: r.left + r.width, bottom: r.top + r.height, width: r.width, height: r.height, cx: r.left + r.width / 2, cy: r.top + r.height / 2 },
          touchAction: cs.touchAction,
          opacity: parseFloat(cs.opacity),
          visible: r.width > 0 && r.height > 0,
          depth: el.dataset?.depth ?? el.closest(".item")?.dataset?.depth ?? null,
        });
      };
      document.querySelectorAll("#stage .item.book").forEach((el) =>
        push(el, "book", el.dataset.id, el.querySelector(".st")?.textContent || el.dataset.id));
      document.querySelectorAll("#stage .item.object").forEach((el) =>
        push(el, "object", el.dataset.id, el.className.match(/obj-(\w+)/)?.[1] || "object"));
      document.querySelectorAll("#stage .item.stack").forEach((el) => {
        push(el.querySelector(".cover") || el, "stack-cover", el.dataset.id, "stack cover " + el.dataset.id);
        const grip = el.querySelector(".stack-grip");
        if (grip) push(grip, "stack-grip", el.dataset.id, "stack grip " + el.dataset.id);
      });
      document.querySelectorAll("#stage .band").forEach((el) =>
        push(el, "band", el.dataset.bookId, el.querySelector(".bt")?.textContent || el.dataset.bookId));
      return out;
    });
    return raw.map((it) => ({
      ...it,
      scene: {
        x: (it.view.left - geom.view.left) / geom.scale,
        y: (it.view.top - geom.view.top) / geom.scale,
        w: it.view.width / geom.scale,
        h: it.view.height / geom.scale,
      },
    }));
  },
  /** The prototype's own dev hook: full JSON state clone. */
  async readState(frame) {
    const snap = await frame.evaluate(() => {
      const st = window.__freeShelf ? window.__freeShelf.state : null;
      return {
        state: st,
        size: window.__freeShelf ? window.__freeShelf.size : null,
        toastShown: document.querySelector("#toast")?.classList.contains("show") ?? false,
        toast: document.querySelector("#toast")?.textContent?.trim() ?? "",
        devLeft: document.querySelector("#devLeft")?.textContent ?? "",
        devRight: document.querySelector("#devRight")?.textContent ?? "",
        last: st?.last ?? "",
      };
    });
    return snap;
  },
  /** Mid-drag preview surface: HUD text is C's promise ("x 123 · BOARD",
   * "x — · BOARD" = no room, "→ “Title”" = stack target). */
  async dragDebug(frame) {
    return frame.evaluate(() => {
      const hud = document.querySelector("#dragHud");
      const snap = document.querySelector("#snapGuide");
      const on = [...document.querySelectorAll("#depthGuide span.on")].map((s) => s.dataset.zone);
      return hud?.classList.contains("show")
        ? { hud: hud.textContent.trim(), snapShown: snap?.classList.contains("show") ?? false, depthZones: on }
        : null;
    });
  },
  async toast(frame) {
    return frame.evaluate(() => ({
      shown: document.querySelector("#toast")?.classList.contains("show") ?? false,
      text: document.querySelector("#toast")?.textContent?.trim() ?? "",
    }));
  },
};

export const TARGETS = { b: B, c: C };

/** Re-measure the live stage geometry (call after any scroll/resize). */
export async function remeasure(target, frame, offset) {
  return geometry(frame, offset, target.stageSel);
}

/** Open a target and return {target, frame, offset, geom}. */
export async function openTarget(page, { variant, base = BASE_URL, viaHost = false }) {
  const target = TARGETS[variant];
  if (!target) throw new Error(`unknown variant ${variant}`);
  const opened = await target.open(page, { base, variant, viaHost });
  return { target, ...opened };
}

export { sceneToView, viewToScene };

/** Where would a touch at this viewport point land, and may it pan? */
export async function hitInfoAt(frame, offset, p) {
  return frame.evaluate(
    ({ x, y }) => {
      const els = document.elementsFromPoint(x, y);
      const chain = els.slice(0, 6).map((el) => ({
        tag: el.tagName.toLowerCase(),
        cls: typeof el.className === "string" ? el.className : "",
        touchAction: getComputedStyle(el).touchAction,
      }));
      return { top: chain[0] ?? null, chain };
    },
    { x: p.x - offset.x, y: p.y - offset.y },
  );
}
