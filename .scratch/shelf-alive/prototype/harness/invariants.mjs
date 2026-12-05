/**
 * Scene-state readers live in targets.mjs; this file is the invariant checks
 * and outcome classification, shared by run.mjs and fuzz.mjs.
 *
 * Vocabulary of outcomes (per gesture):
 *   moved        — the dragged thing ended somewhere else, accepted
 *   refused      — prototype said no (toast / state.last), scene unchanged
 *   dragDied     — input moved enough but the prototype saw nothing through
 *                  (pointercancel / detached targets / starved pointermove)
 *   noop         — nothing changed and nothing explained why
 *   othersMoved  — items the user never touched changed position (packing)
 *   depthChanged — the dragged item changed depth plane (C) or slot (B)
 *   corrupt      — an invariant broke; state is not a legal scene
 */

const C_GAP = 1;        // free.html GAP
const C_COVER_H = 11;   // free.html COVER_H
const TOL = 0.5;        // scene-px comparison tolerance

/* ------------------------------------------------------------ C: free */

function cItems(state) {
  const out = [];
  for (const b of state.books) out.push({ ...b, _t: "book" });
  for (const s of state.stacks) out.push({ ...s, _t: "stack", books: undefined });
  for (const o of state.objects) out.push({ ...o, _t: "object" });
  return out;
}

export function cBounds(state) {
  const v = [];
  for (const it of cItems(state)) {
    if (it._t === "object" && it.on) continue; // rests on a stack: x derived
    if (it.x < -TOL || it.x + it.w > 560 + TOL) {
      v.push(`${it._t} ${it.id} (${it.kind ?? ""}) out of shelf: x=${it.x} w=${it.w}`);
    }
  }
  return v;
}

export function cNoSameDepthOverlap(state) {
  const v = [];
  for (const depth of ["back", "board", "front"]) {
    const items = cItems(state).filter(
      (it) => it.depth === depth && !(it._t === "object" && it.on),
    ).sort((a, b) => a.x - b.x);
    for (let i = 1; i < items.length; i++) {
      const a = items[i - 1], b = items[i];
      if (b.x + TOL < a.x + a.w + C_GAP) {
        v.push(`overlap@${depth}: ${a._t} ${a.id} [${a.x}..${a.x + a.w}] vs ${b._t} ${b.id} [${b.x}..${b.x + b.w}]`);
      }
    }
  }
  return v;
}

export function cStackIntegrity(state) {
  const v = [];
  const stackIds = new Set(state.stacks.map((s) => s.id));
  for (const s of state.stacks) {
    if (!s.books.length) { v.push(`stack ${s.id} is empty`); continue; }
    const w = Math.max(...s.books.map((b) => b.h));
    const h = s.books.reduce((n, b) => n + b.w, 0) + C_COVER_H;
    if (Math.abs(s.w - w) > TOL) v.push(`stack ${s.id} w=${s.w} but max book h=${w}`);
    if (Math.abs(s.h - h) > TOL) v.push(`stack ${s.id} h=${s.h} but books+cover=${h}`);
    if (s.h > 264 - 6 + TOL) v.push(`stack ${s.id} h=${s.h} exceeds shelf head`);
  }
  const seen = new Set();
  for (const b of state.books) {
    if (seen.has(b.id)) v.push(`book id duplicated: ${b.id}`);
    seen.add(b.id);
  }
  for (const s of state.stacks) for (const b of s.books) {
    if (seen.has(b.id)) v.push(`book ${b.id} in state.books AND stack ${s.id}`);
    seen.add(b.id);
  }
  for (const o of state.objects) {
    if (o.on && !stackIds.has(o.on)) v.push(`object ${o.id} rests on missing stack ${o.on}`);
  }
  return v;
}

export function cCheckAll(state) {
  if (!state) return ["no state from __freeShelf hook"];
  return [...cBounds(state), ...cNoSameDepthOverlap(state), ...cStackIntegrity(state)];
}

/** Map id → comparable location for diffing two C snapshots. */
export function cLocMap(snap) {
  const st = snap.state;
  const map = new Map();
  if (!st) return map;
  for (const b of st.books) map.set(b.id, { t: "book", x: b.x, depth: b.depth, on: null, w: b.w });
  for (const s of st.stacks) map.set(s.id, { t: "stack", x: s.x, depth: s.depth, on: null, w: s.w, books: s.books.map((b) => b.id) });
  for (const o of st.objects) map.set(o.id, { t: "object", kind: o.kind, x: o.x, depth: o.depth, on: o.on, w: o.w });
  return map;
}

