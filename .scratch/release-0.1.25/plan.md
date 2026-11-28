# Release 0.1.25

**Status:** cut from `master` after the spine stability and cross-shelf touch
fixes.

## What ships

- A book keeps its binding when moved: width, height, lean, palette and type
  size depend on the book, not its slot.
- A direct touch drag between shelves lands without a spin (non-passive
  `touchmove` after the lift).
- Narrow and short spine titles are not drawn small (44% width, 9.6px floor,
  bounded growth for short titles).
- Memory of the World is an opt-in search source, and its rows download as
  files rather than through an ads page.
- The search parser and shell search commands are split to stay inside the
  structure budget.

## Build

- Version 0.1.25, versionCode 1025, Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.25.apk` · 68,318,985 bytes
- SHA-256 `03300e950ee7ce970c1f1bb616d6699657275dfec3e2882d85d7534028184905`
- Spine pipeline 5 and schema 8 unchanged; no spine rebuild.

## Verification

- `./scripts/check.sh` passed on the combined branch before release.
- APK built with `./scripts/android-build-fast.sh`.
- `npm run check:docs` passes with `latest.json` generated from the APK.
- Published with `./scripts/release.sh --skip-build`, which re-signs the
  manifest, tags `v0.1.25`, uploads the APK and `latest.json`, and verifies the
  public endpoint.
