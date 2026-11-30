# Vendored alignment bundle

The ADR 0009 aligner (`wav2vec2-base-960h`, int8 ONNX) used to be downloaded
once from Hugging Face. On 2026-11-30 upstream republished
`model_quantized.onnx` with new bytes, so the pinned hash no longer matched and
every device reported "the model failed to load". The bundle is now vendored
here and shipped inside the APK; the network path survives only as a fallback
for a build that genuinely lacks the asset (host/dev).

## What is here

| File | Bytes | SHA-256 (installed form) |
|---|---:|---|
| `bundle/model.onnx.zst` | 60,950,669 | `cd5040c1…4d760a3` (95,286,046 after zstd decompression) |
| `bundle/config.json` | 2,094 | `ceff8f92…5c69d5` |
| `bundle/preprocessor_config.json` | 215 | `8cdfd65f…afd0827` |
| `bundle/vocab.json` | 358 | `4178db26…76934f1c5` |

`MANIFEST.json` is the machine-readable copy of that table (asset bytes and
hashes, plus the installed form). Three places pin it and must agree:

1. `.scratch/align/MANIFEST.json` (provenance);
2. `scripts/stage-align-android-assets.sh` (`ALIGN_*` arrays);
3. `src-tauri/src/align_assets.rs` (`BUNDLE`, `BUNDLE_ID`).

`./scripts/release-check.sh` cross-checks all three and then hashes the APK
entries.

## Why zstd and not raw

| Form | Bytes | In the APK |
|---|---:|---:|
| raw `model.onnx` | 95,286,046 | 62,514,746 (deflated by aapt) |
| `zstd -19` frame | 60,950,669 | 60,950,669 (`noCompress zst`, stored) |

The frame saves 1.56 MB in the APK, 34 MB in the repository and its history, and
decompresses in well under a second on a phone. `xz -9` is 1 MB smaller but
noticeably slower to decode, so it was not worth it. The spine models are
**not** packed this way: measured against the APK's own deflate they save only
134 KB in total, which does not justify a second path.

## Install path

`src-tauri/src/align_assets.rs` resolves in this order:

1. a verified `<app data>/align/models/align-wav2vec2-base960h-int8-en-v1/`
   (manifest and sizes checked);
2. `ALIGN_MODELS_DIR` on a host;
3. the APK's `assets/align/`: copied through `AssetManager`, the zstd frame
   decompressed, every file verified by size and SHA-256, then the staging
   directory renamed into place with `verified.json`;
4. the network download, only when the asset is absent (host/dev).

A present but corrupted asset is an error: the build must be fixed, not papered
over with a third-party fetch.

## Re-vendoring

```bash
curl -L -o model.onnx \
  https://huggingface.co/Xenova/wav2vec2-base-960h/resolve/main/onnx/model_quantized.onnx
sha256sum model.onnx            # must equal the installed hash you write down
zstd -19 -c model.onnx > bundle/model.onnx.zst
```

Then update `MANIFEST.json`, the `ALIGN_BYTES`/`ALIGN_SHA256` arrays in
`scripts/stage-align-android-assets.sh`, and the model entry in
`src-tauri/src/align_assets.rs`. Keep the bundle id stable while the weights
are identical; bump `BUNDLE_ID` (`…-v2`) when the model changes, because
alignment artifacts are keyed by it.
