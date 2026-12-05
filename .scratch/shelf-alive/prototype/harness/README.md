# Prototype interaction harness

Reusable test harness for **drag-heavy HTML prototypes**. It drives them the way
the real user does — a phone-shaped viewport, real touch events through CDP,
over HTTP — and answers the questions mouse-only testing cannot:

- Does the drag survive **touch** semantics (implicit pointer capture,
  `pointercancel`, scroll takeover, `touch-action`)?
- Where do drops **refuse**, and how often (refusal rate)?
- Does the item land **where the preview promised**?
- Does one drag silently move **other** items, flip **depth**, or corrupt the
  scene (invariants)?

Built for `.scratch/shelf-alive/prototype` (variants B `ordered.html` and
C `free.html`) but target-agnostic: a new prototype only needs an adapter in
`targets.mjs` (interface below).

## Requirements

- The repo's installed Playwright (`playwright-core` from the repo
  `node_modules` — no new dependencies).
- The prototype served over HTTP (test like the user, not `file://`):

  ```bash
  setsid nohup python3 -m http.server 8765 --bind 0.0.0.0 \
    --directory .scratch/shelf-alive/prototype \
    > /tmp/opencode/shelf-proto-server.log 2>&1 &
  ```

  Default base URL: `http://192.168.31.221:8765` (override with `--base` or
  `SHELF_PROTO_BASE`).

## Run

**Use Bun.** The harness is plain ESM with no Node-only APIs, and Bun runs it
directly (`bun run.mjs`, `bun fuzz.mjs`) with no build step. Install it with
`curl -fsSL https://bun.sh/install | bash` if `bun --version` fails.

Bun is not a speed hack on its own — measured, a full matrix is ~130 s under
either runtime. The wall clock is the cost of *realistic pacing*, not the
runtime: every CDP pointer move costs ~16 ms (measured with no page logic at
all) and a 700 ms drag dispatches ~45 of them. Bun still matters for the
day-to-day loop (startup, no config, one binary), so prefer it, but do not
expect the runtime swap to make a matrix fast.

### Two pacing switches

```bash
# Realistic, authoritative. Use this before you believe a result.
bun run.mjs --variant c --profile phone

# Iterating on layout: ~25-35% faster, IDENTICAL outcomes (verified).
# Divides every sleep inside a gesture. 1 is realistic; lower is faster.
SHELF_PROTO_TIME_SCALE=0.5 bun run.mjs --variant c --profile phone
```

`SHELF_PROTO_STEP_MS` (default 16 = 60Hz, one pointer event per frame) exists
but **do not raise it for anything you intend to believe**: at 40 ms the same
seed produces different outcomes (27 moved instead of 24, and an unintended
depth flip appears). A coarser path is a *different test*, not a faster one.
Keep it at 16 and re-run the interesting scenarios at `TIME_SCALE=1` before
trusting a pass.


From the repo root (or anywhere — the scripts are plain Node ESM):

```bash
cd .scratch/shelf-alive/prototype/harness

# Deterministic scenario matrix (both variants, desktop mouse + phone touch)
node run.mjs

# Useful slices
node run.mjs --variant b --profile phone          # B on the phone only
node run.mjs --variant c --profile phone --host   # C inside the index.html iframe
node run.mjs --only refusal-grid                  # filter scenarios by id substring
HARNESS_VERBOSE=1 node run.mjs --only c-depth-envelope   # print scenario data blobs

# Fuzz: N random realistic drags, invariants after each, refusal rate
node fuzz.mjs --variant b --n 40 --seed 7
node fuzz.mjs --variant c --n 40 --seed 7
node fuzz.mjs --variant both --profile desktop --input-note   # mouse comparison
node fuzz.mjs --variant c --n 40 --seed 7 --reset-each        # reset between drags
```

Outputs:

- console: `[PASS]/[FAIL]/[INFO]` per check, fuzz per-drag trace lines;
- `reports/run-*.json`, `reports/fuzz-*.json`: full machine-readable results
  (probe event streams, plan/HUD at release, state diffs, per-row data);
- `shots/*.png`: screenshot on every FAIL, plus `evidence: true` scenarios
  (refusal grids, depth envelope, cancel-commit, repack teleport).

## Files

