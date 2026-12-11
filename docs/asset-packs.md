# Asset packs: editing guide

PocketLibrary's three large pinned bundles — the spine art models, the
narration alignment model, and the offline dictionary — do not ship in the
APK. Each is a downloadable **pack**: one content-addressed file hosted on
the project's stable `assets-v1` GitHub release, fetched once on first
launch (the mandatory Assets gate, ADR 0016), verified against SHA-256 and
size pins compiled into the app, and cached in app-private storage where it
survives APK upgrades. This page is the owner's guide to changing one.

## The packs

| Pack | Bundle id | Hosted file | Wire size | Installed |
|---|---|---|---|---|
| Spine art models | `spine-v1` | `spine-v1-20db4697ba29124a.zst` | 36,161,135 B (~36 MB) | 41,229,063 B |
| Narration alignment model | `align-wav2vec2-base960h-int8-en-v1` | `align-wav2vec2-base960h-int8-en-v1-2c8fab2a905306b6.zst` | 60,952,420 B (~61 MB) | 95,286,046 B |
| Dictionary | `dictionary-en-wordnet2025-simple-v1` | `dictionary-en-wordnet2025-simple-v1-7c1a2c7549cde61b.sqlite` | 26,046,464 B (~26 MB) | 26,046,464 B (the raw DB) |

Total first-launch download: **123,160,019 bytes (~123.2 MB)**.

Pack format differs per pack, deliberately:

- **Spine and align** are one zstd frame (`zstd -19 --single-thread`) over
  the concatenation of their files in manifest order. Single-threaded only:
  the multithreaded encoder is not byte-stable, so the pin is the
  single-threaded bytes.
- **Dictionary** is the **raw SQLite file, no zstd frame**. The DB is
  already a single file; compressing it would buy ~26 MB → ~9 MB on the
  wire but would mean every install keeps a decompress step and a second
  copy mid-install for a file that is used in place. The hosted asset
  today is the raw DB, byte-identical to the file the APK used to bundle,
  and the fetcher's verified download *is* the installed file. (The
  installed dictionary stays writable — the online-fallback cache writes
  into its `online_cache` table — so unlike the models it is never
  re-hashed after install; only `verified.json` + file presence are
  checked. Do not "fix" that to match the models.)

ONNX Runtime is **not** a pack and never will be: Android forbids
`dlopen`-ing a shared library from app-private storage, so
`libonnxruntime.so` stays in the APK's `jniLibs` slot (ADR 0016).

## Sources and build commands

Each pack is built from pinned sources by its stage script. The stage
scripts verify every source byte against the manifest pins, build the
pack, verify the pack against its pin, and only then publish it to the
output path. Nothing is staged into the Android project any more (the
spine script additionally stages ONNX Runtime into `jniLibs`).

### Alignment (`scripts/stage-align-android-assets.sh`)

- Sources: `.scratch/align/bundle/` (`model.onnx.zst`, `config.json`,
  `preprocessor_config.json`, `vocab.json`), manifest
  `.scratch/align/MANIFEST.json`; provenance in `.scratch/align/README.md`.
- Build: `./scripts/stage-align-android-assets.sh`
  (override sources with `ALIGN_BUNDLE_DIR`, output with `ALIGN_PACK_OUT`;
  default output `.scratch/align/pack/<pack name>`).

### Spine (`scripts/stage-spine-android-assets.sh`)

- Sources: the prototype model files —
  `.scratch/spine-cover-art-prototype/v8-app/models/` (`det.onnx`,
  `rec.onnx`, `keys.txt`), the MI-GAN model
  (`v8-models/dist/inpaint-migan/migan_pipeline_v2.onnx`), manifest
  `v8-models/MANIFEST.json` + `v8-app/results.json`; the ONNX Runtime is
  taken from the local AAR in the same script.
- Build: `./scripts/stage-spine-android-assets.sh`
  (override with `SPINE_MODELS_DIR`, `SPINE_MIGAN`, `ORT_AAR`, output with
  `SPINE_PACK_OUT`; default output `.scratch/spine-pack/<pack name>`).

### Dictionary (`scripts/stage-dictionary-android-assets.sh`)

- Sources: `.scratch/word-lookup/bundle/dictionary.sqlite`, manifest
  `dictionary-bundle.json` in the same directory; rebuild the DB itself
  with `scripts/build-dictionary-db.py` (WordNet 2025 + Simple English
  Wiktionary, pinned upstream sources — see ADR 0015).
- Build: `./scripts/stage-dictionary-android-assets.sh`
  (override sources with `DICTIONARY_BUNDLE_DIR`, output with
  `DICTIONARY_PACK_OUT`; default output
  `.scratch/dictionary-pack/<pack name>`). Raw copy, no zstd.

## Where the pins live

