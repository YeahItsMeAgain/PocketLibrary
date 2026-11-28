# Spine text removal

**Status: shipped in 0.1.21; superseded in 0.1.22 by the chroma-ring
pre-ranker and paper board (`.scratch/spine-rerank/spec.md`).** This file is the
0.1.21 evidence record: pipeline version 3, policy version 3. 0.1.22 is version
4 and rebuilds once more.

## Symptom

The Art spine for *Ready Player One* (UK Arrow stacks jacket, ISBN
9780099560432) showed the cover's own hollow title slices (`EA`, `AY`, `ONE`)
under the app's rendered title. The US red jacket showed `RE / LA / ON`. The
requirement from the first report: **remove the text and regenerate the art;
keep the cover art; never fall back to Cloth.**

## Mechanism (confirmed)

1. **The mask detector saw a different cover than the OCR pass.** The engine
   built its mask detector with `limit_type = "min"` at 960, which upscales a
   600x900 cover to 960x1440. DBNet's probability over the display title at
   that scale is near zero. OCR uses `"max"`, where the same title reads
   `REA`/`PLAYER`. The mask was empty over the title (4.4% total, only quotes
   and the badge).
2. **The crop route accepted that empty mask as proof of cleanliness.**
   `pick_text_free_crop` kept any window with mask coverage <= 0.002, so every
   column through the title qualified. The chosen 148x670 window literally
   read `EA / AY / ONE`.
3. **QA could not see letter fragments.** `decide("crop")` only failed on
   residual OCR or a flat spine; `clean()` discarded one-character hits, and a
   52 px column through 150 px hollow glyphs is not a recognisable text line.
4. **A full-cover multi-scale mask is not enough.** The union covers 50% (UK)
   to 68% (US red) of the cover. Full-cover MI-GAN over that area hallucinates
   the jacket (it invented a hooded figure where the crane was on the UK cover,
   and a flat red field on the US red cover). Removal must happen where the
   spine is actually painted.

## Fix (shipped)

- **Multi-scale mask, `"max"` semantics** (`spine/src/mask.rs`):
  `MASK_SCALES = [320, 480, 640, 960]`, `limit_type = "max"` at each scale,
  probability maps unioned by per-pixel maximum, thresholded at the detector's
  own `0.18`. This is the same `"max"` semantics the OCR pass uses. The 960 map
  is reused for the reported boxes, so the pipeline pays for four detector
  inferences, not five.
- **Full line boxes, not shrunken blobs:** each connected text component is
  grown to its line box (0.38 x height vertically, 0.06 x length horizontally),
  then closed (r=6), holes filled, and dilated (r=3). DBNet predicts a shrunken
  region; without this the top/bottom strokes of a 170 px display word survive.
- **Fast path unchanged:** a zero-mask-coverage crop whose final strip has no
  text is still painted directly (Collector after the mask fix, Whisper Man,
  I Am Pilgrim, the movie tie-in, Hound).
- **Repaired-window route:** when no clean column exists, the best two
  spine-aspect windows are repaired individually. The window's local mask is
  dilated by 6 more px, then flat-fill + MI-GAN inpaint that window only; the
  rest of the jacket is never touched. Up to 2 attempts, widening the same mask.
  If a window is <2% masked, it is accepted as-is (no needless MI-GAN blur).
- **Final-strip gate, `spine/src/qa.rs`:** DBNet probability and PP-OCR on the
  final 52x236 strip (at 4x). The gate is OCR-first; a probability-only backstop
  fires above 15% of pixels over 0.18 **and** mean >0.10. Textured non-text art
  (fingerprint 10%, weapon line art 12%) is not treated as text; the RPO `AY`
  and needful `K` are caught by the recogniser. `clean()` now keeps one
  confident character (conf >= 0.60), which was the old blind spot.
- **No Cloth fallback:** a `fallback` verdict from the QA gate is converted to
  `review` when the cleaned window still has structure. Cloth remains only for
  unreadable/broken input.
- **Quality flag:** `masked_flat_pct` measures the share of masked pixels with
  local 9x9 luma std < 3.5; >70% on a substantial (~15% crop) reconstruction is
  reported as a possible plastered block (review, not fallback).
