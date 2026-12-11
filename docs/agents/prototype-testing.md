# Prototype interaction testing

Test a drag-heavy HTML prototype here before you show it to the user. The
harness lives in
[`harness/`](../../.scratch/shelf-alive/prototype/harness/README.md). That README
is the reference for the scripts and the adapter interface. This page covers the
method. It covers why mouse runs are not evidence, what "passing" means, how to
run the harness, and how to read a failure.

The page was built for the shelf prototypes (B `ordered.html`, C `free.html`).
It is target-agnostic. A new prototype needs the interface in
[Make a new prototype testable](#make-a-new-prototype-testable). It does not need
a new harness.

## Why mouse testing lies

A synthesized mouse drag is a single pointer that the page owns from
`pointerdown` to `pointerup`. A finger is not. A prototype can pass a full mouse
drag while a phone cannot drag it at all. The mouse run still reports success.
Touch exposes failure modes that mouse input cannot:

- **Implicit pointer capture.** Touch implicitly captures the pointer to the
  element that received `pointerdown`. When the prototype re-renders that element
  mid-drag, subsequent events go to a detached node — the drag dies silently.
  Mouse has no implicit capture, so the same drag survives.
- **`pointercancel`.** The browser can take the gesture away at any time:
  scroll takeover, a system edge gesture, an incoming call. A handler written
  as `onPointerUp` never sees `pointerup`, and `pointercancel` fires instead.
  B commits a phantom drop on cancel (the
  `b-cancel-commits-phantom-drop` scenario); C discards it
  (`c-cancel-is-safe`). Mouse cannot produce this event at all.
- **Scroll takeover and `touch-action`.** The browser decides whether a touch
  pans the page before the first `pointermove`. `touch-action: auto` on the
  element under the finger means the page scrolls and the drag never starts.
  Mouse drags on a scrollable page never compete with scrolling, so this is
  invisible to a mouse run.
- **Hover-only affordances.** CSS that reveals a grip under `:hover` produces a
  control that does not exist on touch. B's run/grip/stack/gap handles are
  invisible without hover and smaller than 24 px on screen; the harness proves
  both (`b-grip-unreachable-on-touch`).
- **Sub-24px touch targets.** A 5×28 px stack handle at 38% opacity is
  findable with a cursor and not with a finger. Measure the on-screen box, not
  the authored one — the case is CSS-scaled.
- **A second pointer hijacking the drag.** Two fingers, or a palm, deliver a
  second `pointerdown` while the first drag is live. Without an `isPrimary`
  guard the prototype switches drags and orphans the first ghost; the page can
  also be left with `is-dragging` stuck (`b-two-finger-over-book`,
  `c-two-finger-over-book`).
- **CSS-scale-mismatched hit testing.** The prototype authors a 560×264 scene
  and scales it with a CSS transform to fit the phone. Aim points computed in
  scene units land in the wrong place unless every point is converted through
  the live scale. This is also why a target must expose one measurable stage
  element (see [the interface](#the-interface)).

The phone profile exists to make these failures reproducible:
`phone-touch-390x844` (390×844, `deviceScaleFactor: 3`, `isMobile`, `hasTouch`)
drives real `Input.dispatchTouchEvent` through CDP, so the page sees
`pointerType: "touch"` and real browser gesture arbitration. The `desktop`
profile uses Playwright's mouse and is a comparison, not a gate.

## The rule

**Any drag-heavy prototype must pass the phone-touch profile before the user
sees it.** A mouse-only green run does not count. If a change touches
`pointerdown`/`pointermove`/`pointerup`/`pointercancel`, hit testing, drop rules,
or the scale/fit code, rerun the phone profile.

"Pass" means each of these holds. Every `[FAIL]` is fixed or reclassified with
a written reason. The reason is a model consequence, not an input bug. See
[refusal rate](#refusal-rate). The scenario sweep records no invariant
violation. The fuzz run reports no `INVARIANT VIOLATIONS`. `[INFO]` is
expected. The refusal grids, reachability probes, and depth envelope are
measurements, not assertions.

## How to run it

All commands run from the repo root unless noted. Use the repo's installed
`playwright-core`. There is nothing to install. **Run the scripts with
Bun** (`bun run.mjs`, `bun fuzz.mjs`), not Node. The scripts are plain ESM with
no Node-only APIs. They need no config. Bun is the expected runtime. Run
`curl -fsSL https://bun.sh/install | bash` if `bun --version` fails.

### 1. Serve the prototype over HTTP

```bash
cd /mnt/ssd2/Projects/PocketLibrary
setsid nohup python3 -m http.server 8765 --bind 0.0.0.0 \
  --directory .scratch/shelf-alive/prototype \
  > /tmp/opencode/shelf-proto-server.log 2>&1 &
curl -sI http://127.0.0.1:8765/free.html | head -1   # expect: HTTP/1.0 200 OK
```

Start it detached with `setsid nohup … &`. A foreground server dies when the
session context restarts. Later runs then fail at navigation. The error looks
like a harness bug. Leave the server running for the whole session. It is safe
to do so.

The harness defaults to `http://192.168.31.221:8765`; on a local checkout pass
`--base http://127.0.0.1:8765`, or export it once:

```bash
export SHELF_PROTO_BASE=http://127.0.0.1:8765
```

### 2. Deterministic scenario matrix

```bash
cd .scratch/shelf-alive/prototype/harness

bun run.mjs                                     # both variants, desktop + phone
bun run.mjs --variant c --profile phone         # C, touch only (the gate)
bun run.mjs --variant b --profile phone --host  # B inside index.html's iframe
bun run.mjs --only refusal-grid                 # one scenario family, any variant
bun run.mjs --variant c --profile phone --shots always   # screenshot every check
HARNESS_VERBOSE=1 bun run.mjs --only c-depth-envelope     # print data blobs
```

Useful flags: `--variant b|c|both` (default `both`), `--profile phone|desktop|both`
(default `both`), `--host` (run the variant inside `index.html?variant=…`; phone
profile only), `--only <substring>` (filter scenario ids), `--base <url>`,
`--shots always`. The process exits non-zero when any check fails. Use it as a
gate.

### 3. Fuzz

```bash
bun fuzz.mjs --variant b --n 40 --seed 7
bun fuzz.mjs --variant c --n 40 --seed 7
bun fuzz.mjs --variant c --n 40 --seed 7 --reset-each   # reset between drags
bun fuzz.mjs --variant both --profile desktop --n 40 --seed 7
```

Defaults are phone touch, 40 drags, `seed 7`, and no reset between drags. That
is one continuous play session. It matches how the user uses the prototype. The
harness checks invariants after every drag. On corruption it reloads the scene
and continues the run. A corrupt state is recorded. It does not abort the
session. Flags: `--variant`,
`--profile`, `--n`, `--seed`, `--host`, `--base`, `--reset-each`.

### Pacing and wall clock

A full matrix is ~130 s and a fuzz run ~85 s. That time is the test. It is not
overhead. Every CDP pointer move costs ~16 ms with no page logic. A 700 ms drag
dispatches ~45 of them. Bun does not shorten it (130 s vs 131 s under Node). The
gesture is realistic. The runtime is not the cost.

For iteration there is one safe switch:

```bash
SHELF_PROTO_TIME_SCALE=0.5 bun run.mjs --variant c --profile phone   # ~98 s
```

It divides every sleep inside a gesture. It was verified to produce **identical**
pass/fail outcomes. Use it while iterating. Re-run at `TIME_SCALE=1` before you
believe a pass.

There is also `SHELF_PROTO_STEP_MS` (default 16, one pointer event per 60 Hz
frame). **Do not raise it for results you intend to trust**: at 40 ms the same
fuzz seed gives different outcomes (27 moved instead of 24, and an unintended
depth flip appears). A coarser gesture is a different test, not a faster one.

### Outputs

- console: `[PASS]` / `[FAIL]` / `[INFO]` per check, then a per-drag fuzz trace;
- `harness/reports/run-<timestamp>.json` and `reports/fuzz-<timestamp>.json` —
  the machine-readable record: probe event stream, plan/HUD at release, state
  diffs, per-row data, tallies;
- `harness/shots/*.png` — one screenshot per failure, plus every scenario marked
  `evidence: true` (refusal grids, depth envelope, cancel-commit, repack
  teleport), regardless of status.

## What the harness checks

Two things: named deterministic scenarios, and a scene invariant sweep after
every scenario and every fuzz drag. The full per-scenario list is in
`run.mjs`; the families are:

| Family | Scenarios (B / C) | What it proves |
|---|---|---|
| Touch survival | `b-touch-survival-reorder`, `c-touch-survival-horizontal`, hosted | A drag through a re-render commits, with no `pointercancel` and no invariant violation |
| Cancellation | `b-cancel-commits-phantom-drop`, `c-cancel-is-safe` | `pointercancel` either leaves the scene alone or is a confirmed bug |
| Promise | `b-promise-preview-matches-drop`, `c-promise-hud-matches-landing` | The drop lands exactly where the mid-drag preview said it would |
| Refusal accounting | `b-refusal-grid`, `c-refusal-grid`, `b-book-on-book-always-refuses` | Refusal rate across the shelf, broken down by planned drop |
| Reachability | `b-grip-unreachable-on-touch`, `b-stack-handle-blind-drag`, `c-stack-move-reachability`, `c-band-out-reachability` | Whether a real finger can find and operate the control at phone scale |
| Gesture realism | `*-fling-and-pause`, `c-gesture-variety` | Fling, pause, direction change and long-press behave like a slow drag |
| Multi-pointer / scroll | `b-two-finger-over-book`, `c-two-finger-over-book`, `b-scroll-takeover-above-books` | A second finger or a scroll attempt does not hijack or strand the drag |
| Model surprises | `c-depth-envelope`, `c-short-flick-changes-depth`, `c-object-drag-repacks-board` | Where a gesture silently flips depth or moves untouched items |
| Micro-gestures | `b-micro-press-no-op` | A press that barely moves must not change state (the candle slid 5 px on a 3 px wobble) |
| Row stability | `b-reorder-does-not-shift-row` | Moving one book must not yank the whole row into the vacated slot |
| Ghost fidelity | `c-stack-ghost-is-faithful` | The mid-drag clone is a true copy: same part sizes and offsets, bands not collapsed |
| Depth intent | `c-sideways-never-hides` | An ordinary sideways drag never sends an item behind the row |
| Object proportion | `c-objects-read-at-scale` | Shelf objects are drawn near their real size relative to a book, and the art fills its declared box |
| Solid placement | `c-solid-never-inside-a-stack` | No standing book or stack may sit inside another's footprint on any layer (see note below) |
| Stack order | `c-stack-band-reorder`, `b-stack-band-reorder` | Dragging a band within its own stack reorders it, at the right index, both directions |

### The checks that came from real bugs

Every scenario above exists because a bug shipped past a green run. Each one
closes a specific blind spot in *how* the harness looked. It does not only close
a blind spot in what the harness asserted:

- **Micro-gestures** — every scenario used a ≥100 px drag, so a 3 px wobble that
  committed a new offset was never tested. A small press is now its own gesture.
- **Row stability** — the harness tracked the dragged book and ignored the other
  five. A row slide only shows in the *untouched* items, so compare their screen
  positions before and after.
- **Ghost fidelity** — geometry invariants ran after the drop and screenshots
  captured the final scene; the drag ghost exists only *mid-drag*. Read the live
  clone (and screenshot it) inside `onBeforeUp`.
- **Depth intent** — `c-depth-envelope` asked whether a gesture *can* change
  depth, not whether an innocent one *shouldn't*. A plain sideways drag is now
  an explicit negative case.
- **Object proportion** — every invariant asked whether an item was *legal*
  (inside the shelf, not overlapping). A skull at a fifth of a book's height is
  perfectly legal, so it passed. Proportion is checked against a real reference
  (a standing book in the same scene) and the art must fill its declared box
  rather than letterbox inside it.

The general rule: **assert the absence of a side effect, not only the presence
of the intended one.** "It moved where I dropped it" is compatible with "and the
whole shelf jumped."

A second rule, from the same round of bugs: **check the thing against its
reference, not against itself.** A size invariant that only says "it fits" will
happily bless a trinket; it has to say "it is the right size compared to a
book".

A third, from the placement and stack-order reports: **the layer is not the
footprint.** Depth (behind/board/front) is decoration for z-order and shading;
every book and stack still physically stands on the board, so their spans may
never intersect whatever the label says. The early checks only compared items on
the *same* depth, which is why a book could be dropped "in front" straight
through a stack. Compare the physical span, not the tag.

And a fourth, about state arrays: **index 0 is not always the bottom.** The
stack order is stored top-first while the DOM uses `column-reverse`, so an
insertion computed against DOM order lands in the middle. Each reorder check
asserts the state array directly, in both directions, because a one-directional
test passes happily while the mirror is broken.

*(Correction, after the reorder checks were themselves wrong: the stack array is
**bottom-first** — index 0 is the lowest band, `books[length-1]` is the top book,
which is what draws the cover. The original checks assumed the opposite and
asserted `o[0] === o[o.length-1]`, i.e. first equals last, which can never hold
after a real reorder, so they failed a working feature. Read the code that
consumes the array before writing an assertion about its direction.)*

A fifth: **make sure the gesture grabs the thing you think it grabs.** B's top
band has a toy car standing in front of it, so a drag from the band's centre
picked up the car and the stack never moved. A robust check resolves the
element under the grab point with `elementFromPoint` and steps sideways until it
is really on the target.

A sixth, from the "only a silhouette" report: **a clone inherits the parent's
positioning.** The drag ghost is a copy of the live element, and the live
element is absolutely positioned inside its group, so the copy carried
`left:49px` (candle) and `bottom:95px` (skull) into a bare fixed div and painted
outside its own box — up to 49 px right and 95 px up. The ghost looked fine in
every committed-scene assertion because it is gone by the time the drop is
inspected. Two consequences for checks:

- Compare **centres**, not bounding boxes. A frame is drawn with a small
  `rotate()` lean, so its bbox is legitimately ~2 px larger than its box; a
  bbox-equality check fails a correct ghost.
- The lift is part of the contract. On a 22–42 luminance case a near-black
  object held with `filter:none` is invisible except its rim, which is the same
  user-visible failure as the offset. Assert `filter` is not `none` mid-drag,
  and keep it a `drop-shadow` — an outline is a rectangle and reads as a stray
  selection box.

A seventh: **a long press is not a text gesture, but the browser thinks it is.**
Neither prototype declared `-webkit-touch-callout:none` nor cancelled
`contextmenu`/`selectstart`, so Android raised Copy / Select all over the shelf.
Headless Chromium **cannot** raise that callout, so "no selection in the DOM"
was already true before the fix and proves nothing. Assert the two mechanisms
instead: the declaration exists in the stylesheet (Chromium drops the property at
parse time, so it can never be read from computed style or `cssRules`), and a
dispatched `contextmenu`/`selectstart` comes back `defaultPrevented`.


### Scene invariants

The sweep runs after every scenario and every fuzz drag, independently of what
the gesture claimed to do. A violation is always a bug: the state is not a legal
scene.

| Variant | Checks |
|---|---|
| B | Used room ≤ 560 px; every group inside the shelf (±2 px); no two groups overlap |
| C | Every item inside 0..560; no overlap between items on the same depth (1 px gap); stack `w`/`h` match its books plus the 11 px cover and do not exceed the 264 px head; ids unique and a book is not both standing and stacked; an object's `on` names an existing stack |

Any violation is recorded as a separate `<scenario>/invariants` failure, and the
run resets the scene so later scenarios start clean.

### Outcome vocabulary

Each gesture is classified in `invariants.mjs`:

| Term | Meaning |
|---|---|
| `moved` | The dragged item ended somewhere else and the model accepted it |
| `refused` | The model said no (toast / `state.last` "no room"); the scene is unchanged |
| `dragDied` | The finger moved but the prototype saw nothing: `pointercancel`, detached targets, or fewer than 3 `pointermove` events |
| `noop` | Nothing changed and nothing explained it — suspicious, worth a look |
| `othersMoved` | Reported *alongside* `moved`: items the user never touched also changed position (C's repacking) |
| `depthFlipped` | (C) The dragged item changed depth plane; `UNINTENDED` when the gesture did not aim at a depth change. B's equivalent surprise is an unexpected `seqChanged` / `attachChanged` |
| `corrupt` | An invariant broke; the scene is no longer legal |

`depthFlipped` and `othersMoved` are fields on the classification result, not
mutually exclusive outcomes; a `moved` drop can also be `othersMoved`.
`corrupt` comes from the invariant sweep, not from the per-gesture classifier.

### Refusal rate

`refused / (refused + accepted)` over a grid of drops. It is **a property of the
model, not automatically a bug**: an honest-width shelf that is 94% full should
refuse most stack drops, and a free surface with no room should refuse a board
move. The number's job is to separate "the model says no" from "the input is
dead". A refusal with a visible reason (`no room`, a toast, HUD `x —`) is the
model working. A refusal with no reason, or a drop that silently does nothing, is
the input path failing. Read the `byPlan` / per-row breakdown in the report, not
just the percentage.

## Make a new prototype testable

The harness observes. It never edits the prototype. Everything
prototype-specific lives in an adapter in `targets.mjs`. Everything the adapter
needs comes from six things on the page. C (`window.__freeShelf`,
`free.html:2270`) and B (`window.__shelfDebug`, `ordered.html`) are the reference
implementations.

### The interface

1. **Read-only state hook.** A `window.__yourProto` getter returning a JSON-safe
   deep clone of the scene model. C's is `{ get state(), get size() }`. If a hook
   is impossible, the adapter can reconstruct state from the DOM (B does — its
   `drawShelf` renders 1:1 from state), but a hook is far more robust.
2. **Mid-drag debug hook.** A function returning the current plan/preview and
   refusal flag. This powers the promise checks and exact refusal accounting:
   B returns `{ plan, refused, previewTotal, … }`; C reads the `#dragHud` text
   (`x 123 · BOARD`, `x — · BOARD`, `→ "Title"`).
3. **Stable ids** in the DOM (`data-id`, `data-book-id`, `data-gid`) so
   before/after diffs track individual items.
4. **A reset button** with a stable selector (`#resetBtn`) returning the scene
   to a known initial state. Every deterministic scenario starts from reset.
5. **One root stage element** (`#stage`, `#shelf`) whose bounding rect is the
   scene origin. The scene is authored at a fixed size (here 560×264) and
   CSS-scaled; the adapter measures the scale from the live rect. Without a
   single measurable root, scene↔viewport conversion is guesswork.
6. **A machine-readable refusal signal**: toast text and/or `state.last`
   containing "no room", or an explicit `refused` flag in the debug hook.

### Add an adapter

In `targets.mjs`, add an object with `key`, `label`, `stageSel`,
`open/settle/reset/items/readState/dragDebug/toast`, register it in `TARGETS`,
and teach `resolveFrame` which file to open (it currently maps `"b"` to
`ordered.html` and everything else to `free.html`). Example shape:

```js
const D = {
  key: "d",
  label: "D — Your prototype (your.html)",
  stageSel: "#stage",
  async open(page, opts) { /* resolve frame, wait for ready, return geometry */ },
  async settle() { /* wait out the drop animation */ },
  async reset(frame) { /* click #resetBtn, settle */ },
  async items(frame, geom) { /* draggable elements with view + scene boxes */ },
  async readState(frame) { /* hook clone, toast, last */ },
  async dragDebug(frame) { /* mid-drag plan/preview or HUD */ },
  async toast(frame) { /* { shown, text } */ },
};

export const TARGETS = { b: B, c: C, d: D };
```

If the state shape differs, add classification and invariant functions in
`invariants.mjs` and branch in `run.mjs`/`fuzz.mjs`. `geometry()` currently
hard-codes `W: 560, H: 264` and `scale = rect.width / 560`; a prototype authored
at another scene width must change those constants or the conversion will be
wrong even though everything runs.

## Reading a failure

Read in this order; each step narrows the next.

1. **The `[FAIL]` line.** It names the outcome and usually the cause, e.g.
   `outcome=dragDied cancels=true` or `CONFIRMED BUG: … committed a phantom drop`.
2. **The report entry.** `reports/run-*.json` → the entry with that id: `detail`
   is the same line, `data` holds the invariants, notes, plan/HUD at release and
   the probe stream.
3. **The probe stream** (`data.stream` / `probeSummary.line`). It is the ordered
   event log the page actually received:

   | Signal | Means |
   |---|---|
   | `pointercancel` / `hasCancel` | The browser took the gesture; if state also changed, the prototype committed on cancel |
   | `lostpointercapture` | The capturing element was replaced or removed mid-drag |
   | `[DETACHED]` | The event hit a node no longer in the DOM — a re-render during the drag |
   | `moveCount < 3` | The page was starved of `pointermove`; the drag never got a chance |
   | `scrolled` / `scrollDelta` | The page scrolled under the finger (`touch-action` let it) |

4. **The screenshot** in `shots/`. The filename carries the scenario and profile,
   and a suffix says why it was taken: `-CORRUPT` (invariant sweep failed),
   `-CRASH` (the scenario threw), or `-hosted` (iframe). A failure with no
   screenshot crashed before the snapshot was taken.

A scenario crash is not a product failure: `scenario crashed: …` means the
harness could not perform the gesture (see the first pitfall). A check failure
with a clean event stream is a real model or UI failure.

## Known harness pitfalls

Found the hard way; check these before concluding the prototype is broken.

- **Aim points must exist.** A point built from an item's `view.*` fields is only
  valid if that item is in the current scene. If `items.find(...)` misses — the
  reset changed the scene, the item was consumed into a stack, or the element
  scrolled out of view — the coordinate is `undefined`/`NaN`, and CDP rejects
  the touch with `Protocol error (Input.dispatchTouchEvent): Invalid parameters`
  instead of a useful message. The same error appears for a point outside the
  viewport. Guard the lookup and assert the coordinate is finite and on-screen;
  entries in `reports/run-2026-12-04T20-33-39-947Z.json` show the shape of this
  crash.
- **Never edit the prototype from the harness.** Observation is injected with
  `addInitScript` (the probe lands in every frame, including the iframe); the
  prototype files are untouched. A test-only patch hidden in the harness tests a
  page the user will never run. If a hook is missing, add it to the prototype as
  its own dev tooling and document it.
- **HTTP, not `file://`.** The probe, the `index.html` iframe and browser scroll
  arbitration all behave differently from a file URL. The harness's base URL is
  an HTTP origin for a reason.
- **The static server must outlive the session context.** Start it with
  `setsid nohup … &` (command above); a foreground server is reaped when the
  context restarts and later runs fail at navigation. Check it with `curl`
  before blaming the harness.
- **The default base is a LAN address.** `http://192.168.31.221:8765` is a
  developer-machine default; pass `--base` or set `SHELF_PROTO_BASE` for a local
  checkout.
- **Re-measure after every scroll and reset.** `#caseFit` is scaled and the page
  may scroll between scenarios. Cached geometry puts every aim point in the
  wrong place; the runners call `remeasure()` before each scenario for this
  reason.
- **`--host` is phone-only, and `--input-note` does nothing.** The runner skips
  non-phone profiles in host mode. `--input-note` appears in the README's fuzz
  example but `fuzz.mjs` does not read it; `--profile desktop` is what selects
  the mouse.
- **Mouse cannot cancel or use two fingers.** `mouseDriver.cancel()` throws and
  `twoFingerScrollAttempt` requires the touch driver; those scenarios are
  phone-only by design. Do not add them to a desktop profile.
- **Fuzz deliberately ignores grips.** They are invisible on touch, so a real
  user cannot pick them; the reachability scenarios measure them instead.

When a scenario and the product disagree, decide which is right and say so in the
report. Do not tune the prototype to the harness, and do not turn a genuine
refusal into a pass by loosening the invariant.

## See also

- [shelf-object-art.md](shelf-object-art.md) — how the shelf objects are drawn:
  the flat-vector house style, why dark objects need measured contrast against a
  dark case, and why a traced silhouette can look like it has a hole in it.
