# Alignment is on-device, in listening order, and reports failure as a verdict

**Superseded in part by [ADR 0016](0016-downloadable-model-packs.md).** The
passages below that describe how the aligner model is obtained — downloaded
beside the spine bundle, and, after the Hugging Face incident of 2026-11-30
(upstream republished the model and every pinned hash stopped matching),
vendored into the APK — are superseded: the bundle now ships as an immutable,
self-hosted, content-addressed downloadable pack, per ADR 0016. This note
marks those passages superseded; it does not rewrite them. Everything else
in this record stands: on-device alignment, scheduling in listening order,
the failure-as-verdict rule, and the measurements. ADR 0015 (dictionary)
is untouched by that change.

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


**Measured again for speed, 2026-12-02.** The encoder has been chunked since it
shipped, so the quadratic-attention hypothesis was already answered: a ten-minute
window is ~60 chunks of ~540 transformer frames, not 30,000 frames of global
attention. A sweep on the 5:28 fixture put the shipped 10 s chunk with 0.4 s of
context at 74.9 s on ORT 1.20.1 (0.228× realtime, three threads); 20 s was 1.5 %
slower, and 5 s with 0.2 s of context was 8 % faster and raised clean confidence
from 0.864 to 0.906. The faster settings were refused by the real Book: on three
consecutive *Ready Player One* windows, 5 s / 0.2 s fell from 54 of 92 confident
sentences in window 2 to 37 of 89 (10 s / 0.2 s: 39 of 90), and window 3 from 28
of 119 to 12. A 0.2 s overlap moves the first window's anchor refinement by
0.0009 of the book, and the next window locks onto the wrong text slice; the
overlap is load-bearing while the anchor feedback stands. The control run
reproduced the baseline exactly (54 of 92 at 0.545), so the regression is the
change, not the fixture.

Static quantisation was the other candidate, because XNNPACK cannot take the
dynamically quantised graph. A QDQ and a QOperator model were built from the
float weights with calibration; both are slower than the shipped graph on the
CPU (2.60 s and 3.12 s per 10 s against 1.92 s), and XNNPACK is 1.9–3× slower
again on the host. They are not shipped. The QDQ graph remains the artefact
NNAPI needs, and NNAPI is in the 1.20.0 AAR; it must be measured on a device.
QNN is not in that AAR.

Transformer truncation was measured and refused: 11 layers is 6 % faster with a
2 % confidence loss and a new bundle id that would invalidate every artifact;
10 layers is 1.4× on the encoder in isolation but collapses on the real Book
(2 of 94 sentences in window 2); 8 and 6 layers produce no usable posteriors at
all.

The one large, quality-neutral win is the runtime: ORT 1.32.0 runs the same graph
24 % faster than 1.20.1 on this host (1.46 s against 1.92 s per 10 s), and the
real-Book and wrong-pair results are unchanged (54 of 92 at 0.545; 0.153 against
the 0.45 floor). Its arm64 library is 13.7 MB compressed against 6.3 MB, and the
app ships it twice, so the APK grows about 15 MB. That is a product decision, not
a free upgrade, and it needs a device run; versions 1.21–1.28 were measured and
are no faster than 1.20, so it is 1.32 or nothing. Four encoder threads is 15 %
faster than three on 1.32 with identical sentence starts, but only 5 % on the
shipped 1.20.1 for 21 % more CPU; the cap stays three on the runtime that ships.

`ALIGN_WINDOW_WALL_RATE` stays 1.0. The shipped-runtime, three-thread host rate
is 0.21–0.22×, so the estimate is still about 4.5× the host rate — the same
allowance for a phone core in the idle class. An fp32 export of the same model
takes 1.93 s per 10 s on 1.20.1 against 1.92 s for the int8 graph: the host has
no VNNI, so the integer kernels are no faster than fp32 here, and the conv/FFN
split is what the kernels give rather than a hardware ceiling. Host kernel and
EP wins therefore need re-checking on ARM (int8 dotprod changes the balance);
FLOP reductions are the measurements that transfer. Without a smaller model or a
device execution provider there is no further on-host win to take. The quality
gate still includes the real Book and the wrong pair, and both are unchanged.

**Heard properly, 2026-12-02.** `AudioClip::at_16k` was linear interpolation
for every ratio. A two-tap linear filter has no stopband, so a 44.1 kHz
narration folded its 8–22 kHz content back onto the formants before the model
heard it — the audio bug behind "I think it doesn't hear good". It is now a
Kaiser-windowed sinc in `spine/src/align/resample.rs` (65 taps, 0.95 of the
lower Nyquist, one phase row per reduced output step, 160 rows for 44.1→16).
Ten minutes of 44.1 kHz costs 0.233 s; 16 kHz input is returned untouched, and
the clean fixture's gate is bit-identical (57 kept, median 0.57 s, p95 1.16 s,
confidence 0.864, support 0.898).

