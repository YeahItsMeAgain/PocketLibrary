# The chapter heading is not ten seconds late

Status: closed
Type: finding

## What was reported

An A/B on the clean 5:28 fixture (LibriVox *Pride and Prejudice*, chapter 1)
measured sentence 0, `CHAPTER I.`, **10.6 s late** in both matchers, against
`results/gt/clean.json` (`start: 9.14`). That looked like `locate_start` starting
the chapter after the narrator's spoken title. It is not.

## What the fixture actually says

The wav2vec2-base-960h model's own greedy decode of the opening, with the frame
time of each word (the aligner's encoder, 20 ms frames), is unambiguous:

```
   0.26 CHAPTER
   0.84 ONE
   1.40 OF
   1.60 PRIDE
   2.12 AND
   2.30 PREJUDICE
   3.77 THIS
   4.13 IS
   4.25 A
   4.33 LIPERBOX
   4.97 REPORTING
   6.25 ALL
   7.74 IN
   7.82 THE
   7.94 PUBLIC
   8.34 DOMAIN
   9.50 FOR
   9.64 MORE
   9.86 INFORMATION
  12.03 PLEASE
  12.39 VISIT
  12.99 LIPRIVAT
  15.57 RECORDING
  16.13 BY
  16.44 ELIZABETH
  16.92 CLOT
  18.70 PRIDE
  19.18 AND
  19.34 PREJUDICE
  20.42 BY
  20.66 JANE
  21.15 AUSTIN
  22.55 CHAPTER
  23.07 ONE
  25.29 IT
  25.43 IS
  25.57 A
  25.67 TRUTH
```

There are two spoken titles before the prose: "Chapter One of Pride and
Prejudice" at 0.26 (the item's title announcement), then the LibriVox
disclaimer, the reader's name, the book title, and finally **"Chapter One" at
22.55 s**, immediately before the first sentence at 25.29 s.

`locate_start` finds the first substantial sentence ("It is a truth...") and
starts two seconds before it, at **22.5 s** — which is where the narrator says
"Chapter One". Measured against the audio, the heading is placed 0.05 s early.
The 13.4 s "error" is the gap between the placement and the reference.

## Why the reference is wrong

`results/gt/clean.json` is model-derived (`scripts/groundtruth.py`): whisper
large-v3 with word timestamps, monotonically mapped to the book's tokens. For
this fixture large-v3 emits `CHAPTER I.` starting at **8.18 s**, inside the
LibriVox disclaimer, and skips the disclaimer, the reader's name and the book
title entirely. The reference start of 9.14 s comes from that misplaced word.
Every candidate is therefore scored against a heading the narrator did not say
at that point; whisper-tiny "wins" that sentence (0.26 s) only because its
transcript also hallucinated a heading near the start of the file.

The rest of the reference is sound: sentence 1's reference is 24.38 s and the
aligner places it at 25.24 s (the model's greedy decode has "IT" at 25.29 s).

## Verdict

No matcher change. The heading is already placed where it is spoken; moving the
located start backwards would trade a correct placement for a worse one. The
5:28 fixture's heading should be excluded from the sentence-error metric, or its
reference corrected to the second spoken "Chapter One" at 22.55 s, before the
"heading late" number is used to justify anything.

## Reproducing

The greedy decode is the host bench's diagnostic (removed after the
investigation; add it back as an ignored test in `spine/src/align/bench.rs` and
call `CtcAligner::encode`):

```bash
ALIGN_MODELS_DIR=/tmp/opencode/align-models \
ALIGN_BENCH_AUDIO=.../bench/fixtures/audio/clean.wav \
ALIGN_BENCH_SECONDS=30 \
cargo test --release --manifest-path spine/Cargo.toml --lib -- \
  --ignored align_lead_transcript --nocapture
```

The accuracy run against the unchanged matcher:

```bash
ALIGN_BENCH_GT=results/gt/clean.json \
cargo test --release --manifest-path spine/Cargo.toml --lib -- \
  --ignored align_quality --nocapture
# kept (confidence >= 0.45): 57 sentences, median 0.57 s, p95 1.16 s
# worst: sentence 0 error 13.40 s (at 22.5 s, confidence 0.87)
```
