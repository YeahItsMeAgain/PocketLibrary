# Release 0.1.27

**Status:** cut from `master` after the inpaint-window and edition-chooser fixes.

## What ships

- The crop score measures the unmasked pixels, so a window whose only contrast
  was display type no longer wins. UK Rock Paper Scissors selects the
  paper-doll window and reports Inpaint / Review instead of Fallback.
- The enrichment edition chooser has its missing grid, card, frame and image
  styles; large fetched covers stay inside their cards.
- Spine pipeline 7, so every 0.1.26 fallback regenerates once.

## Build

- Version 0.1.27, versionCode 1027, Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.27.apk` · 68,313,677 bytes
- SHA-256 `82499b1358a4caf869673d114450bc86bbd6b3631158457a62d254419c17283f`
- Spine pipeline 7, schema 8.

## Verification

- Host engine on the UK jacket: `route=Inpaint verdict=Review`, window
  `[219,171,61,275]` on the paper dolls; before the fix it was `Fallback` with
  the flat left window.
- `cargo test --manifest-path spine/Cargo.toml` passed with the shipped models.
- New crop unit test and enrichment regression test (390/320) passed.
- `./scripts/check.sh` passed on both branches.
- `npm run check:docs` passed with `latest.json` generated from the APK.
- Published with `./scripts/release.sh --skip-build`.
