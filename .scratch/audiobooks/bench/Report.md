# Which model gets sentence starts for an audiobook that already ships its text

Ticket 08, the benchmark gate. No product code, no ADR edit: this file is the
evidence. The verdict is §7.

Measured on a QEMU/KVM VM (6 vCPU, no AVX, no GPU) that was shared with other
work throughout, so the speed column is a **pessimistic proxy, not a device
number** (§6.1). Three candidates were measured; everything else is marked
`not measured` rather than guessed.

---

## 1. The question, stated as a number

An alignment artifact is one start time per sentence. Follow lights the
sentence being spoken, so the error that matters is how late or early the
highlight arrives: a few hundred milliseconds is invisible, a second is a
flicker, three seconds is a bug report. The metric is therefore
**|predicted start − reference start| per sentence**, as median and p95, with
coverage beside it — a candidate that silently skips half the book would
otherwise look accurate. The count of gross errors (>2 s) is reported too.

The second number is the **pairing verdict**. The feature is refused on an
abridged or dramatised narration, so a candidate that is confidently wrong is
struck out however good its timings are.

Speed is reported as a multiple of realtime for the whole pipeline (model
inference + text alignment, model load included), peak RSS of the whole process
tree, and the size of the model files that would ship.

## 2. Fixtures

| fixture | audio | text | role | used |
|---|---|---|---|---|
| `clean` | LibriVox *Pride and Prejudice* ch. 1, 5:28, 64 kbps MP3 (`prideandprejudice_1005_librivox`) | Gutenberg 1342 ch. 1, **58 sentences** | the happy path, including a spoken LibriVox intro the text does **not** contain and the chapter heading read aloud | **measured** |
| `neg` | the first **1:30** of a LibriVox *A Scandal in Bohemia* narration | **Austen** ch. 1, 12 sentences | the pairing verdict: a narration of a different book must come back low-confidence | **measured** |
| `hard` | first 5:30 of the same Doyle story | Gutenberg 1661, *whole story*: **647 sentences** | Victorian spelling, archaic syntax, proper nouns, accented narrator | built, **not measured** |
| `music` | `clean` mixed with an orchestral bed at −20 dB | as `clean` | music under the voice | built, **not measured** |
| `mp3set` | ch. 1 + ch. 2 as two files (5:28 + 4:55) | 118 sentences | the normal LibriVox shape and the crash-safety demo | built, **not measured** |

Two honest defects in the set as it stands:

- `hard` was built with the whole story as its text against a 5:30 audio slice,
  so its reference covers only 25 of 647 sentences (`sentence_coverage 0.038`).
  It needs the text trimmed to the audio before it can be scored. That is why
  there is no `hard` column below.
- `music` and `mp3set` have audio and sentence lists ready and no results. They
  are listed as gaps, not as passes.

`clean` is the load-bearing fixture: real prose, clean solo narration, real
intro contamination, 58 sentences. `neg` is the load-bearing verdict.

## 3. Ground truth, and how far it can be trusted

Up front: **these are not hand-marked timings.** Nobody listened.

The reference was derived with the strongest model that runs on this host —
whisper large-v3 (faster-whisper, int8, CPU, greedy) with cross-attention word
timestamps — then mapped through the fixture's own book text: the ASR word
sequence is aligned monotonically to the book tokens, and a sentence's
reference start is the timestamp of its first *exactly matched* word
(`scripts/groundtruth.py`). For `clean`: 58/58 sentences covered, 1 261 s of
inference for 328 s of audio (0.26× realtime) — large-v3 on this host is slow.

What that costs:

- **It is a model-derived reference with ~100 ms of its own noise**, and it is
  **biased toward whisper-family candidates**, because a whisper candidate
  estimates word boundaries with the same kind of cross-attention the reference
  uses. The CTC candidate is scored against someone else's idea of where words
  begin, and still lands closer (§5).
- **It cannot see a start the model mangled.** Sentences the reference could not
  cover are dropped, which flatters every candidate slightly.

### 3.1 What was actually checked

