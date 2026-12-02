# The resampler: band-limit the audio the model hears

Date: 2026-12-02. Follow-up from `2026-12-02-encoder.md`. Host is the 6 vCPU
QEMU (SSE4.2, no VNNI). The real Book is *Ready Player One* (EPUB + one 15.7 h
44.1 kHz MP3). Alignment uses the full 10 s / 0.4 s encoder and three intra-op
threads.

## The bug

`AudioClip::at_16k` was linear interpolation for every ratio. A two-tap linear
filter has no stopband, so 44.1 kHz narration folded its 8–22 kHz content back
onto the formants before the model heard it. The clean fixture is 16 kHz and
bypassed the path, which is why the quality gate never saw it.

## The fix

`spine/src/align/resample.rs`: a Kaiser-windowed sinc (65 taps, beta 8, cutoff
0.95 of the lower Nyquist) evaluated once per reduced output phase and convolved
as a polyphase FIR. 44100/16000 reduces to 441/160, so the table is 160 rows of
65 f32. A rate whose exact phase count exceeds 4096 uses a 1024-row table and
the nearest phase; the position stays exact in f64, so nothing drifts. 16 kHz
input is returned untouched, which keeps the clean fixture bit-identical.

Cost: **0.233 s for 600 s of 44.1 kHz** (9.6 M output samples, 65 taps, four
independent accumulators so the compiler vectorises). A 12 kHz alias-rejection
test and a prime-rate fallback test are in the module.

## Measured on the real Book

Three consecutive ten-minute windows, ORT 1.32.0, same text extraction and the
same harness the shell uses. "Old" is the shipped linear resampler; "new" is the
sinc.

| | old linear | new sinc |
|---|---:|---:|
| probe confidence | 0.807 (343/425) | **0.822 (351/427)** |
| window 1 confident | 10/86 @0.154 | 11/86 @0.149 |
| anchor after window 1 | 0.00596 | **0.00687** |
| window 2 confident | **54/92 @0.545** | 41/90 @0.429 |
| anchor after window 2 | 0.00995 | 0.01072 |
| window 3 confident | **28/119 @0.241** | 11/123 @0.157 |
| total model work, 3 windows | 296.7 s | 309.9 s |

The probe got better, the first window got slightly better, and then the
trajectory lost 13 and 17 sentences. That is not the resampler's alignment: the
new audio's 11 confident sentences moved the anchor refinement to 0.00687
instead of 0.00596, and the next window's text slice moved with it. Pinning the
anchor to the old 0.00596 and keeping the new audio gives window 2 **53/92 at
0.549** (slice 0.01499..0.02775), against 54/92 at 0.545 before: the audio and
the aligner are equal-to-better, within one sentence.

So the resampler exposes the undamped median anchor refinement reported in the
encoder note: a 0.0009 move in the anchor costs 13 confident sentences. Damping
or clamping the refinement is a separate design change and was not folded into a
correctness fix.

Clean fixture (16 kHz, untouched): **57 kept, median 0.57 s, p95 1.16 s,
confidence 0.864, support 0.898** — identical to the old run, which is the
bypass's regression test.

Wrong pair (same narration against a *Pride and Prejudice* EPUB): **0.155
(66/427), refused** by the 0.45 floor (old: 0.153, 65/425). The floor still
separates the pair.

## Reproducing

```bash
# unit tests, including the 12 kHz alias rejection and 16 kHz bypass
cd spine
cargo test --release --lib resample

# ten-minute cost (ignored; allocates 26.5 M samples)
cargo test --release --lib ten_minutes_costs -- --ignored --nocapture
```
