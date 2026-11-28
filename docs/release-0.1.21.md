# PocketLibrary 0.1.21 release notes

Android-only, arm64-v8a, package `app.pocketlibrary`, version `0.1.21`
(versionCode `1021`), Android 8.0+ (API 24, targets API 36).

0.1.21 is a spine-engine fix on 0.1.20. Signing and the database schema are
unchanged, so this installs over 0.1.x.

## Fixed

- **Cover titles no longer leak into the Art spine.** 0.1.20 built its text mask
  at the wrong detector scale, so a display title could measure as empty and the
  crop route picked a column straight through it. *Ready Player One* (UK) showed
  `EA / AY / ONE`; the US red jacket showed `RE / LA / ON`. The mask is now the
  union of DBNet's own probability maps at four scales, thresholded and grown to
  whole word line boxes, and the final 52 × 236 strip is gated by DBNet
  probability plus OCR.
- **Text is removed only where the shelf paints.** When no clean cover column
  exists, the engine repairs the one spine-aspect window it will show, with flat
  fill plus MI-GAN and at most two widening attempts. The rest of the jacket is
  untouched, so the crane, the bus and the artwork between letters survive.
- **No Cloth fallback for a repairable window.** A clean repair that still
  trips the quality gate is kept as `review` and paints; Cloth stays reserved
  for unreadable or broken input.
- **Essentially all-lettering jackets get a clean ground.** When the lettering
  covers most of the jacket and there is no art between it, the spine is built
  from the jacket's own dominant colour. The US red *Ready Player One* is now a
  clean red ground with the app's title on top, not a flat field with a
  hallucinated blob. The rule and its measured numbers are recorded in each
  book's `run.json`.
- A small repaired patch remains on the UK *Ready Player One* jacket (roughly
  10 × 20 px at shelf scale). It contains no words; it is the accepted result.

## Regeneration

The spine pipeline version is now 3. Every cached spine artifact is ignored
once, so on the first launch after updating the shelf shows **Preparing spines**
and rebuilds each book once. This is expected and needs no action; the queue is
pausable from the progress chip as usual. No approved cover ends on a Cloth
face.

## Verification

| Check | Result |
|---|---|
| Spine crate `cargo test` | 22 passed |
| Core `cargo test` | 252 passed, 1 ignored |
| `npm run build` / `check:contract` / `check:docs` / `check:structure` | pass |
| `./scripts/check.sh` (fast gate) | pass |
| Full Playwright suite (2 workers) | 293 passed |
| `./scripts/release-check.sh` | pass |

Host batch, 11 normalised 600 × 900 jackets on a shared host: 1.63–5.98 s
per book. The UK *Ready Player One* repair is 3.63 s (it previously took a
2.22 s crop through the title); the US red jacket is 1.63 s because the flat
ground skips MI-GAN. The all-type rule measured 67.96% cover mask, 70.06%
window mask and 66.09% flat ground, and sampled `#ec1a38`; see
`.scratch/spine-text-removal/spec.md`. Phone timings will be slower.

APK: `PocketLibrary-0.1.21.apk` · 68,126,609 bytes · SHA-256 `c0a0d87789db23b903314e1ed504141dff7ca78006d6d9c476c0d1620e268902`.
