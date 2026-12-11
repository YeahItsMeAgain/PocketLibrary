//! On-device spine model assets: hosted pack download, verify, install.
//!
//! The four spine files (PP-OCR detector and recogniser, OCR keys, MI-GAN
//! inpainting pipeline) no longer ship in the APK. They arrive as one
//! project-hosted pack — a single content-addressed `.zst` archive attached
//! to the stable `assets-v1` GitHub release (never GitHub's Latest
//! release) — fetched through the
//! shared `packs` module only when the verified cache under
//! `<app data>/spine/models/<bundle id>/` is missing or stale. A pack
//! download therefore never happens on a build whose cache already verifies
//! (including a cache installed by an older APK-asset build: the installed
//! layout and `verified.json` format are unchanged, so upgrades keep zero
//! network), because packs install in app-private storage beside the library
//! database and survive upgrades untouched.
//!
//! Pack format: one zstd frame (level 19, single-threaded in the release
//! tooling so the bytes are deterministic) whose decompressed payload is the
//! concatenation of the four model files in [`SPINE_MODELS`] order —
//! `det.onnx`, `rec.onnx`, `keys.txt`, `migan_pipeline_v2.onnx`. Each file's
//! size and SHA-256 are pinned below, so the split points are known without
//! trusting anything inside the archive; the fetched pack itself is verified
//! against [`PACK_BYTES`]/[`PACK_SHA256`] by the fetcher before it is
//! unpacked, and every unpacked and installed file is verified again on the
//! way through the shared asset installer. There is no third-party upstream
//! URL anywhere: the pack URL is derived from the bundle id and the
//! compiled-in packed hash.
//!
//! ONNX Runtime is different. `libonnxruntime.so` is packaged through
//! `jniLibs`, so Android installs it into the app's native library directory
//! and `applicationInfo.nativeLibraryDir` is the path passed to `ort` via
//! `ORT_DYLIB_PATH`. Android 10+ W^X rules make app-private storage an
//! unsupported place to `dlopen` a shared library; jniLibs is the only
//! supported location. There is no asset copy of the `.so`: if the native
//! library is absent, resolution fails with a hard, intelligible error that
//! lands in diagnostics instead of extracting a duplicate runtime.
//!
//! Host/dev builds read the same files from `SPINE_MODELS_DIR` and
//! `SPINE_MIGAN` instead, without copying or caching.
//!
//! Implementation is split by concern into the `cache`, `download`,
//! `logging`, `ort`, `pack` and `resolver` submodules; the re-exports below
//! keep the `spine_assets::` paths existing callers use.

mod cache;
mod download;
mod logging;
mod ort;
mod pack;
mod resolver;
#[cfg(test)]
mod test_support;

#[allow(unused_imports)] // re-exports keep the original spine_assets:: paths
pub use cache::{SpineModelPaths, bundle_dir, cache_ready, models_root, ready_model_paths};
#[allow(unused_imports)] // re-exports keep the original spine_assets:: paths
pub use logging::{install_panic_hook, log, log_path, mirror_logs_to_external};
#[allow(unused_imports)] // re-export keeps the original spine_assets:: path
pub use ort::ORT_DYLIB_ENV;
pub(crate) use ort::ensure_ort_dylib;
#[cfg(any(target_os = "android", test))]
#[allow(unused_imports)] // test seam, as in the original single-module tests
pub(crate) use ort::ensure_ort_dylib_in;
pub use pack::{BUNDLE_ID, MODEL_DIR_NAME};
#[allow(unused_imports)] // some re-exported paths are only used from test code
pub(crate) use pack::{PACK_BYTES, PACK_SHA256, TOTAL_INSTALLED_BYTES, pack_name, pack_url};
pub use resolver::ensure_models;
