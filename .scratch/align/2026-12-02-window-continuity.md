# Follow has a dead zone at every window edge, and it is the run policy

Date: 2026-12-02. Branch `fix/window-continuity`, tip `646e51f` plus the probe
instrumentation below. Host: 6 vCPU QEMU, ONNX Runtime 1.32.0, three encoder
threads, the vendored int8 bundle. Real Book: *Ready Player One* (EPUB + one
15.7 h 44.1 kHz MP3), probe version 4, the same three consecutive ten-minute
windows as `2026-12-02-anchor.md`.

## What was measured

The probe now prints, for each window, the entry the artifact will actually
store (`align_service::matched_run`: the longest contiguous run of confident,
in-window sentences), the span of *all* confident sentences, each contiguous
run, the audio the entry leaves uncovered at each end, and the gap to the next
window's first entry sentence. The `book #` numbers are global sentence indices;
the earlier probe printed slice-relative numbers because it measured a cloned
slice, so those are recomputed from the same runs with a borrowed slice.

Run:

```bash
cd core
ALIGN_PROBE_EPUB=... ALIGN_PROBE_MP3=... ALIGN_PROBE_ALIGN=1 \
ALIGN_PROBE_WINDOWS=3 ALIGN_PROBE_RUNS=1 ALIGN_MODELS_DIR=... \
cargo test --release --test align_probe -- --ignored --nocapture
```

### The three windows

| | audio window | text slice | sentences | confident | artifact entry (longest run) | entry audio (book ms) | entry text | lead | tail |
|---|---|---|---:|---:|---|---|---|---:|---:|
| w1 | 0..600000 | 0.00442..0.01611 | 86 | 11 | 5 sentences, book #44..#48 | 155909..227450 | 0.00570..0.00630 | 155.9 s | 372.6 s |
| w2 | 570000..1170000 | 0.01468..0.02743 | 91 | 57 | 29 sentences, book #113..#141 | 590140..834142 | 0.01468..0.01874 | 20.1 s | 335.9 s |
| w3 | 1170000..1770000 | 0.02498..0.03774 | 105 | 21 | 10 sentences, book #197..#206 | 1347331..1438551 | 0.02666..0.02785 | 177.3 s | 331.5 s |

Raw lines (w1 from the probe-anchor run, w2 and w3 from the pinned-anchor runs
that reproduced the same entry spans):

```text
=== window 1 (10 min) ===
audio 0..600000 ms (600.0 s), text 0.00442..0.01611 of the book, 86 sentences, anchor 0.00442 (support 351)
  confidence 0.149, 11/86 sentences confident, 153.6 s of model work
  text support 0.190, placed 32 sentences from 18 s to 594 s of the audio
  confident (all): 11 sentence(s) slice #2..#29 (book #42..#69), first [18937..] at 18.94 s (text 0.00443), last [..583956] at 541.05..583.96 s (text 0.00895)
  confident runs: #2..#2(1) 19..133s, #4..#8(5) 156..227s, #16..#17(2) 271..292s, #20..#20(1) 341..345s, #22..#22(1) 364..395s, #29..#29(1) 541..584s
  entry: 5 sentence(s) slice #4..#8 (book #44..#48), first [155909..161981 ms] at 155.91 s (text 0.00570), last [210336..227450 ms] at 210.34..227.45 s (text 0.00617..0.00630)
  uncovered audio: lead 155.9 s of 600.0076 s before the first entry sentence, tail 372.6 s after the last

=== window 2 (10 min) ===
audio 570000..1170000 ms (600.0 s), text 0.01468..0.02743 of the book, 91 sentences, anchor 0.00564 (support 11)
  confidence 0.580, 57/91 sentences confident, 196.9 s of model work
  text support 0.615, placed 59 sentences from 20 s to 583 s of the audio
  confident (all): 57 sentence(s) slice #0..#59 (book #113..#172), first [590140..] at 20.14 s (text 0.01467), last [..1170007] at 583.23..600.01 s (text 0.02290)
  confident runs: #0..#28(29) 20..264s, #30..#48(19) 267..438s, #51..#59(9) 478..600s
  entry: 29 sentence(s) slice #0..#28 (book #113..#141), first [590140..603747 ms] at 20.14 s (text 0.01467), last [826006..834142 ms] at 256.01..264.14 s (text 0.01865..0.01874)
  uncovered audio: lead 20.1 s of 600.00653 s before the first entry sentence, tail 335.9 s after the last

=== window 3 (10 min) ===
audio 1170000..1770000 ms (600.0 s), text 0.02498..0.03774 of the book, 105 sentences, anchor 0.00532 (support 57)
  confidence 0.240, 21/105 sentences confident, 207.0 s of model work
  text support 0.247, placed 48 sentences from 2 s to 591 s of the audio
  confident (all): 21 sentence(s) slice #0..#45 (book #183..#228), first [1171804..] at 1.80 s (text 0.02498), last [..1755798] at 568.38..585.80 s (text 0.03060)
  confident runs: #0..#0(1) 2..19s, #2..#2(1) 33..43s, #7..#9(3) 104..111s, #12..#12(1) 130..140s, #14..#23(10) 177..269s, #25..#25(1) 299..309s, #36..#37(2) 483..509s, #40..#40(1) 533..548s, #45..#45(1) 568..586s
  entry: 10 sentence(s) slice #14..#23 (book #197..#206), first [1347331..1363563 ms] at 177.33 s (text 0.02666), last [1427589..1438551 ms] at 257.59..268.55 s (text 0.02778..0.02785)
  uncovered audio: lead 177.3 s of 600.00653 s before the first entry sentence, tail 331.5 s after the last
```