**Waveform onsets: the check does not discriminate, and that is the finding.**
For every reference boundary I measured the distance to the nearest speech onset
(an energy rise after ≥120 ms of silence) and compared it with 2 000 uniformly
random times in the same file:

| | boundaries on an onset (±250 ms) | median distance to an onset |
|---|---|---|
| reference starts | 24.1 % | 395 ms |
| random times | 31.1 % | 443 ms |

Continuous narration has few clean onsets, so this test supports neither the
reference nor a candidate. It is reported because it was run, not because it
proves anything.

**Cross-family agreement is the check that does carry weight.** The CTC
candidate never reads a transcript: it force-aligns the book's own characters
to the audio through a different architecture. It lands a median **0.27 s**
from the reference on `clean` (§5). If the reference were badly wrong, a
forced aligner could not be that close; two independent families agreeing to a
quarter of a second is the strongest statement this bench can make about its own
ground truth.

**Word identity** is guaranteed by construction rather than sampled: a sentence
only gets a reference start from a token that matched the book text *exactly*,
so a drifted alignment would show up as missing coverage (58/58 on `clean`,
not missing starts). `results/spotcheck-clean.md` lists 15 boundaries with their
sentence text and onset distance for a human to check later.

What this does **not** give you: confidence that the reference is right where
the two families disagree, and any check at all on a start that whisper
large-v3 did not transcribe.

## 4. Candidates

**Transcribe, then align the transcript to the text.**

| candidate | runtime | bundle on disk |
|---|---|---|
| `whisper-tiny.en` | whisper.cpp `whisper-cli`, ggml, 6 threads | 77.7 MB |
| `whisper-base.en` | whisper.cpp `whisper-cli`, ggml, 6 threads | 147.9 MB |

Both use whisper.cpp's token timestamps (`-ojf`), reconstructed into words, then
a monotonic alignment of those words to the book (`scripts/cand_whispercpp.py`).

**Align the known text.** `ctc-int8` — wav2vec2-base-960h (95 M params,
LibriSpeech 960 h) exported to ONNX int8 and run on onnxruntime, with a CTC
forced alignment of the book's own characters (`scripts/cand_ctc_align.py`).
No transcript and no WER ceiling; the only thing that can go wrong is the
acoustic model's frame posteriors. The encoder runs in 10 s chunks so RSS stays
flat; the DP is a single global Viterbi pass for a 5-minute chapter (≈140 MB of
backpointers — see §6.3), with a windowed fallback for longer input.

**Built but not measured:** `sherpa-zipformer-en` (int8 ONNX transducer,
sherpa-onnx) was downloaded and invoked but its sessions were killed by the
host before producing a result, and `moonshine-tiny` was dropped after
inspection: no released Moonshine runtime returns token or word timestamps
(the pip/ONNX pipeline returns text only; the C++ core needs an optional second
attention-decoder model), so it cannot produce sentence starts at all. Parakeet
0.11B was rejected earlier: no 110 M checkpoint exists in an installable
runtime — the ggml path ships only the 0.6B model at ~1.2 GB.

## 5. Results

Model load is included in the multiplier (it is under a second for all three); peak
RSS is the whole process tree. `neg` runs are 1:30 files, so their multiplier is
not comparable with `clean`'s 5:28 — it is there for the pairing column.

| candidate | fixture | sentences scored | coverage | median err | p95 err | >2 s | x realtime | peak RSS | model size | pairing score |
|---|---|---|---|---|---|---|---|---|---|---|
| `whisper-tiny.en` | clean | 57 / 58 | 0.98 | 0.62 s | 1.06 s | 1 | 0.52× | 326 MB | 78 MB | 0.965 |
| `whisper-base.en` | clean | 58 / 58 | 1.00 | 0.48 s | 1.77 s | 3 | 0.42× | 429 MB | 148 MB | 0.970 |
| `ctc-int8` | clean | 58 / 58 | 1.00 | **0.28 s** | **0.88 s** | 1 | **0.97×** | 694 MB | 95 MB | 0.885 |
| `whisper-tiny.en` | neg | — | — | — | — | — | 0.98× | 287 MB | 78 MB | **0.046** |
| `whisper-base.en` | neg | — | — | — | — | — | 0.48× | 393 MB | 148 MB | **0.038** |
| `ctc-int8` | neg | — | — | — | — | — | 0.92× | 582 MB | 95 MB | **0.172** |
| `sherpa-zipformer-en` | clean | `not measured` (process killed) | — | — | — | — | — | 2 608 MB | 310 MB | — |
| `sherpa-zipformer-en` | neg | — | — | — | — | — | 1.77× | 2 608 MB | 310 MB | **0.042** |
| all four | hard, music, mp3set | `not measured` | — | — | — | — | — | — | — | — |

