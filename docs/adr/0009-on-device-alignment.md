# Alignment is on-device, in listening order, and reports failure as a verdict

The text following the voice is the feature that makes one Position worth
having, and it needs a map from the narration's timings to the book's sentences.
Three ways to get one were considered and one was refused outright.

**Refused: a hosted transcription service.** It would be minutes rather than
hours, and it would upload whole books — every one of them, not just a cover.
That is a larger version of the trade ADR 0005 already refused for spines, and
it fails the same two tests: it puts an API key in a local-first reader and stops
working offline.

**Chosen: an on-device aligner** that produces a per-narration artifact: one
entry per sentence with a start, an end and a confidence, plus a whole-book
confidence. It is keyed by the text's content hash, the narration's identity and
the aligner's model bundle id, exactly as a spine artifact is keyed — so a new
model bundle or a new edition invalidates it honestly instead of being ignored.
It is written atomically, and a job that dies mid-book resumes from the last
completed chapter rather than starting again.

**Scheduling is part of the design.** Alignment of a ten-hour book is tens of
minutes to a couple of hours on a phone, depending on the model, so the queue
runs in **listening order**: the chapter being listened to is aligned first, then
the ones ahead, then the rest, and jumping chapters moves the work with the
listener. It is one worker, it pauses while the player is running, and it is
visible — a quiet chip, in the same family as the spine queue's.

**Failure is a verdict, not a fallback.** Some pairs cannot align: an abridged or
dramatised narration, a different translation, text that is not words. The
aligner measures its own confidence, and low confidence is reported as *"this
narration does not match this text"* — a statement about the pair that the user
can act on by unpairing — rather than silently folding into approximate
following. Until a book is aligned, Follow is off and the reader says so; there
is no estimate in the happy path. When the pairing is right, this is the
difference between a feature that is trusted and one that is quietly wrong.

The model is deliberately **not** named here. The candidates split into
transcribe-then-align (Whisper tiny/base, Moonshine, Parakeet, Zipformer) and
align-the-known-text (a wav2vec2/HuBERT CTC acoustic model against the EPUB's own
words, which is cheaper because nothing has to be guessed), and choosing between
them is a measurement, not an argument. The benchmark is a gate: speed on the
target device, median and 95th-percentile sentence-start error against
hand-marked ground truth, peak memory and download size, and a **negative
fixture** — a narration of a different book — that must come back with low
confidence. No model ships until it clears that, and whatever wins keeps the
same narrow `align(audio, text) -> timings + confidence` seam behind it.

Consequences: a second model download beside the 41 MB spine bundle, a cache
with its own cap and eviction, an alignment queue that must be crash-safe, and a
device pass for both speed and battery. The payoff is that a phone can answer
"where in this book am I" without a network or an account.

**Measured, 2026-11-29.** The gate picked a CTC aligner over transcription:
`wav2vec2-base-960h`, int8 ONNX, force-aligned against the book's own text
(bundle id `align-wav2vec2-base960h-int8-en-v1`). On the clean fixture it put
58 of 58 sentence starts within a median 0.28 s (p95 0.88 s) at 0.97× realtime,
beating whisper-tiny.en (0.62 s / 1.06 s, 0.52×) and whisper-base.en (0.48 s /
1.77 s, 0.42×) for a 95 MB download and 694 MB peak host RSS. The pairing verdict
is a separate, cheaper question: CTC must place every character, so its forced
score stays high on a wrong book (0.17 against 0.04 for the Whisper candidates).
The shipped probe therefore decodes the opening minute greedily with the same
CTC encoder and compares that transcript with the book's words; it keeps one
model download instead of two, and the verdict threshold is re-calibrated on
device. Caveat carried forward: this rests on one five-minute chapter with a
model-derived reference, and the hard, music and MP3-set fixtures were built but
never measured; the device re-measure list stands.

