# A full ten-minute alignment window fails in the matcher

Status: ready-for-human
Type: bug

## What happens

On a narration that is aligned in windows (`AlignmentSource::needs_windows`), a
window of the default `ALIGN_WINDOW_MS` (ten minutes) transcribes its audio and
then fails in the matching stage:

```
alignment window is too large (1078564643 cells)
```

The queue reports it as an ordinary failure, takes the item off the queue, and
`ensure_playhead` queues the same window again a few seconds later, because the
window cursor has not moved. On a phone that is minutes of the encoder per
attempt, repeating for as long as the listener stays in that window: it looks
like alignment that never finishes, and the Flip keeps showing a fresh
countdown.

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

## What a fix has to decide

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