export function cDiff(beforeSnap, afterSnap) {
  const before = cLocMap(beforeSnap), after = cLocMap(afterSnap);
  const changed = [], added = [], removed = [];
  for (const [id, a] of after) {
    const b = before.get(id);
    if (!b) { added.push({ id, ...a }); continue; }
    const d = {};
    if (Math.abs((a.x ?? 0) - (b.x ?? 0)) > 2) d.x = [b.x, a.x];
    if (a.depth !== b.depth) d.depth = [b.depth, a.depth];
    if ((a.on ?? null) !== (b.on ?? null)) d.on = [b.on, a.on];
    if (d.x || d.depth || d.on) changed.push({ id, type: a.t, kind: a.kind, ...d });
  }
  for (const [id, b] of before) if (!after.has(id)) removed.push({ id, ...b });
  return { changed, added, removed };
}

/**
 * Classify one C gesture. `drag` = {id, kind: 'book'|'band'|'stack'|'object',
 * srcStackId?, intendedDepthChange: bool}.
 */
export function cClassify(beforeSnap, afterSnap, drag, { toast, last, probeSummary }) {
  const diff = cDiff(beforeSnap, afterSnap);
  const before = cLocMap(beforeSnap).get(drag.id) ?? null;
  const after = cLocMap(afterSnap).get(drag.id) ?? null;
  const refusedSaid = /no room/i.test(toast || "") || /no room/i.test(last || "");
  const draggedGone = diff.removed.some((r) => r.id === drag.id);
  const consumedIntoStack = !after && draggedGone &&
    (diff.added.some((a) => a.t === "stack") ||
      afterSnap.state.stacks.some((s) => s.books.some((b) => b.id === drag.id)));

  const othersMoved = diff.changed.filter((c) => c.id !== drag.id);
  const out = {
    diff,
    othersMoved,
    refusalSaid: refusedSaid,
    outcome: "noop",
    notes: [],
  };
  const inStack = (snap, id) =>
    snap.state.stacks.find((s) => s.books.some((b) => b.id === id)) ?? null;
  if (drag.kind === "band") {
    const stillInSrc = drag.srcStackId &&
      afterSnap.state.stacks.find((s) => s.id === drag.srcStackId)?.books.some((b) => b.id === drag.id);
    const nowStanding = !!after;
    const movedStack = inStack(afterSnap, drag.id);
    if (nowStanding || (movedStack && movedStack.id !== drag.srcStackId)) {
      out.outcome = "moved";
      out.notes.push(nowStanding ? "band unstacked to a standing book" : `band moved into stack ${movedStack.id}`);
    } else if (stillInSrc) {
      out.outcome = refusedSaid ? "refused" : "noop";
      out.notes.push("band stayed in its stack");
    } else {
      out.outcome = refusedSaid ? "refused" : "noop";
      out.notes.push("band vanished unexpectedly");
    }
  } else if (consumedIntoStack) {
    out.outcome = "moved";
    out.notes.push("consumed into a stack");
  } else if (!before || !after) {
    out.outcome = refusedSaid ? "refused" : "noop";
    out.notes.push(`dragged id vanished: before=${!!before} after=${!!after}`);
  } else {
    const sameX = Math.abs((after.x ?? 0) - (before.x ?? 0)) <= 2;
    const sameDepth = after.depth === before.depth;
    const sameOn = (after.on ?? null) === (before.on ?? null);
    if (sameX && sameDepth && sameOn && !diff.added.length && !diff.removed.length) {
      out.outcome = refusedSaid ? "refused" : "noop";
    } else {
      out.outcome = "moved";
      if (!sameDepth && !drag.intendedDepthChange) {
        out.notes.push(`UNINTENDED depth ${before.depth} → ${after.depth}`);
        out.depthFlipped = true;
      } else if (!sameDepth) {
        out.depthFlipped = true;
      }
    }
  }
  if (othersMoved.length) out.notes.push(`others moved: ${othersMoved.map((o) => o.id).join(", ")}`);
  if (probeSummary?.hasCancel) out.notes.push("pointercancel seen");
  if (probeSummary?.detachedTargets) out.notes.push(`${probeSummary.detachedTargets} events hit DETACHED targets`);
  return out;
}

/* --------------------------------------------------- micro-move (all UIs) */

/**
 * A press that barely moves must be a no-op. This is the check that was
 * missing when "pressing on the candle moved it aside": every scenario used a
 * real (≥100px) drag, so a 3px wobble committing a new offset was invisible to
 * the harness — the gesture never got classified because it always "moved".
 *
 * `before`/`after` are any snapshots with deep-equal semantics worth checking;
 * `snapshotFn` returns the thing that must not change.
 */