**Corrected, 2026-12-01.** A real right pair was condemned: *Ready Player One*,
one 15.7-hour MP3 and its EPUB. The transcript was clean ("this is one random
house audio presents ready player one … chapter one"), so the model and the
decode were fine. The EPUB opens with advance-praise pages, copyright and a
dedication that the narrator never reads, so chapter one begins at 0.54% of the
text while the proportional estimate for the first three minutes ends at 0.32%.
The probe compared the transcript with those unread words and divided by *their*
count: 55/447 = 0.12, below the 0.45 floor, and the verdict became terminal.

The probe now treats the caller's text as a search region. `probe_text_span`
widens the estimate by 5% of the book either side (front matter and wrong
chapter marks), and the probe scores the best text window whose length is what
it heard, dividing by the *heard* words. On this Book that is 343/425 = 0.81; the
same transcript against *Pride and Prejudice* scores 0.15 at best, so the 0.45
floor still separates the pair. The harness that measured it is
`core/tests/align_probe.rs` (ignored; run it with `ALIGN_PROBE_EPUB`,
`ALIGN_PROBE_MP3` and `ALIGN_MODELS_DIR`). The lesson is kept as a rule: a probe
that must not lie about a wrong pair also must not divide by text the narrator
was never going to read.

**Re-measured for speed, 2026-12-01.** Three seconds of work per second of audio
was describing a pipeline with one encoder thread, not the model. The same int8
bundle on a six-core host, over the 5:28 clean fixture, took 249 s on one thread
and 66 s on three (0.76x and 0.20x realtime) with the same sentence starts — 58
of 58, median error 0.57 s, p95 2.53 s, confidence 0.718. A ten-minute window of
real narration encoded in 441 s on one thread and 181 s on three, measured with
the host itself loaded, so both are pessimistic in the same direction; four
threads was no better than three. The worker's threads inherit the idle
scheduling class, so the two extra only take cores the interface is not using;
the encoder now asks for `cores - 2` threads capped at three. The displayed wait
is one second of work per second of audio, five times the measured host rate,
because a phone core is a few times slower and the window runs in the idle class
under a thumb. That is still an allowance rather than a measurement: the next
step is to time one completed window on a device and show the measured rate for
the windows after it.

**Anchored, 2026-12-01.** A window's text was chosen by a proportional estimate,
which assumes the words and the voice start together. *Ready Player One* does
not: its EPUB opens with advance-praise pages and copyright, so chapter one is
at 0.54% of the text while the estimate for the first three minutes ends at
0.42%. The pairing probe already finds those words — it has to, to score the
pair — so it now reports where they are, and the pair keeps that anchor with its
verdict. An anchored window starts at measured words and keeps only a tenth of
a window of margin either side, because the half-window margin exists to cover
an estimate nothing had checked; measured, it would only put minutes of unread
text in front of the first sentence for the matcher to place.

The anchor belongs to one unit's opening and is ignored for any other unit, so
a folder set cannot inherit it by accident. A completed window refines it: the
sentences it placed confidently pair a text fraction with an audio time, and the
median residual moves the anchor, so an offset that drifts over fifteen hours —
a skipped note, an index, a chapter heading the narrator omits — is corrected
rather than compounding. Three confident sentences are the minimum, and a
residual larger than the probe's own search width is refused: that is a window
that matched the wrong text, not a Book that moved.

Measured on the real Book, three consecutive ten-minute windows, before and
after: window 2 went from 7 of 165 sentences confident to 54 of 92 (confidence
0.101 to 0.545), window 3 from under 20% to 28 of 119, and window 1 stayed poor
(10 of 86) because its audio opens with a publisher's announcement that no text
matches. The wrong pair is unaffected: the same narration against *Pride and
Prejudice* scores 0.153 and is refused by the 0.45 floor. The anchor is the
probe's own measurement, so front matter cannot become the anchor: the window
the probe keeps is the one that covers the most *heard* words, and a page nobody
read covers none of them.