- **All-type jacket rule:** an all-lettering jacket becomes a clean flat strip
  from its own dominant ground colour, with no MI-GAN and no blob. The rule is
  three measured conditions (all 60%): full-cover mask coverage, mask share of
  the repaired window, and flatness of the ground between the letters. The US
  red *Ready Player One* measures 67.96% cover mask, 70.06% window mask and
  66.09% flat ground; it samples `#ec1a38`. The next-most typographic jacket
  (UK RPO) is 50.65% / 30.74% / 3.6%, so the rule does not fire there. The
  "~90% of the jacket" visual impression is not what the detector measures: the
  US jacket's red ground is 32% of its pixels. The run json records the colour,
  all three measurements and all three thresholds under
  `final.flat_ground`. The verdict stays `review` because the strip is a ground,
  not preserved art; it paints.

## Regeneration

- `SPINE_PIPELINE_VERSION` 2 -> 3 (`core/src/spine_strip.rs`): every existing
  `artifact.json` is ignored, so the launch repair sees no shelf-eligible strip
  and queues every book once.
- `SPINE_POLICY_VERSION` 2 -> 3 (`core/src/spine_queue.rs`): any persisted
  attention row from the old gate gets its automatic attempts back.
- The launch repair (`backfill_once`) is unconditional per launch, not per
  bundle, so the queue is populated even though `backfill.json` is already
  marked done for `spine-v1`.

## Evidence (host, 600x900 normalised jackets)

`evidence/table.json` / `table.csv` are generated from the two batches.
`baseline` is the shipped 0.1.20 pipeline; `final` is this branch. Routes are the
run.json spellings.

| Book | 0.1.20 route/verdict | 0.1.20 mask | 0.1.20 total | 0.1.21 route/verdict | 0.1.21 mask | window mask | 0.1.21 strip | final mean / >0.18 | OCR | total |
|---|---|---:|---:|---|---:|---:|---|---:|---|---:|
| The Collector | inpaint / review | 42.2% | 5.36s | inpaint / pass | 27.1% | 13.0% | repaired-window | 0.000 / 0.00% | — | 5.98s |
| The Whisper Man | crop / pass | 17.1% | 2.83s | crop / pass | 17.2% | 0.2% | text-free-crop | 0.000 / 0.00% | — | 3.03s |
| Needful Things | inpaint / review | 18.9% | 5.29s | inpaint / pass | 20.7% | 6.3% | repaired-window | 0.041 / 4.30% | — | 5.13s |
| I Am Pilgrim | inpaint / pass | 32.3% | 5.47s | crop / pass | 25.3% | 0.0% | text-free-crop | 0.097 / 9.95% | — | 1.80s |
| The Shadow Friend | inpaint / review | 46.5% | 6.84s | inpaint / pass | 37.8% | 14.1% | repaired-window | 0.000 / 0.00% | — | 4.78s |
| Everyone in My Family… | crop / pass | 30.6% | 2.19s | inpaint / review | 31.7% | 0.8% | repaired-window | 0.120 / 12.47% | — | 1.92s |
| Ready Player One (UK) | crop / pass | 4.3% | 2.22s | inpaint / review | 50.7% | 30.7% | repaired-window | 0.000 / 0.00% | — | 3.63s |
| Ready Player One (US red) | crop / pass | 27.8% | 2.18s | inpaint / review | 68.0% | 70.1% | flat-ground | 0.000 / 0.00% | — | 1.63s |
| Ready Player One (movie) | crop / pass | 26.2% | 2.33s | crop / pass | 18.6% | 0.0% | text-free-crop | 0.000 / 0.00% | — | 1.83s |
| Hound of the Baskervilles | crop / pass | 7.9% | 3.58s | crop / pass | 7.8% | 0.0% | text-free-crop | 0.000 / 0.00% | — | 2.43s |
| Rock Paper Scissors | inpaint / review | 44.1% | 6.61s | inpaint / pass | 34.0% | 12.5% | repaired-window | 0.000 / 0.00% | — | 5.49s |

The host was shared and under load (load average ~15) during both batches, so
the absolute seconds are indicative, not a device budget. The relative picture:
the window repair is the extra cost on the books that need it (RPO UK +1.4s over
the wrong crop it replaced); the all-type rule makes the US red jacket *faster*
than 0.1.20 because it skips MI-GAN. The four detector passes are 0.5-1.4s on
the host, not the dominant cost, so the conditional "extra scales only when the
first pass leaves no clean window" optimisation was not added: a 960-only first
pass is exactly the condition that produced the original `AY` failure.

