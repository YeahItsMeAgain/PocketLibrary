# Why Follow was slow, wrong after a jump, and silent on long sentences

Date: 2026-12-05. Branch `feat/audiobooks`. Measured on the user's own EPUB and
recording with a harness that drives the real reader (`scripts/follow-harness.mjs`
plus `tests/e2e/follow-harness.spec.ts`), and against the acoustic model's own
greedy word times as ground truth.

## The map was not the problem

First ten minutes: median sentence error 0.00 s, worst 3.04 s (a greedy-decode
split artefact, unchanged before and after). So every symptom below is the
reader or the queue, not the aligner.

## 1. The highlight was capped at 80 characters

`findSentenceCfi` searched with `query: text.slice(0, 80)`. A search returns a
CFI for exactly the text it matched, so every sentence longer than 80 characters
was painted only up to character 80.

- 34.6% of the book's sentences are longer than 80 characters; in the first
  window it is 53% (42 of 79).
- "As famous as he was, … so the unwashed masses could shake their heads in
  envy…" is 160 characters. The words the listener named sit at characters
  80–130, so they were never highlighted at all: measured `painted=no` for the
  whole 17 s the sentence was spoken.

Fix: search the whole sentence first, then shorter prefixes (240/160/120/80/48)
as fallbacks, because extraction and the DOM can differ on a non-breaking space
or a stripped marker. Measured after: every sentence in the window paints full
length, and the 160-character sentence paints `painted=YES`.

## 2. Follow turned the page a tick late

The native service publishes its position once a second (`TICK_MS`), and the
reader read that number directly. A sentence that begins between two reports is
being spoken before the page can know about it.

Measured lag (audio ms between the map's sentence start and the paint):
median 730 ms, p90 940 ms, max 1 700 ms at 1x. At 1.5x one tick carries
1 500 ms of audio, so the same mechanism is half again as late.

Fix: `useSmoothedPosition` estimates the playhead between reports (last reported
position + wall time × rate, capped at two ticks, never across a pause or a
seek), and publishes only when the map's sentence changes so the reader does not
re-render four times a second. `tests/e2e/follow-smoothing.spec.ts` proves it:
with a boundary 200 ms after a report and no new report at all, the page moves
onto the next sentence, and the test fails without the estimate.

## 3. The first window buried the opening

The phone log: the first window was `33697..633697` for a listener at 63 697 ms.
`window_at` centres a window on the voice minus a 30 s lead, so an unmapped Book
whose opening is at 12.7 s got a map starting at 33.7 s. Follow was off for the
first half minute of the recording, which is exactly the reported "follow was off
during 'Everyone my age remembers…'".

Fix: `first_window_at` in `core/src/align.rs`. An unmapped unit starts at its
beginning whenever that window still reaches the listener; a listener already
deeper than one window keeps their own place, and the opening is covered later
by the contiguous extension. Unit-tested.

## What this does not fix

- A sentence is still the map's unit, so a 17 s sentence holds one highlight for
  17 s. Interpolating a highlight *inside* a sentence was measured and rejected:
  character-proportional interpolation has a p90 error of 5.3 s, worse than
  holding the sentence start (3.7 s).
- Real device behaviour (audio output, MIUI foreground service, screen off) is
  not reproducible on this host.