On *Ready Player One* the probe improved from 0.807 (343/425) to 0.822
(351/427). Window 2 with the old anchor held fixed went from 54/92 at 0.545 to
53/92 at 0.549, so the audio and the aligner are equal-to-better. The normal
trajectory is worse — 41/90 in window 2 and 11/123 in window 3 — because the
new audio's first window moved the anchor refinement from 0.00596 to 0.00687,
and the next text slice moved with it. That is the undamped median refinement
reported here before, not the resampler: a 0.0009 move in the anchor costs 13
confident sentences. Damping or clamping the refinement is a separate design
change and was not folded into a correctness fix. The wrong pair is still
refused: 0.155 against the 0.45 floor (old 0.153).

**Runtime 1.32, 2026-12-02.** The `ort` crate is already the latest
(`2.0.0-rc.15`); its bindings now enable `api-31` to match the runtime instead
of the oldest C API. The Android AAR moves to `onnxruntime-android-1.32.0`,
arm64 member 36,307,784 bytes, SHA-256 `cdb41e8b…`, pinned in
`scripts/stage-spine-android-assets.sh` and `src-tauri/src/spine_assets.rs`
(the fallback cache is `spine-ort-v2`). The same graph runs 1.46 s per 10 s
against 1.92 s on 1.20.1 (24 %), and the old-audio real-Book results were
identical between the two runtimes (54/92 at 0.545 and 28/119 in window 3). The library deflates to 13.7 MB
against 6.3 MB; the app ships it twice, so the APK grows 14.9 MB. A phone must
confirm the ARM speed (this host has no VNNI), thermals and startup; 1.21–1.28
were not faster, so it is 1.32 or nothing. `ALIGN_WINDOW_WALL_RATE` stays 1.0:
the host rate is now ~0.16×, so the estimate is ~6× the host rate, deliberately
pessimistic until a device shows the ARM gain.

**Settled the anchor, 2026-12-02.** The anchor is set once by the first
completed window and refined by a damped residual after that. The probe's
opening is not a mapping: on *Ready Player One* it lands in the advance praise
at 0.00442 while chapter one is at 0.00596, because the narrator opens with a
publisher's announcement. The first window measures its local offset against
that anchor (0.00245); composing the two gives 0.00687, and **half** of that
step gives 0.00564 — 57 of 91 at 0.580 in window 2, against 41 of 90 at 0.429 on
the merged tip and 53 of 92 at 0.549 with the anchor pinned. Halving the first
step also halves its sensitivity to encoder noise: the 0.2 s chunk change that
moved the old first step by 0.0009 now moves it by 0.00045.

Every later window refines by the residual against the anchor it was given
(`text - proportional - anchor`), not against a fresh proportional estimate.
The median is damped by half, weighted by support (32 confident sentences is
full weight), and capped at a fortieth of the window's own text, about a
sentence or two. A confirmed anchor needs a quarter of the window's text placed
confidently before it may move; a window under a tenth never moves it, and a
residual beyond the probe's search is refused. Window 2 moved 0.00564 → 0.00532
and window 3 placed 21 of 105 at 0.240, the same confidence as the pinned 28 of
119 at 0.241, instead of 11 of 123 at 0.157. The anchor no longer creeps: it
settles towards the measured local offset in steps of at most a few hundredths
of a percent.

`ALIGN_PROBE_VERSION` is 4 so an artifact carrying an anchor the old double
count had already crept is re-probed without discarding completed chapters;
the remaining windows use the reset anchor. The cost is one three-minute probe
per incomplete Book after the upgrade.

**Window edges, 2026-12-02.** Follow's `aligned_at` is true only inside
`[first - 1 s, last)` of the covering window, and the artifact kept only the
longest contiguous run of confident sentences. On *Ready Player One* that run
was a short prefix: 5 of 86 sentences in window 1, 29 of 91 in window 2 and 10
of 105 in window 3, although 11, 57 and 21 sentences respectively clear the 0.45
floor. The entry therefore left 372.6 s, 335.9 s and 331.5 s of its audio
uncovered at the end, and the gap from one entry's last sentence to the next
entry's first was 361.7 s and 512.2 s, with 64 and 55 sentences unplaced between
them. The aligner was not dropping the audio: it placed text across the window,
and a single low-confidence sentence ended the run.

The artifact now keeps every confident in-window sentence, trimmed to the first
and last (`spine::align::kept_window_sentences`), and the entry's confidence is
their mean. On the same windows the entry spans 18.9–584.0 s, 20.1–600.0 s and
1.8–585.8 s, the tail is 16.1/0.0/14.2 s, and the boundary dead zone is 5.2 s
and 0.8 s in the probe's overlap layout. The queue extends from the entry's last
sentence rather than the window's audio end (`core::align::extension_cursor`),
so its own layout leaves a 40.0 s gap, a 39.0 s dead zone, where the old map
left 361.7 s. `AlignmentArtifact::chapter_at` prefers the covering entry whose
sentence span contains the position, so the finished window cannot shadow a
re-covered tail; the TypeScript `chapterAt` and `sentenceAt` still need the same
preference. Overlapping windows are absorbed by
`core::align_queue::covered_window` before a second alignment. The kept counts,
anchor trajectory and clean fixture are unchanged. The measurements, raw lines
and the exact rules are in
[`../../.scratch/align/2026-12-02-window-continuity.md`](../../.scratch/align/2026-12-02-window-continuity.md).