export function microMoveClean(beforeState, afterState) {
  const a = JSON.stringify(beforeState);
  const b = JSON.stringify(afterState);
  if (a === b) return { clean: true, detail: "state identical" };
  return { clean: false, detail: "state changed on a sub-threshold press" };
}

/**
 * C: the drag ghost must be a true visual copy of what was on the shelf.
 * The "chopped top book" was a clone whose bands rendered at scene size
 * (220x32) inside a screen-sized ghost (134px wide), collapsed on top of each
 * other. Geometry checks never looked at the ghost; screenshots of the final
 * state never showed it either, because it only exists mid-drag.
 *
 * Each element is {band widths/heights/offsets} read from the live item and
 * from the clone. Ratios must match within a couple of px.
 */
export function ghostMatchesSource(src, clone) {
  const issues = [];
  if (!src || !clone) return { ok: false, issues: ["missing source or clone"] };
  if (src.length !== clone.length) {
    issues.push(`clone has ${clone.length} parts, source has ${src.length}`);
  }
  const n = Math.min(src.length, clone.length);
  for (let i = 0; i < n; i++) {
    const s = src[i], c = clone[i];
    // Widths/heights must match in SCREEN px (the clone lives outside the
    // scaled stage). Allow 2px for rounding at a 0.61 phone scale.
    if (Math.abs(s.rectW - c.rectW) > 2) issues.push(`part ${i} width ${c.rectW} vs source ${s.rectW}`);
    if (Math.abs(s.rectH - c.rectH) > 2) issues.push(`part ${i} height ${c.rectH} vs source ${s.rectH}`);
    // Bands must not collapse onto each other: consecutive offsets differ.
    if (i > 0 && Math.abs(c.offTop - clone[i - 1].offTop) < 2) {
      issues.push(`part ${i} overlaps the previous part (offsets ${clone[i - 1].offTop}, ${c.offTop})`);
    }
  }
  return { ok: issues.length === 0, issues };
}

/**
 * B: dropping one book must not shift every other book.
 * "Moved a book left to right and everything moved to the left": the dragged
 * book was tracked, but the harness never compared the *other* books' screen
 * positions before/after. `others` = [[id, leftPx], ...].
 */
export function bReorderDisplacement(before, after, draggedId) {
  const a = new Map(after);
  const shifts = [];
  for (const [id, left] of before) {
    if (id === draggedId) continue;
    const now = a.get(id);
    if (now == null) continue;
    if (Math.abs(now - left) > 2) shifts.push({ id, from: left, to: now, dx: now - left });
  }
  return shifts;
}

/* --------------------------------------------------------- B: ordered */

export function bInsideShelf(snap, geom) {
  const v = [];
  if (snap.usedPx != null && snap.usedPx > 560) v.push(`room meter over capacity: ${snap.usedPx}/560`);
  for (const g of snap.groups) {
    if (g.widthView <= 0) continue;
    if (g.leftView < geom.view.left - 2 || g.rightView > geom.view.right + 2) {
      v.push(`group ${g.type}(${g.gid}) spills the shelf: ${Math.round(g.leftView - geom.view.left)}..${Math.round(g.rightView - geom.view.left)} of ${Math.round(geom.view.width)}`);
    }
  }
  const sorted = [...snap.groups].sort((a, b) => a.leftView - b.leftView);
  for (let i = 1; i < sorted.length; i++) {
    if (sorted[i].leftView + 2 < sorted[i - 1].rightView) {
      v.push(`groups overlap: ${sorted[i - 1].type}(${sorted[i - 1].gid}) vs ${sorted[i].type}(${sorted[i].gid})`);
    }
  }
  return v;
}

export function bCheckAll(snap, geom) {
  if (!snap || !snap.groups) return ["no state from DOM"];
  return bInsideShelf(snap, geom);
}

/** Everything that identifies a B book's home, for diffing. */
export function bBookMap(snap) {
  const map = new Map();
  snap.groups.forEach((g, gi) => {
    g.books.forEach((b, bi) => map.set(b.id, { gid: g.gid, gtype: g.type, gi, bi, zone: b.zone }));
  });
  return map;
}

