//! The alignment model bundle: hosted pack download, verify, install.
//!
//! The bundle is wav2vec2-base-960h, int8 ONNX, with its vocabulary. It no
//! longer ships in the APK: it arrives as one project-hosted pack, a single
//! content-addressed `.zst` archive attached to the stable `assets-v1`
//! GitHub release (never GitHub's Latest release), and is fetched through
//! the shared `packs` module
//! only when the verified cache under `<app data>/align/models/<bundle id>/`
//! is missing or stale. A pack download therefore never happens on a build
//! whose cache already verifies — in particular not after an APK upgrade,
//! because packs install in app-private storage beside the library database
//! and survive upgrades untouched.
//!
//! Pack format: one zstd frame (level 19, single-threaded in the release
//! tooling so the bytes are deterministic) whose decompressed payload is the
//! concatenation of the bundle's asset files in [`BUNDLE`] order —
//! `model.onnx.zst` (itself a zstd frame of the model), then `config.json`,
//! `preprocessor_config.json` and `vocab.json`. Each file's payload size and
//! SHA-256 are pinned below, so the split points are known without trusting
//! anything inside the archive; the fetched pack itself is verified against
//! [`PACK_BYTES`]/[`PACK_SHA256`] by the fetcher before it is unpacked, and
//! every unpacked asset and installed file is verified again on the way
//! through the existing packed-asset path (`asset_copy::install_assets`).
//! There is no third-party upstream URL anywhere: the pack URL is derived
//! from the bundle id and the compiled-in packed hash.
//!
//! Host development may point `ALIGN_MODELS_DIR` at an already downloaded
//! directory; that path is used as-is and never requires a network.
//!
//! Resolving here also initialises the ONNX Runtime location directly
//! (`spine_assets::ensure_ort_dylib`), so alignment never depends on a spine
//! status call having run first.
//!
//! Implementation is split by concern into the `bundle`, `cache`,
//! `resolver` and `download` submodules; the re-exports below keep the
//! `align_assets::` paths existing callers use.

mod bundle;
mod cache;
mod download;
mod resolver;
#[cfg(test)]
mod test_support;

pub use bundle::BUNDLE_ID;
#[allow(unused_imports)] // some re-exported paths are only used from test code
pub(crate) use bundle::{PACK_BYTES, PACK_SHA256, pack_name, pack_url};
#[allow(unused_imports)] // re-exports keep the original align_assets:: paths
pub use cache::{
    AlignModelPaths, AlignModelStatus, bundle_dir, bundle_ready, host_models, model_paths,
    model_status, models_root,
};
pub use resolver::ensure_bundle;
#[allow(unused_imports)] // test seam, as in the original single-module tests
pub(crate) use resolver::ensure_bundle_with;