| File | Purpose |
|---|---|
| `gestures.mjs` | Gesture primitives over two drivers: CDP touch (`Input.dispatchTouchEvent`, `pointerType:"touch"`, real finger radius/force) and Playwright mouse. `tap`, `slowDrag` (eased, wobble + gaussian jitter, release settle), `fastFling`, `dragWithPause`, `dragChangeDirection`, `longPressThenDrag`, `twoFingerScrollAttempt`, `dragThenForceCancel`. Every gesture takes viewport px and supports an `onBeforeUp` hook to read the prototype's live preview. |
| `probe.mjs` | Injected (via `addInitScript`, never by editing the prototype) recorder of the raw input event stream: pointer/touch events with `pointerType`, target, **`isConnected`** (detects events hitting detached DOM), `lost/gotpointercapture`, `pointercancel`, scroll takeovers. `summarizeProbe` condenses a gesture into a diagnosis line. |
| `targets.mjs` | Per-prototype adapters (B and C). Open (direct or via `index.html` iframe), measure stage geometry **including the CSS `scale()` factor**, enumerate draggable items with scene+viewport boxes, read committed state, click reset, read the mid-drag debug hook and toasts. |
| `invariants.mjs` | Scene legality + outcome classification. C: bounds, zero same-depth overlaps, stack integrity (w/h vs books, head limit), id uniqueness, `cDiff`/`cClassify`, HUD promise check. B: shelf capacity, groups inside shelf, no group overlap, book/seq diff, `bClassify`, dev-panel promise check (`bPromiseCheck`). Shared outcome vocabulary: `moved / refused / dragDied / noop / othersMoved / depthFlipped / corrupt`. |
| `run.mjs` | Deterministic scenario matrix: `desktop-mouse-900x1000` and `phone-touch-390x844` (`hasTouch`, `isMobile`, `deviceScaleFactor:3`), direct URL and `--host` iframe mode. |
| `fuzz.mjs` | Randomized play sessions: weighted item picks (invisible grips excluded — a user cannot find them), random gesture type, 60% cross-shelf / 25% local / 15% off-shelf targets, realistic wobble. Invariants after every drag; recovery by reload on corruption. |
| `session.mjs` | Browser/context profiles, console+pageerror capture, screenshots, reporting. |

## Interface a future prototype must expose

The harness never edits prototypes; it observes them. To make a new prototype
testable, give it:

1. **A read-only state hook** on `window`, returning a JSON-safe deep clone of
   the scene model (C's `window.__freeShelf = { get state() {...}, get size() {...} }`
   is the reference, `free.html:2270`). If a hook is impossible, the adapter can
   reconstruct state from the DOM (that is what B does — `drawShelf` renders
   1:1 from state), but a hook is far more robust.
2. **A mid-drag debug hook** (optional but strongly recommended): something
   like B's `window.__shelfDebug()` returning the current plan/preview and
   refusal flag, or C's drag HUD text. This is what powers "the item ends
   where the preview promised" and exact refusal accounting.
3. **Stable ids** in the DOM (`data-id` / `data-book-id` / `data-gid`) so
   before/after diffs can track individual items.
4. **A reset button** with a stable selector (`#resetBtn`) returning the scene
   to a known initial state.
5. **A single root element** representing the play surface (`#stage`, `#shelf`)
   whose bounding rect defines scene coordinates; the scene is authored in
   fixed units (here 560×264) and CSS-transform-scaled to fit — the adapter
   measures the scale from the live rect.
6. A visible, machine-readable **refusal signal** (toast text and/or a
   `state.last` string starting with "no room").

Then add an adapter object to `targets.mjs` (`open/settle/reset/items/
readState/dragDebug/toast` + `stageSel`) and, if the state shape differs,
invariant functions in `invariants.mjs`.

## Interpreting results

- **`mouse-passing is not touch-passing`**: always run the phone profile. The
  event stream in the JSON report (`probeSummary.line`) shows exactly what the
  page received — `pointercancel`, `lostpointercapture`, and events with
  `[DETACHED]` targets are the classic touch killers.
- **Refusal rate** is a property of the model, not automatically a bug: an
  honest-width shelf that is 94% full *should* refuse most stack drops. The
  number's job is to tell "the model says no" from "the input is dead".
- **`othersMoved`** (C packing) and **unintended `depthFlipped`** are
  user-visible surprises even when every invariant still holds.
- Any `corrupt`/invariant violation is always a bug — screenshots land in
  `shots/` and the fuzz run reloads and continues.