export function bDiff(beforeSnap, afterSnap) {
  const before = bBookMap(beforeSnap), after = bBookMap(afterSnap);
  const movedBooks = [];
  for (const [id, a] of after) {
    const b = before.get(id);
    if (!b || b.gid !== a.gid || b.gtype !== a.gtype || b.bi !== a.bi || b.gi !== a.gi) {
      movedBooks.push({ id, from: b ? `${b.gtype}#${b.gi}[${b.bi}]` : null, to: `${a.gtype}#${a.gi}[${a.bi}]` });
    }
  }
  const seqChanged = beforeSnap.seq.join("|") !== afterSnap.seq.join("|");
  const attachChanged = beforeSnap.groups.length !== afterSnap.groups.length ||
    beforeSnap.groups.some((g, i) => {
      const h = afterSnap.groups[i];
      return !h || JSON.stringify([g.front, g.top, g.back]) !== JSON.stringify([h.front, h.top, h.back]);
    });
  return { movedBooks, seqChanged, attachChanged };
}

export function bClassify(beforeSnap, afterSnap, { toast, debugAtRelease, probeSummary }) {
  const diff = bDiff(beforeSnap, afterSnap);
  const refusedSaid = /no room/i.test(toast || "") || debugAtRelease?.refused === true;
  const anythingChanged = diff.seqChanged || diff.attachChanged || diff.movedBooks.length;
  const out = { diff, refusalSaid: refusedSaid, outcome: "noop", notes: [] };
  if (anythingChanged) out.outcome = "moved";
  else if (refusedSaid) out.outcome = "refused";
  if (probeSummary?.hasCancel) {
    out.notes.push("pointercancel seen");
    if (anythingChanged) out.notes.push("STATE COMMITTED ON CANCEL");
  }
  if (probeSummary?.detachedTargets) out.notes.push(`${probeSummary.detachedTargets} events hit DETACHED targets`);
  if (!anythingChanged && !refusedSaid && probeSummary &&
      (probeSummary.hasCancel || probeSummary.moveCount < 3)) {
    out.outcome = "dragDied";
  }
  return out;
}

/**
 * B's drop promise: renderPreview draws the exact candidate state and the dev
 * panel prints it, so devText captured just before release must equal devText
 * after release (accepted), or equal the pre-drag devText (refused).
 */
export function bPromiseCheck({ devTextBeforeDrag, devTextAtRelease, devTextAfter, refused }) {
  const norm = (s) => (s || "").replace(/\s+/g, " ").trim();
  if (refused) {
    const ok = norm(devTextAfter) === norm(devTextBeforeDrag);
    return { ok, detail: ok ? "refused → scene restored to pre-drag state" : "refused but scene differs from pre-drag!" };
  }
  const ok = norm(devTextAfter) === norm(devTextAtRelease);
  return { ok, detail: ok ? "accepted drop == previewed drop" : "accepted drop DIFFERS from last preview" };
}

/**
 * C's drop promise: the HUD shows "x <n> · <DEPTH>" or a stack target while
 * dragging. An accepted plain move must land within snap tolerance of the
 * promised x/depth; "x —" must refuse; a named target must stack.
 */
export function cPromiseCheck({ hudAtRelease, afterLoc, beforeLoc, diff }) {
  if (!hudAtRelease) return { ok: true, detail: "no HUD at release (drag not active)" };
  const hud = hudAtRelease.hud || "";
  const stackTarget = /^→/.test(hud);
  if (stackTarget) {
    const stacked = diff.removed.some((r) => r.id === beforeLoc?.id) || diff.added.some((a) => a.t === "stack");
    return { ok: stacked, detail: stacked ? `HUD promised ${hud} — item stacked` : `HUD promised ${hud} — nothing stacked` };
  }
  const m = hud.match(/^x (\d+|—) · (\w+)/);
  if (!m) return { ok: true, detail: `unparsed HUD "${hud}"` };
  if (m[1] === "—") {
    const unchanged = afterLoc && beforeLoc && Math.abs(afterLoc.x - beforeLoc.x) <= 2 && afterLoc.depth === beforeLoc.depth;
    return { ok: !!unchanged, detail: unchanged ? "HUD showed no room — drop refused" : "HUD showed no room — but the item moved!" };
  }
  const px = Number(m[1]);
  if (!afterLoc) return { ok: false, detail: `HUD promised x=${px} but dragged item vanished` };
  const ok = Math.abs(afterLoc.x - px) <= 8 && afterLoc.depth === m[2].toLowerCase();
  return { ok, detail: ok ? `landed x=${afterLoc.x}·${afterLoc.depth} as promised (${px}·${m[2]})` : `promised x=${px}·${m[2].toLowerCase()}, landed x=${afterLoc.x}·${afterLoc.depth}` };
}
