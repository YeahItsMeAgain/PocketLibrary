use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(not(target_os = "android"))]
use super::cache::host_ensure_models;
#[cfg(target_os = "android")]
use super::cache::manifest_document;
use super::cache::{SpineModelPaths, bundle_dir, cache_valid, models_root, paths_in};
#[cfg(target_os = "android")]
use super::download::download_bundle;
use super::logging::log;
#[cfg(target_os = "android")]
use super::ort::ensure_ort_dylib;
#[cfg(target_os = "android")]
use super::pack::MODEL_DIR_NAME;
use super::pack::{SPINE_MODELS, total_installed_bytes};
use crate::asset_copy::panic_text;
use crate::packs;

/// Serialise model resolution so concurrent status/generate calls cannot
/// extract or rename the same staging directory at the same time.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

/// Ensure the spine models and ONNX Runtime shared library are available.
///
/// On Android, a verified cache in `<app_data_dir>/spine/models/spine-v1/` is
/// reused as-is (zero network, including after an APK upgrade); a missing or
/// stale cache is fetched as the hosted spine pack through the shared
/// `packs` fetcher (`cancel` stops it keeping its `.part`, `progress`
/// reports pack bytes received) and installed atomically in the same flat
/// layout. `ORT_DYLIB_PATH` is set to
/// `<applicationInfo.nativeLibraryDir>/libonnxruntime.so`; if that file (or
/// the native library directory itself) is absent, resolution is a hard
/// error — there is no asset fallback to extract. Everywhere else the files
/// are read from `SPINE_MODELS_DIR` / `SPINE_MIGAN` and returned as-is.
///
/// The whole resolution is single-flight and panic-guarded: a panic (for
/// example `ndk_context::android_context()` when the context was never
/// initialised) becomes a normal error instead of aborting the process.
pub fn ensure_models(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<SpineModelPaths, String> {
    let _guard = match RESOLVE_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    log(app_data_dir, "ensure_models: start");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        #[cfg(target_os = "android")]
        {
            android_ensure_models(app_data_dir, cancel, progress)
        }

        #[cfg(not(target_os = "android"))]
        {
            let _ = app_data_dir;
            let _ = cancel;
            let _ = progress;
            host_ensure_models()
        }
    }))
    .unwrap_or_else(|payload| {
        Err(format!(
            "spine model resolution panicked: {}",
            panic_text(payload.as_ref())
        ))
    });

    match &result {
        Ok(paths) => {
            progress.store(total_installed_bytes(&SPINE_MODELS), Ordering::SeqCst);
            log(
                app_data_dir,
                &format!("ensure_models: ready ({})", paths.ort_dylib.display()),
            );
        }
        Err(error) => log(app_data_dir, &format!("ensure_models: error: {error}")),
    }
    result
}

