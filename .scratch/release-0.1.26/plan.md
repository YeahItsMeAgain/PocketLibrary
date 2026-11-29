# Release 0.1.26

**Status:** cut from `master` after the Art-spine and download-jacket fixes.

## What ships

- Art spines always keep the cover art: the engine no longer selects the
  printed-paper board, and the spine pipeline is 6 so cached boards regenerate.
- The search result detail keeps one jacket frame while the row thumbnail is
  replaced by the full cover. No size jump during a download.

## Build

- Version 0.1.26, versionCode 1026, Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.26.apk` · 68,315,425 bytes
- SHA-256 `6004ba23ab4d84fc073a02b84f1d3ae9319c1aaf350c57b4ae212cd683b090bf`
- Spine pipeline 6, schema 8; every cached spine rebuilds once.

## Verification

- `./scripts/check.sh` passed on both fix branches and after merging.
- `tests/e2e/search-covers.spec.ts`: 11 passed; the new test failed before the
  CSS fix (thumb 66×100 against a 122×188 frame) and passes after.
- APK built with `./scripts/android-build-fast.sh`.
- `npm run check:docs` passes with `latest.json` generated from the APK.
- Published with `./scripts/release.sh --skip-build`.
