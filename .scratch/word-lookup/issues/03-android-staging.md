# 03 — Android asset staging and Tauri command

Status: ready-for-agent
Blocked by: 01, 02

- `scripts/stage-dictionary-android-assets.sh`, mirroring
  `stage-align-android-assets.sh`: copy the bundle DB from
  `.scratch/word-lookup/bundle/` into
  `src-tauri/gen/android/app/src/main/assets/dictionary/` verifying the
  size + SHA-256 pins printed by issue 01. Add the `assets/dictionary/`
  line to `.gitignore` next to spine/align.
- Wire the stage script into `scripts/android-build.sh` and add an APK
  sanity assertion for `assets/dictionary/dictionary.sqlite`, next to the
  spine/align checks.
- Rust: `src-tauri/src/dictionary_assets.rs` (small mirror of the align
  install path, reusing `asset_copy`): first use copies the asset to
  `<app data>/dictionary/dictionary.sqlite`, verifies SHA-256, records
  `verified.json`; a corrupted asset is an error, never a download. A
  bundle-id change reinstalls.
- Tauri command `define_word(word)` in `src-tauri/src/lib.rs`: ensure the
  DB copy, call the core dictionary module (online fallback included),
  return the outcome. Register the command; add `defineWord` to the Tauri
  platform adapter (issue 02 owns the type + mock shapes).

Acceptance: `./scripts/android-build.sh` stages the asset and the APK
contains it within the size budget (spec: ≤ ~15 MB added); on-device
first lookup of *serendipity* works in airplane mode (owner test, issue
05).

## Comments

2026-12-11: done. `scripts/stage-dictionary-android-assets.sh` stages and
verifies the bundle; `android-build.sh` calls it and asserts the APK entry
hash-matches the staged file. `src-tauri/src/dictionary_assets.rs` installs
to `<app data>/dictionary/dictionary-en-wordnet2025-simple-v1/` on first
use (writable copy, so the online cache lives there); `define_word` command
registered. Test APK built: `assets/dictionary/dictionary.sqlite` entry is
24.84 MB uncompressed / 10.47 MB compressed. Airplane-mode first lookup is
the owner's on-device test (issue 05).