The probability metric is a detector response, not legibility: fingerprint,
brick and weapon art score higher than a clean strip while containing no words.
The 52x236 gate alone also misses display fragments (the I Am Pilgrim `M` scores
0.0%); the mask/crop change is the primary defence.

## Accepted result: RPO UK's small blob

The repaired window leaves one small orange MI-GAN blob (visible at 6x; roughly
10x20 px at shelf scale) — no words, but not photographic. The user accepted
this. It is the only repaired-window artifact in the approved set.
`evidence/rpo-uk-spine-2x.png` is the exact 104x472 strip.

## Rejected: the second repair pass

After the first pass left the blob, three variants were tested on the same
window `[383,0,87,396]` (work 480x720):

- **Variant A — same window, second MI-GAN pass.** DBNet re-detection at 1x, 2x,
  3x and 4x found **0 boxes** and probability 0.000 over the blob, so the blob
  is not text to the detector. A colour/close heuristic (warm component,
  interior, lower half of the window) isolated it. The second pass (mask
  dilated 10 px, MI-GAN on the window) turned the bright teardrop into a
  **flat orange rounded patch**; the dark ring and the object remain. It smears
  / re-synthesises the blob rather than removing it, and the flat patch is
  arguably a new artifact. A wider mask (22 px) re-created the bright teardrop.
- **Variant B — next-best window.** All 24 candidates were repaired and scored
  for residual warm-artifact area. Candidates 19, 21 and 23 scored zero;
  window `[279,0,87,396]` (the bus/climber column) is clean: 0.0% text
  probability, 0 OCR, and reads as crane/bus art. The full scan took
  **40.76 s** (24 repairs, ~1.65 s each), about 6.2x the first pass.
- **Variant C — B then A.** The winner has no residual blob, so the second pass
  is a no-op; running it would only risk blurring a clean window.

Timing (host, single cold run, same `runtime_s.total` basis):

| Run | Total | Extra pass |
|---|---:|---:|
| Shipped 0.1.20 | 2.16 s | — |
| Prototype first pass | 6.56 s | — |
| Prototype + second pass (A) | 9.26 s | +2.70 s (29% of total, 41% over first pass) |
| Variant B scan (24 windows) | 40.76 s | ~6.2x first pass |

**Neither the second pass nor the 24-window scan ships.** Variant B was the
visual winner but needs a better pre-ranker before it is affordable; Variant A
smears. The accepted blob stands.

## Risks

- The all-type rule samples one flat colour. A jacket whose ground is a gradient
  or a photograph with >60% lettering would get a flat average, not the ground
  texture. The rule only fires on the measured 60/60/60 triple; the US red
  jacket is the only approved cover that does.
- The repaired-window route can leave a small non-photographic blob (the
  accepted RPO UK case). A future pre-ranker could find a cleaner window, but
  the 24-window scan is too slow for the phone budget.
- Four detector passes cost more than the old one-pass box mask. They are not
  the dominant cost on the host, but a low-end phone will feel them; the
  conditional skip was rejected because a 960-only mask is the original bug.
- Pipeline version 3 invalidates every cached artifact. During the one-time
  rebuild the shelf has no shelf-eligible strip for a book until its new job
  finishes, so it paints that book's Cloth face for a few seconds. After the
  queue drains, every approved cover paints Art (`pass` or `review`); no book
  ends on Cloth.
- `everyone-family` is `review` because the crop-local seam metric compares the
  untouched window with itself; it paints and contains no readable text.

## Evidence paths

- `.scratch/spine-text-removal/evidence/before-after-strips.png` (0.1.20 vs
  0.1.21, 2x, six books)
- `.scratch/spine-text-removal/evidence/final-contact-sheet.png` (all 11 books,
  fallback / spine / full art)
- `.scratch/spine-text-removal/evidence/rpo-uk-spine-2x.png` (104x472)
- `.scratch/spine-text-removal/evidence/rpo-us-red-spine-2x.png` (104x472, flat
  ground)
- `.scratch/spine-text-removal/evidence/run-rpo-uk.json`,
  `run-rpo-us-red.json`, matching `qa-*.json`
- `.scratch/spine-text-removal/evidence/table.json` / `table.csv`
- Jackets: `/tmp/opencode/spine-text-run/covers/<slug>.jpg` (normalised
  600x900 from `/tmp/opencode/covers/`); not committed.
