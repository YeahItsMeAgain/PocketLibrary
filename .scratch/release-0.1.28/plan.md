# Release 0.1.28

**Status:** cut from `master` after the shared type layout and the at-shelf-size
removal.

## What ships

- Cloth and Typography read top-down and put the full author horizontally in
  the bottom 30%, exactly like Art; labels share the same foot.
- The Spine editor no longer repeats the result in a 33px “At shelf size”
  strip.

## Build

- Version 0.1.28, versionCode 1028, Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.28.apk` · 68,309,473 bytes
- SHA-256 `4e1c0e78267da0646d5a75ed52e0cd77677766baca5a4749d2fb301a098f0bb3`
- Spine pipeline 7, schema 8; no spine rebuild.

## Verification

- `spine-studio.spec.ts` and `spine-presentation.spec.ts`: 49 passed.
- `./scripts/check.sh` passed on the type-consistency branch and after the
  at-shelf-size removal.
- `npm run check:docs` passes with `latest.json` generated from the APK.
- Published with `./scripts/release.sh --skip-build`.