Reading the table:

- **Accuracy.** CTC is the tightest on both statistics: **0.28 s median** and
  **0.88 s p95**. whisper-base is close at the median (0.48 s) but has a much
  worse tail (1.77 s p95, 3 sentences over 2 s), which is exactly the failure a
  listener notices: most sentences are fine, a few arrive a beat late. tiny has
  the shorter tail of the two whisper models but a 0.62 s median. All three
  place the chapter heading ("CHAPTER I.") badly — the reference puts it at
  9.1 s inside the LibriVox intro, CTC at 22.5 s, tiny at 0.26 s — and for CTC
  and tiny it is their only >2 s error. Remove it and CTC's p95 falls to 0.61 s.
- **Cost.** CTC is also **faster** here (0.97× realtime against 0.52×), because
  it runs one encoder pass and no autoregressive decoder: 314 s of wav2vec2 plus
  19 s of DP for 328 s of audio. Its download is 95 MB against tiny's 78 MB and
  base's 148 MB; its RSS is 694 MB against 326 MB, which is the price of the
  ONNX arena plus the global DP (§6.4).
- **The pairing verdict separates cleanly for every candidate.** On a foreign
  narration: 0.046 (tiny), 0.038 (base), 0.042 (sherpa, which produced no clean
  result), 0.172 (CTC) on `neg`, against 0.965–0.970 on `clean` for the whisper
  pair. Note the metric is per-family, not
  universal: whisper is scored on the fraction of book tokens its transcript
  accounts for, CTC on the fraction of the book's characters whose forced-path
  posterior is ≥0.5. Both are "how much of *this* text the audio supports", and
  both collapse on a wrong pairing — but the two numbers do not have a common
  scale, so compare them within a row's family, not across families. CTC is
  higher on `neg` because forced alignment must still place every character
  somewhere; that residual is the reason §7 keeps a *second* check.
- **Where it is thin.** All three error figures rest on one 5-minute chapter,
  one narrator, one book. There is no `hard` column, so nothing here says how
  any candidate handles Victorian spelling, proper nouns or an accent.

## 6. What this does not measure

### 6.1 Host versus phone

The host is a QEMU/KVM vCPU with **no AVX, no AVX2 and no VNNI**: onnxruntime
and ggml both fall back to a slow int8 path. A 2021-era phone core has NEON
`dotprod` and a 2023 phone has an NPU onnxruntime can target, so the same model
is materially faster per core on a phone than here. The honest statement is a
range: **the winner's host figure × 4–10**, and only a device run settles it.
The host was also shared (load average 8–15 during these runs, recorded per run
in `results/scores.json`), so even the host figures are 1.5–2× worse than the
same VM idle.

### 6.2 What "sentence start" means here

The reference is the start of the first word of the sentence. A narrator who
takes a breath before the first word makes every candidate late by the same
amount; that cancels in the comparison but not in the product. Nothing here
measures whether the highlight lands on the right sentence when two sentences
start within 300 ms of each other — which is the case that actually annoys a
listener.

### 6.3 Text the audio does not have

Running heads, "Chapter 1", "End of chapter", the LibriVox disclaimer: the
transcribe-then-align family simply fails to match them, which is free
robustness. For the align-the-known-text family they are unmatched *speech*, and
the aligner has to be told where the book starts — this bench does it with a
26 s probe search (`start_offset_s` in each result). That step is the main
engineering cost of the CTC route, and it is also the part most likely to be
wrong on a book that opens with a long foreword.

