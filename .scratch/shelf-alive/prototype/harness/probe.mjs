/**
 * Page-side instrumentation, injected with `addInitScript` before any
 * prototype code runs (so it also lands inside iframes).
 *
 * It records the raw input event stream the prototype receives — including
 * `pointercancel` and `lostpointercapture`, the two events that silently kill
 * touch drags — plus scroll takeovers and which element each event hit.
 * The prototype files are never modified; this is harness-side observation.
 */

/** Install the probe on a page (runs in every frame of that page). */
export async function installProbe(page) {
  await page.addInitScript(() => {
    if (window.__protoProbe) return;
    const probe = {
      events: [],   // compact event log
      scrolls: [],  // scroll takeovers
      _limit: 4000,
    };
    const describe = (el) => {
      if (!el || el === document) return "document";
      if (el.nodeType !== 1) return el.nodeName;
      const cls = typeof el.className === "string" && el.className
        ? "." + el.className.trim().split(/\s+/).slice(0, 3).join(".")
        : "";
      const id = el.id ? "#" + el.id : "";
      return el.tagName.toLowerCase() + id + cls;
    };
    const push = (entry) => {
      if (probe.events.length < probe._limit) probe.events.push(entry);
    };
    const pointerTypes = [
      "pointerdown", "pointermove", "pointerup", "pointercancel",
      "lostpointercapture", "gotpointercapture",
    ];
    for (const type of pointerTypes) {
      window.addEventListener(
        type,
        (e) => {
          // pointermove floods the log; keep every 3rd move + direction ends.
          if (type === "pointermove" && probe.events.length) {
            const last = probe.events[probe.events.length - 1];
            if (last.type === "pointermove" && last.n) {
              last.n += 1;
              last.x = Math.round(e.clientX);
              last.y = Math.round(e.clientY);
              last.t = Math.round(e.timeStamp);
              return;
            }
          }
          push({
            type,
            n: type === "pointermove" ? 1 : undefined,
            t: Math.round(e.timeStamp),
            x: Math.round(e.clientX),
            y: Math.round(e.clientY),
            ptype: e.pointerType,
            pid: e.pointerId,
            tgt: describe(e.target),
            // was the target still connected? (detached = DOM was replaced)
            conn: e.target && e.target.nodeType === 1 ? e.target.isConnected : undefined,
          });
        },
        { capture: true, passive: true },
      );
    }
    for (const type of ["touchstart", "touchmove", "touchend", "touchcancel"]) {
      window.addEventListener(
        type,
        (e) => {
          const last = probe.events[probe.events.length - 1];
          if ((type === "touchmove") && last && last.type === type && last.n) {
            last.n += 1; last.t = Math.round(e.timeStamp);
            return;
          }
          push({ type, n: type === "touchmove" ? 1 : undefined, t: Math.round(e.timeStamp), tgt: describe(e.target) });
        },
        { capture: true, passive: true },
      );
    }
    let scrollSamples = 0;
    window.addEventListener(
      "scroll",
      () => {
        if (scrollSamples++ < 400) {
          probe.scrolls.push({
            t: Math.round(performance.now()),
            y: Math.round(window.scrollY),
            tgt: describe(document.scrollingElement),
          });
        }
      },
      { capture: true, passive: true },
    );
    probe.drain = () => {
      const out = { events: probe.events, scrolls: probe.scrolls, scrollY: Math.round(window.scrollY) };
      probe.events = [];
      probe.scrolls = [];
      scrollSamples = 0;
      return out;
    };
    window.__protoProbe = probe;
  });
}

/** Drain the probe log of the frame under test. */
export async function drainProbe(frame) {
  const out = await frame.evaluate(() =>
    window.__protoProbe ? window.__protoProbe.drain() : { events: [], scrolls: [], scrollY: 0 },
  );
  return out;
}

/** Summarize a drained probe log into a diagnosis-friendly string. */
export function summarizeProbe(drain) {
  const seq = [];
  for (const e of drain.events) {
    const n = e.n && e.n > 1 ? `×${e.n}` : "";
    const conn = e.conn === false ? "[DETACHED]" : "";
    seq.push(`${e.type}${n}${conn}(x=${e.x},y=${e.y},pt=${e.ptype ?? "-"},tgt=${e.tgt})`);
  }
  return {
    line: seq.join(" → "),
    hasCancel: drain.events.some((e) => e.type === "pointercancel" || e.type === "touchcancel"),
    hasLostCapture: drain.events.some((e) => e.type === "lostpointercapture"),
    detachedTargets: drain.events.filter((e) => e.conn === false).length,
    moveCount: drain.events.reduce((s, e) => s + (e.type === "pointermove" ? (e.n ?? 1) : 0), 0),
    scrolled: drain.scrolls.length > 0,
    scrollDelta: drain.scrolls.length
      ? drain.scrolls[drain.scrolls.length - 1].y - drain.scrolls[0].y
      : 0,
  };
}