### The boundary

`chapter_at` returns the first entry in `chapters` order whose
`[start_ms, start_ms + duration_ms)` contains the position. Windows are sorted
by `index`, which is the window start, so the earlier window wins any overlap;
at an exact boundary `prev.end == next.start` the earlier entry's end is
exclusive and the next entry wins.

| boundary | previous entry last end | next entry first start | audio gap | text sentences between | Follow dead zone |
|---|---:|---:|---:|---:|---:|
| w1 -> w2 | 227450 | 590140 | 362.7 s | 64 (book #48 -> #113) | **361.7 s** |
| w2 -> w3 | 834142 | 1347331 | 513.2 s | 55 (book #141 -> #197) | **512.2 s** |

The dead zone is `next.first.start - 1 s - previous.last.end`: Follow requires
`position >= first - 1 s` and `position < last` of the covering entry, so the
stretch after `last` and before the next `first - 1 s` is covered by an entry
that refuses to follow. On the real Book that is 6 minutes at the first
boundary and 8.5 minutes at the second, not a frame or two.

## Why it happens

The aligner is not dropping the audio. It places text across the window: 32 of
86, 59 of 91 and 48 of 105 sentences have a start above 0.05. The *artifact*
keeps only the longest contiguous run of sentences above 0.45, and a single
sentence below the floor ends that run and discards every confident sentence
after it.

- w2 has 57 confident sentences in three runs: 29 (20..264 s), 19 (267..438 s)
  and 9 (478..600 s). The breaks are one or two sentences, not a wrong slice.
  Keeping only the first run throws away 28 confident sentences and ends the
  map at 264 s of a 600 s window.
- w3 has 21 confident sentences, but they are mostly isolated: 1, 1, 3, 1,
  10, 1, 2, 1, 1. The longest run is 10 in the middle, so the entry opens
  177 s in and closes 269 s in.
- w1 is the weakest window (11 of 86) because its audio opens with the
  publisher's announcement; its confident sentences are scattered, and the
  longest run is only 5.

The tail is therefore not the narration running past the text, and it is not
anchor drift: the next window's first confident sentence is late (20 s for w2,
177 s for w3) because of the anchored text margin and, for w3, a held anchor
that the window could not move. But both are secondary. The first-order cause
is the longest-run selection: the window's confident extent already reaches the
edge (w2's last confident ends at 600.01 s, w3's at 585.80 s, w1's at 583.96 s).

### If the entry kept every confident sentence

| | first confident | last confident end | lead | tail | boundary to next (dead zone) |
|---|---:|---:|---:|---:|---:|
| w1 | 18.94 s | 583.96 s | 18.9 s | 16.1 s | 6.2 s (5.2 s) to w2 |
| w2 | 20.14 s | 600.01 s | 20.1 s | 0.0 s | 1.8 s (0.8 s) to w3 |
| w3 | 1.80 s | 585.80 s | 1.8 s | 14.2 s | -- |

The probe's w2 starts 30 s before w1 ends, which flatters the w1 -> w2 row by
30 s. With the queue's contiguous windows (w2 at 600000) the same 20 s lead
would leave about 36 s there, still two orders of magnitude below 362 s, and
the queue rule below removes it.

## The smallest correct rules

1. **Keep the confident span, not the longest run.** In
   `align_service::matched_run`, keep every sentence satisfying the existing
   predicate (`confidence >= 0.45 && end_s > start_s && start_s <
   window_seconds`), trimmed to the first and last such sentence, instead of
   keeping only the longest contiguous run. Keep the "at least 2" failure
   check. This is the whole of the measured fix: it takes the entry tail from
   372.6/335.9/331.5 s to 16.1/0.0/14.2 s and the boundary dead zone from
   361.7/512.2 s to 5.2/0.8 s on these windows. It does not change the
   aligner, the confidences or the verdict, so the clean gate and wrong pair
   are unchanged by construction.

2. **Extend from the last confident sentence, not the audio end.** After a
   window completes, set the Book's window cursor to the completed entry's
   `sentences.last().end_ms`, falling back to `window.end_ms()` when the entry
   has no sentences, clamped to `[window.start_ms + 1, window.end_ms()]`. The
   next extension starts there and re-covers any residual tail. Do this only
   with rule 1 in place: with the current longest-run policy it would advance
   a ten-minute window by about four minutes and multiply the alignment work.

3. **An overlap must not be shadowed by the finished window.** Rule 2 makes
   the next window start before the previous entry's declared `duration_ms`
   ends. `chapter_at`/`chapterAt` must then choose the covering entry whose
   aligned span `[first - 1 s, last)` contains the position (falling back to
   the latest start), or the previous entry must have its `duration_ms`
   trimmed to the new window's start when the new entry is written. With the
   current first-match rule the previous entry wins the overlap and its dead
   tail survives the re-alignment.

4. **Do not align the same audio twice.** The phone log shows
   `window 2672..602672` followed by `window 0..600000` for the same Book and
   almost the same text (`0.00442..0.01616` against `0.00442..0.01611`). Both
   were written. `chapters` sorts by `index`, so the 0 ms entry wins
   `[0, 600000)` and the 2672 ms entry wins only `[600000, 602672)`. The two
   sentence sets do not agree: the 0 ms window has 11 confident sentences and a
   5-sentence longest run, the 2672 ms window has 8 and a 2-sentence run.
   The duplicate cannot help: the better entry shadows the other for the whole
   overlap, the later entry's last confident ends at 144.5 s, and its only
   unique 2.672 s of audio has no aligned sentence. It is one full window
   (253.7 s of model work here) thrown away. Before queuing, treat a window
   whose start is inside a completed entry as already covered, and trim a
   partly covered window to its uncovered edge rather than aligning it whole.

## What was not changed

No core or spine production code is changed. The aligner's confidence is the
right signal; the loss is in which confident sentences the artifact keeps. The
fix belongs in `src-tauri/src/align_service.rs` (rules 1 and 2), the queue's
cursor (rule 2) and `src/reader/follow.ts`'s `chapterAt` if rule 3 is taken
instead of trimming. These are another agent's files; the exact rules are
above.

## Gates

- Clean fixture (`bench/fixtures/audio/clean.wav`, `align_quality`): 57 kept,
  median 0.57 s, p95 1.16 s, confidence 0.864, text support 0.898. Unchanged,
  as expected: no aligner change.
- Wrong pair (*Ready Player One* narration against the full *Pride and
  Prejudice* text): 0.155 (66/427), refused by the 0.45 floor. Project
  Gutenberg's download endpoint was down, so the EPUB was rebuilt from the
  Gutenberg text (`pp.txt` → one XHTML spine item); it reproduces the recorded
  full-book score exactly. The aligner is unchanged, so the pairing path is
  unchanged.
- `./scripts/check.sh fast` with the continuity target directory: **passed**
  every stage (TypeScript, Unit, Docs, Contract, Structure, Guards, Web build,
  Playwright 575 s, Rust test core 482 s, Android patch check). The shared
  debug target had filled the volume mid-run; `./scripts/clean.sh --shared`
  removed 33.8 GB of build output first. Only build output was removed.

## What still needs a phone

- One completed window's wall time with the all-confident entry, to confirm the
  entry write and the anchor residual are unchanged in cost.
- A boundary crossing at normal playback: the page should move through the
  last confident sentence, hold for at most the residual lead, and pick up the
  next window without the `ahead` / `pending` stall. The duplicate-window case
  should not happen after the dedupe rule.