The same values are pinned in several places on purpose — a deliberate pin
change updates all of them, and `scripts/release-check.sh` fails if they
disagree:

| Pin | Stage script | Rust (compiled into the app) | Release tooling | Manifest |
|---|---|---|---|---|
| Align pack bytes/SHA | `PACK_BYTES`/`PACK_SHA256` in `stage-align-…sh` | `PACK_BYTES`/`PACK_SHA256` in `src-tauri/src/align_assets/bundle.rs` | derived from the built file's hash in `release.sh` | payload pins in `.scratch/align/MANIFEST.json` |
| Spine pack bytes/SHA | `PACK_BYTES`/`PACK_SHA256` in `stage-spine-…sh` | `PACK_BYTES`/`PACK_SHA256` in `src-tauri/src/spine_assets/pack.rs` (+ `SPINE_MODELS`) | derived in `release.sh` | `v8-models/MANIFEST.json`, `v8-app/results.json` |
| Dictionary bytes/SHA | `DB_BYTES`/`DB_SHA256` + `PACK_BYTES`/`PACK_SHA256` in `stage-dictionary-…sh` | `DB_BYTES`/`DB_SHA256` in `src-tauri/src/dictionary_assets.rs` | derived in `release.sh` | `dictionary-bundle.json` |

URLs are derived in code from the bundle id plus the compiled-in packed
SHA-256 (`pack_url()` in each resolver; env overrides
`ALIGN_BUNDLE_BASE_URL`, `SPINE_BUNDLE_BASE_URL`,
`DICTIONARY_BUNDLE_BASE_URL` for host/dev builds). There is no manifest to
move the goalposts and no third-party upstream URL anywhere.

## Publishing (scripts/release.sh)

`./scripts/release.sh` is the only publisher. It builds all three packs
through the stage scripts into its temp dir, names each by its own hash,
and uploads them to the **stable `assets-v1` release** (`gh release view
assets-v1`, created with title/notes if missing). The APK and `latest.json`
still publish to the app release tag `v<version>` as before.

Packs are **immutable**:

- a pack already on `assets-v1` under the same name and size is left
  untouched;
- the same name at a different size is a hard refusal;
- pack uploads never pass `--clobber`.

After uploading, `release.sh` verifies each public pack URL
(`…/releases/download/assets-v1/<pack name>`) answers 200, next to the
`latest.json` and APK checks.

### ⚠ assets-v1 must never become GitHub's "Latest" release

Creating **any** GitHub release makes it GitHub's Latest release by
default. If `assets-v1` becomes Latest, the Tauri updater endpoint
`/releases/latest/download/latest.json` 404s (assets-v1 carries no
`latest.json`) and every installed app stops seeing updates. This was hit
live when `assets-v1` was first created (ticket 11).

So in `release.sh`'s `ensure_assets_release`:

- immediately after `gh release create assets-v1`, it patches the release
  with `gh api -X PATCH repos/<owner>/<repo>/releases/<id>
  -f make_latest=false` (id from
  `gh api repos/<owner>/<repo>/releases/tags/assets-v1 --jq .id`);
- and it repeats that patch defensively after the uploads, in case the
  release was freshly created as Latest by anyone in between.

The app release owns Latest (created/edited with `--latest`), which is
what makes `/releases/latest/download/latest.json` resolve. Never make
`assets-v1` Latest by hand in the GitHub UI either.

## How to edit an asset

1. **Change the source** (re-vendor the align bundle, rebuild a spine
   model, rebuild the dictionary DB — per the sources above).
2. **Rebuild the pack** with its stage script. It will fail its pin checks
   if the bytes changed — that is expected.
3. **Recompute the pin deliberately**: build the pack with exactly the
   documented command shape (spine/align: concatenate in manifest order,
   `zstd -19 --single-thread -qf -c payload.bin`; dictionary: the raw DB
   file), then update `PACK_BYTES`/`PACK_SHA256` (and the per-file payload
   pins, if files changed) in **all** pin locations: the stage script, the
   Rust consts + tests, the manifest(s), and the mock catalog in
   `src/platform/mock/packs.ts` if sizes changed.
4. **Publish the new file**: run `./scripts/release.sh` for a normal app
   release; it uploads the newly named pack to `assets-v1`. (Publishing a
   pack early, ahead of the app release that pins it, is also fine — the
   file is inert until an app build references its hash.)
5. **Ship the app release** whose compiled-in pins name the new
   content-addressed file.

The old file stays on `assets-v1` forever. That is intentional: older app
builds still derive their pack URL from their own compiled-in hash, so
deleting or overwriting a pack file would break every install running an
older build. A pin change is therefore always *additive*: new source →
new SHA-256 → new content-addressed name → new pins in the app → publish
the new file → ship. Never reuse a name for different bytes, and never
clobber.
