use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::bundle::{BUNDLE, BUNDLE_ID, BundleFile, total_bytes};
use super::cache::{AlignModelPaths, bundle_ready_in, models_root, paths_in};
use super::download::download_bundle;
use crate::packs;

/// Serialise bundle resolution so two callers cannot install into the same
/// cache directory at once.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

/// Install (or download) the bundle. Blocking; the worker calls it.
pub fn ensure_bundle(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<AlignModelPaths, String> {
    let _guard = match RESOLVE_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let result = ensure_bundle_with(app_data_dir, &BUNDLE, cancel, || {
        download_bundle(app_data_dir, cancel, progress)
    });
    if result.is_ok() {
        progress.store(total_bytes(&BUNDLE), Ordering::SeqCst);
    }
    result
}

/// Resolve order, shared by the app and its tests: a verified cache first
/// (zero network — an upgraded app reuses the pack it already installed),
/// then the hosted pack download. There is no APK-asset step any more.
pub(crate) fn ensure_bundle_with(
    app_data_dir: &Path,
    files: &[BundleFile],
    cancel: &AtomicBool,
    download: impl FnOnce() -> Result<AlignModelPaths, String>,
) -> Result<AlignModelPaths, String> {
    let root = models_root(app_data_dir);
    // Recover a half-renamed install from a process that died mid-rename
    // (best effort; verified caches are unaffected either way), then point
    // the ONNX Runtime at its jniLibs slot — alignment initialises the
    // runtime itself here, with no spine status call involved.
    let _ = packs::recover_old_backups(&root);
    crate::spine_assets::ensure_ort_dylib()?;

    let cache = root.join(BUNDLE_ID);
    if bundle_ready_in(&cache, files) {
        return Ok(paths_in(&cache));
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    download()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    #[test]
    fn a_verified_cache_is_reused_without_network() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        run_download(
            &transport,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("initial install");

        // The verified cache passes with zero network: the download closure
        // must not run at all (this is the APK-upgrade survival path).
        ensure_bundle_with(temp.path(), &files, &cancel, || {
            panic!("a verified cache must be reused without downloading")
        })
        .expect("cache hit");
    }

    #[test]
    fn a_missing_cache_runs_the_pack_download() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cancel = AtomicBool::new(false);
        let error = ensure_bundle_with(temp.path(), &BUNDLE, &cancel, || {
            Err("pack download ran".to_owned())
        })
        .expect_err("the download path must run");
        assert!(error.contains("pack download"), "unexpected: {error}");
    }
}
