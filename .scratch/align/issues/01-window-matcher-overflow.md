# A full ten-minute alignment window fails in the matcher

Status: resolved
Type: bug

## What happens

On a narration that is aligned in windows (`AlignmentSource::needs_windows`), a
window of the default `ALIGN_WINDOW_MS` (ten minutes) transcribes its audio and
then fails in the matching stage:

```
alignment window is too large (1078564643 cells)
```

The queue reports it as an ordinary failure and takes the item off the queue.
The window cursor has already moved past it, so `ensure_playhead` does not ask
for it again during the session: the map simply has a ten-minute hole there,
and the ten minutes of transcribing are paid and thrown away. It is retried
only after a restart (the cursor maps are in memory) or after a seek back into
the gap — each time at full cost, and each time failing the same way. That is
what made it read as "alignment never gets anywhere": every attempt looked like
progress and left nothing behind.

## Why

`forced_alignment` (`spine/src/align.rs`) splits into a global Viterbi path
(capped at `GLOBAL_MAX_CELLS`, 60 M cells) and, above that, a coarse pass plus
20 s windows. The coarse pass is not covered by a cell budget:

```rust
let stride = COARSE_STRIDE.min(((frames as f32) / (1.3 * ids.len() as f32)).max(1.0) as usize);
```

so `coarse_frames * states` may reach `viterbi`'s own 400 M cap — and past it,
`viterbi` bails instead of degrading.

For a window, the shell hands the matcher `text_window(..., 0.5)`: the window's
own text plus half a window on each side, i.e. **twice** the text that is
spoken. With narration at a normal ~15 characters per second and a ten-minute
window, `ids ≈ 22 000` and `frames ≈ 30 000`, the stride expression evaluates to
1, and the coarse table is `frames * (2 * ids + 1)` ≈ 1.1 G cells. Above about
`ids ≈ frames / 2.6` the stride is 1 and the pass no longer fits; below it, the
coarse pass runs and allocates up to ~340 MB of backpointers on a five-minute
chapter. Both ends are wrong on a phone: the ten-minute window always fails, and
the case that succeeds allocates hundreds of megabytes in the process the
400 MB free-memory guard was meant to protect.

## Reproduced on the host

`cargo test --release --lib -- --ignored align_dp_budget` with a six-hundred
second window of LibriVox narration (Sherlock Holmes, "A Scandal in Bohemia"):

```
== matching budget ==
audio 600 s, 29941 frames
text x1:  9005 ids,  539 M cells, 0.84 s, ok (last start 599.9 s)
text x2: 18011 ids, 1079 M cells, 0.00 s, FAILED: alignment window is too large (1078564643 cells)
```

`x2` is the width `text_window`'s 0.5 margin produces for the same window.

## Answer

Fixed by walking the window instead of guiding it globally
(`spine/src/align/window.rs`). When the guided table would not fit the 60 M-cell
budget, the window is aligned in 20 s pieces: each piece starts where the
previous one stopped reading, is offered at most one label per frame, and uses
an open-ended Viterbi so it can stop where the text stops fitting rather than
being forced to emit text the narrator has not reached. Labels the walk never
heard are interpolated and keep a low posterior, so the artifact does not claim
them.

Measured on the real fifteen-hour MP3, window 0 of 600 s (29 941 frames):

| text width | full grid | path | table | matching |
|---|---|---|---|---|
| 12 518 ids | 750 M cells | windowed | 3 M cells | 0.14 s |
| 25 037 ids | 1 499 M cells | windowed | 3 M cells | 0.15 s |

On the 5:28 clean fixture the walk keeps 53 sentences above the 0.45 floor
against the guided pass's 49, with the same median (0.57 s) and a better p95
(1.13 s against 2.21 s). The guided path's 367 MB table is gone from every
case that used it.

## What a fix had to decide

1. Give the coarse pass a cell budget of its own and make the fallback work: a
   stride large enough to fit leaves fewer coarse frames than there are labels,
   so the guide has to come from somewhere else — a diagonal (banded) coarse
   pass in blocks, or dropping the global pass for a sequential windowed DP that
   anchors each 20 s window on the previous one.
2. Decide whether the window's text margin should be a fraction of the window at
   all. It is what makes the slice twice the spoken text, and it buys rate
   tolerance the fine windows then have to recover from.

Do not change `ALIGN_CONFIDENCE_THRESHOLD` or the artifact shape to paper over
this: the failure is a capacity bug in the matcher, not a confidence question.

Related: the estimate shown while a window runs (`ALIGN_WINDOW_WALL_RATE`) is
separate and was corrected on 2026-12-01; it was never the reason a window
failed.

## Anchor drift (follow-up, 2026-12-02)

The anchor learns where the narration's words start and refines it after each
window from the median offset of the sentences it placed confidently. On Ready
Player One the refined value creeps upward instead of settling:

| window | anchor before | anchor after | confident |
|---|---|---|---|
| 1 | 0.00442 | 0.00596 | 10/86 |
| 2 | 0.00596 | 0.00995 | 54/92 |
| 3 | 0.00995 | 0.01498 | 28/119 |

The refinement adds the window's offset from the *proportional* estimate to the
anchor, but the window's slice was already shifted by the anchor in force, so
part of the offset is counted twice. Measuring the offset relative to the
applied mapping instead was tried and regressed: window 1 has only ten confident
sentences (its audio opens with an announcement), and its median then pulls the
anchor the wrong way (0.00442 -> 0.00155, window 2 down to 7/94).

The fix is to do both: measure the offset relative to the mapping in force, and
require stronger support (a quarter of the window's sentences rather than a
tenth) before a window may move the anchor — accepting that a first window with
an announcement refines nothing. That needs its own three-window measurement on
this Book before it ships.

## Resolution (2026-12-02)

Residual refinement alone was not enough: the first window has no better
mapping than the probe's anchor to measure against, and its thin median points
the wrong way. The shipped rule (see `2026-12-02-anchor.md`) sets the anchor
once from the first completed window — the probe's opening plus that window's
local offset, at half the step — and then refines by the residual against the
mapping in force, damped, support-weighted and capped at a paragraph.

Three windows on *Ready Player One*: window 2 went from 41/90 @0.429 to 57/91
@0.580 (pinned comparison 53/92 @0.549), window 3 from 11/123 @0.157 to 21/105
@0.240 (pinned 28/119 @0.241), and the anchor trajectory was
0.00442 → 0.00564 → 0.00532 → held. The quarter-support gate is what held
window 3: 21 of 105 is 20 %, so it did not move the map.
