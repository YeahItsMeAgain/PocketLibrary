# Follow lights a sentence when it begins, never before

**Status: draft, not ratified.** Written on `feat/audiobooks` by an agent. The
project owner has not approved it and the device pass below has not been run.

The listener said the highlight was "still a bit early". Two plausible causes
were on the table — the map's timings, and the reader's clock — and measurement
ruled out both. Each confident sentence's `startMs` sits **median +40 ms after**
the waveform's own speech onset and is early by more than 20 ms in only 2 of 72
phrase matches; against the acoustic model's decode it is **median 0 ms, never
more than 20 ms early**. The playhead is the player's own live clock, and an
earlier change had already removed every forward guess. The text was early even
though the clock was right.

**The cause was the selection rule.** `sentenceAt` returned a chapter's *first*
sentence for *any* position before it, so that opening the page mid-pause still
landed on the words about to be spoken. That made the page sit on text the
narrator had not reached: **12.7 s at the book's opening** (the gap between the
chapter's audio start and its first confident sentence) and up to
`ALIGN_WINDOW_LEAD_MS` (30 s) at every later window. A second contributor is
granularity: a lit sentence is a median 6.3 s of text (p90 14.0 s, max 31.7 s),
so even a correct switch puts the reader ahead of the voice inside the sentence.

**`sentenceAt` now returns only a sentence that has begun, or nothing.** A
started sentence is still held through pauses and the tail, because being late
is only late; the next sentence is never lit before its own start. Opening the
reader during the silence before a map's first words still lands on those words
through `nearestSentenceAt`, which chooses a page and never lights it. Until the
first sentence begins, the page lights nothing at all.

This is the shipped rule elsewhere, not a local preference. The Audible Android
APK advances only when `playhead >= audioStartMs`, and its single predictive path
refuses to run if the lead would exceed **100 ms**; Readium pre-rolls 50 ms to
absorb its 4 Hz clock, foliate-js and Readest use 0 ms. The evidence and the
measurements are in [`docs/research/highlight-timing.md`](../research/highlight-timing.md).

**Refused: word-by-word highlight growth, for now.** It is the one mechanism that
can render text before the clock reaches it, because the silence between
sentences is credited to the current sentence and its words finish early; a
proportional interpolation inside a sentence was measured *worse* than holding it
(p90 5.3 s vs 3.7 s of text ahead). Growing words only when each word's own start
has been measured by the aligner is sound in principle — but it is unproven on a
device, it needs a new artifact field, and the sentence rule fixes the reported
symptom without it. The aligner's per-word path was explored and set aside; it is
not part of this decision.

**Costs and what a device pass must still show.** No schema change and no
re-alignment: old maps behave identically because the rule lives in the reader.
The cost is that a page opened during a long silence shows no highlight until the
voice starts, which is honest but visibly different. Unproved on the phone: the
felt sync at 1× and 1.5× with real output latency (Bluetooth versus wired), the
screen-off service, and whether a perceived remaining lead is constant (audio
output latency, a player concern) or growing (map drift). The host measurements
prove the rule, not the ear.
