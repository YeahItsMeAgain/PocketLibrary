# PocketLibrary 0.1.23 release notes

Android-only, arm64-v8a, package `app.pocketlibrary`, version `0.1.23`
(versionCode `1023`), Android 8.0+ (API 24, targets API 36).

0.1.23 is a focused spine fix on 0.1.22: the printed letter outline on the US
*Ready Player One* movie-tie-in paperback, plus the short-title tracking CI
regression. Signing and schema **8** are unchanged.

## Root cause

The jacket on the device is the **US movie-tie-in trade paperback, ISBN
9781524763282** (red bus, `A NOVEL`, gold sticker, orange ERNEST CLINE badge),
not the UK Arrow stacks jacket that 0.1.21 was validated on.

On that jacket, DBNet's luminance map is effectively empty over the giant
hollow `ONE`: only **1.3–1.9%** of the word is above 0.18 at 320/480/640/960,
versus 17–23% for `READY`/`PLAYER`. After expansion, closing, hole fill and
dilation the cover mask covers **66.9%** of `READY`, **70.6%** of `PLAYER` and
only **11.0%** of `ONE` (31.5% of the whole cover). The chosen repair window
runs through the unmasked word; the repair only fills `PLAYER`'s masked edge, so
the giant orange-outlined hollow glyph survives.

The 52 × 236 strip gate cannot see it: `max_prob` 5.96e-8, `mean_prob` ~3e-13,
OCR `[]`, `text_like false`. A 52-px slice through three 170-px letters is a set
of long partial strokes, not a text line. The artifact claimed `inpaint · pass ·
mask 34.8%`; the serif `Ready Player One` in the Studio is the app's own overlay,
not the printed defect.

## Fix

- **Cr chroma pass at 480, window only.** A second DBNet pass on
  `Cr = 128 + 0.713(R−Y)` recovers the coloured outline of hollow display type.
  The resulting mask is unioned **only into the chosen repair window**; it never
  enters the cover mask or the window ranking, so window choice, the accepted
  UK Arrow control and the regression set are unchanged. The Cr pass is only
  unioned when it contributes materially (>15% of the window), so normal art
  windows are not perturbed.
- **Bounded `grow_flat` pale-fill retry.** A glyph cut by the window border or
  blurred flat keeps a pale fill that `fill_holes` cannot close. When the Cr
  mask is materially present (>15% of the window), a bounded flood through
  pale (luma >170), low-gradient pixels, capped at half the window, takes that
  fill. If the flood would escape into a sky/background, it returns no growth.
- **Honest verdict.** A repair that needed `grow_flat` is `review`, not `pass`.
  The 52 × 236 gate is not the defence for this class; the verdict escalation is
  explicit in the engine and recorded in `run.json` (`final.grow_flat_pct`,
  `final.chroma_window_pct`, `final.chroma_touches_border`).
- **Short-title tracking cap.** The 0.1.22 fill threshold stopped medium titles
  filling the run (`Rock Paper Scissors` measured 0.678). The threshold is
  replaced by the 0.12em tracking cap: medium titles are stretched up to the cap
  and fill ≥0.8 again; when even the capped run is short (`Dune`, `It`, `1984`,
  `Emma`) the title keeps the 0.012em hairline track and stays centred.

## Evidence

| Cover | 0.1.22 | 0.1.23 |
|---|---|---|
| US paperback 600×900 | pass, orange hollow `ONE` | **pass, glyph gone** |
| US paperback 300×450 | pass, orange hollow `ONE` | **pass, glyph gone** |
| US paperback 223×346 | review, pale fill + orange edge | **review, glyph gone, reconstructed** |
| UK Arrow control 600×900 | review, clean | **review, clean, strip byte-identical** |
| Regression set | — | 8/9 strips byte-identical; Needful Things differs only by JPEG-level pixels (max 6/255), visually identical |

The 223×346 cut-glyph case is the one that still returns `review`: the pale fill
is reconstructed, not passed. The device cover at 600/300 is `pass` with no
letters.

## Verified

- `spine-presentation.spec.ts`: `shelf titles fill the run without clipping`
  (390/320) and `S1 Art is full-height smoked leather` (390/320) pass; the
  short-title test passes at 390/360/320. Dune/It/1984/Emma stay at 0.012em
  (≈0.14 px at the 11.8 px title size) and centred.
- Full gate and full Playwright as below.

## Regeneration

The spine pipeline and policy versions are now **5**. Every cached spine
artifact is ignored once, so the first launch after updating shows
**Preparing spines** and rebuilds each book once. No user action is needed.

## Verification

| Check | Result |
|---|---|
| Spine crate `cargo test` | 33 passed |
| Core `cargo test` | 284 passed, 2 ignored |
| `npm run build` / `check:contract` / `check:docs` / `check:structure` | pass |
| `./scripts/check.sh` (fast gate) | pass (one reader load flake; re-ran that spec alone) |
| Full Playwright suite (2 workers) | 318 passed + 1 load-sensitive perf spec passed on rerun |
| `./scripts/release-check.sh` | pass |

APK: `PocketLibrary-0.1.23.apk` · 68,221,237 bytes · SHA-256 `70fa62f29af41821309937f9fdc7b756708cefec24a995ac669d533996883460`.