/// Resolve order, shared by the app and its tests: a verified cache first
/// (zero network — an upgraded app reuses the pack it already installed),
/// then the hosted pack download. There is no APK-asset step any more.
pub(super) fn ensure_models_with(
    app_data_dir: &Path,
    entries: &[(&str, u64, &str)],
    cancel: &AtomicBool,
    download: impl FnOnce() -> Result<SpineModelPaths, String>,
) -> Result<SpineModelPaths, String> {
    let root = models_root(app_data_dir);
    // Recover a half-renamed install from a process that died mid-rename
    // (best effort; verified caches are unaffected either way).
    let _ = packs::recover_old_backups(&root);

    let cache = bundle_dir(app_data_dir);
    if cache_valid(&cache, entries) {
        return Ok(paths_in(&cache));
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    download()
}

#[cfg(target_os = "android")]
fn android_ensure_models(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<SpineModelPaths, String> {
    let root = models_root(app_data_dir);
    let cache_dir = bundle_dir(app_data_dir);

    if cache_valid(&cache_dir, &SPINE_MODELS) {
        log(app_data_dir, "models: cache verified");
    } else {
        log(app_data_dir, "models: downloading spine pack");
    }

    let mut paths = ensure_models_with(app_data_dir, &SPINE_MODELS, cancel, || {
        download_bundle(app_data_dir, cancel, progress)
    })?;
    if !cache_valid(&cache_dir, &SPINE_MODELS) {
        // `ensure_models_with` only returns Ok with a valid cache in place;
        // reaching here without one would be its bug, not a log line to hide.
        return Err("spine pack install did not produce a verified cache".to_owned());
    }
    log(app_data_dir, "models: bundle ready");

    // The verified bundle above is the replacement GC may supersede against.
    let active_key = crate::packs::content_key(&manifest_document(MODEL_DIR_NAME, &SPINE_MODELS));
    if let Err(error) = crate::packs::gc_pack_root(
        &root,
        &crate::packs::GcOptions {
            pinned_bundle_id: MODEL_DIR_NAME,
            active_pack_sha256: &active_key,
            replacement_verified: true,
        },
    ) {
        log(app_data_dir, &format!("models: gc failed: {error}"));
    }

    // Android 10+ W^X: shared libraries must be loaded from the APK's native
    // library directory, not from app-private storage. jniLibs is the only
    // supported location; an absent runtime is a hard error, never a fallback
    // extraction of a duplicate asset into app-private storage.
    let ort_dylib = ensure_ort_dylib()?;
    log(app_data_dir, &format!("ort: using {}", ort_dylib.display()));

    paths.ort_dylib = ort_dylib;
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::cache::{cache_ready, manifest_document, ready_model_paths};
    use super::super::pack::BUNDLE_ID;
    use super::super::test_support::*;
    use super::*;

    #[test]
    fn a_verified_cache_is_reused_without_network() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("initial install");

        // The verified cache passes with zero network: the download closure
        // must not run at all (this is the APK-upgrade survival path).
        ensure_models_with(temp.path(), &entries, &cancel, || {
            panic!("a verified cache must be reused without downloading")
        })
        .expect("cache hit");
    }

    #[test]
    fn a_missing_cache_runs_the_pack_download() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cancel = AtomicBool::new(false);
        let error = ensure_models_with(temp.path(), &SPINE_MODELS, &cancel, || {
            Err("pack download ran".to_owned())
        })
        .expect_err("the download path must run");
        assert!(error.contains("pack download"), "unexpected: {error}");
    }

    #[test]
    fn a_freshly_installed_pack_is_visible_without_relaunch() {
        // The filesystem re-derivation behind the stale-slot fix: resolution
        // first runs the download (nothing installed), then — after a pack
        // installs into the same app-data root, as a background completion
        // would — the very next resolution in this process finds the cache
        // and runs no download at all.
        let temp = tempfile::tempdir().expect("tempdir");
        let cancel = AtomicBool::new(false);
        let error = ensure_models_with(temp.path(), &SPINE_MODELS, &cancel, || {
            Err("pack download ran".to_owned())
        })
        .expect_err("nothing installed yet");
        assert!(error.contains("pack download"), "unexpected: {error}");

        // Install a verified cache at the real pinned sizes (contents are
        // irrelevant to the cache check, which is manifest + sizes).
        let cache = bundle_dir(temp.path());
        fs::create_dir_all(&cache).expect("cache dir");
        for (name, bytes, _) in &SPINE_MODELS {
            fs::write(cache.join(name), vec![0u8; *bytes as usize]).expect("model file");
        }
        fs::write(
            cache.join("verified.json"),
            manifest_document(BUNDLE_ID, &SPINE_MODELS),
        )
        .expect("verified.json");

        assert!(cache_ready(temp.path()));
        let ready = ready_model_paths(temp.path()).expect("installed cache resolves");
        assert_eq!(ready.det, cache.join("det.onnx"));
        assert_eq!(ready.migan, cache.join("migan_pipeline_v2.onnx"));

        ensure_models_with(temp.path(), &SPINE_MODELS, &cancel, || {
            panic!("a freshly installed pack must be reused without downloading")
        })
        .expect("generation can proceed after install, same process");
    }
}