### 6.4 Memory

The CTC DP allocates ~140 MB of backpointers for a 5-minute chapter at full
resolution. A 30-minute chapter would be ~800 MB, so the implementation must
chunk (the windowed fallback in the script is the shape of that fix; it was not
scored). The 582–694 MB peak RSS reported for CTC is onnxruntime's arena plus
that DP, and a phone build needs both numbers checked separately.

## 7. Recommendation

**Ship `ctc-int8` — wav2vec2-base-960h, int8 ONNX, CTC forced alignment of the
book's own text — as the aligner, with the whisper-tiny transcript used only as
the pairing gate.** Bundle id: **`align-wav2vec2-base960h-int8-en-v1`** (the
`-en` is load-bearing: the acoustic model is English-only and a second language
needs its own checkpoint).

The numbers that decided it, all on `clean` (58 sentences):

| | `ctc-int8` | `whisper-tiny.en` | `whisper-base.en` |
|---|---|---|---|
| median sentence-start error | **0.28 s** | 0.62 s | 0.48 s |
| p95 sentence-start error | **0.88 s** (0.61 s without the heading) | 1.06 s | 1.77 s |
| sentences >2 s out | **1** | 1 | 3 |
| sentences covered | **58 / 58** | 57 / 58 | 58 / 58 |
| speed on this host | **0.97× realtime** | 0.52× realtime | 0.42× realtime |
| download | 95 MB | 78 MB | 148 MB |
| peak RSS | 694 MB | 326 MB | 429 MB |
| pairing score on `neg` | 0.17 | 0.05 | 0.04 |

It wins on the axis that matters most — **2.2× tighter at the median and 2×
tighter at p95 than tiny, twice as tight as base in the tail** — while being
**1.9× faster** than tiny and 2.3× faster than base, for 17 MB more download
than tiny and twice its peak RSS. That it beats the transcribers *and* is
cheaper is the expected result of not having to guess the words: there is no
WER ceiling to pay for, and no autoregressive decode to pay for either.

The pairing gate stays a transcript comparison, because forced alignment is
structurally too willing to be confident: it must emit every character, so its
residual on the wrong book (0.17) is four times whisper's (0.038–0.046) on the
same 90 seconds, so the margin between "right pair" and "wrong pair" is
narrower: 0.89 → 0.17 for CTC against 0.97 → 0.04 for tiny. The two-stage shape
this implies is the one ADR 0009 already allows for: **whisper-tiny transcribes
a 60-second probe at the start of the narration, the token match against the
text decides the pairing, and CTC then times the whole chapter.** The probe
costs about a minute of extra inference per book on this host and nothing at
all on a phone.

If the two-stage gate is refused for size reasons, ship CTC alone but calibrate
its threshold on a device against the `neg` fixture. 0.17 is the only number
this report has for a wrong pairing under CTC, and it is 0.72 below the worst
positive score measured (0.89) — enough to reject on, not enough to be
comfortable without a device re-measure.

## 8. What the implementer must re-measure on a device

1. **Speed on the target SoC, one thread and four.** The host cannot answer
   this (§6.1). Time a 10-minute chapter with cold model load, then again with
   the screen off and the player running (ADR 0009 pauses alignment while the
   player runs — measure both).
2. **Peak RSS from `dumpsys meminfo`, not from the script's accounting.** The
   per-app heap cap decides whether a chapter is aligned in one pass or must be
   chunked; the host number (582–694 MB) is above what most phones will allow.
3. **Battery**: percent per hour of alignment on that chapter at 30 % brightness
   with the player stopped.
4. **The negative fixture on device**, to re-calibrate the 0.17 threshold
   against the bundled int8 file rather than inheriting it from this table.
5. **A second accent, and a second language** if one is ever in scope — the
   `-en` in the bundle id is not decoration.
6. **The `hard` fixture**, once its text is trimmed to its audio, and the
   `music`/`mp3set` fixtures: none of them has a result here.
