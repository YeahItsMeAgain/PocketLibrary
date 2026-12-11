//! On-device spine model assets.
//!
//! The Android APK ships four model files under `assets/spine/`: the PP-OCR
//! detector and recogniser, the OCR keys, and the MI-GAN inpainting pipeline.
//! Android compresses assets and does not expose them as normal files, so this
//! module copies them into app-private storage once, verifies size and
//! SHA-256, records the result in `verified.json`, and reuses the cached
//! directory on later calls.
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

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(target_os = "android"))]
use crate::asset_copy::verify_file;
use crate::asset_copy::{self, panic_text};

/// Subdirectory under `<app_data_dir>/spine/models/` holding the verified set.
pub const MODEL_DIR_NAME: &str = "spine-v1";
/// Environment variable consumed by `ort`'s `load-dynamic` mode.
pub const ORT_DYLIB_ENV: &str = "ORT_DYLIB_PATH";

/// Resolved paths handed back to the spine pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineModelPaths {
    pub det: PathBuf,
    pub rec: PathBuf,
    pub keys: PathBuf,
    pub migan: PathBuf,
    pub ort_dylib: PathBuf,
}

/// Model asset name, byte size, SHA-256. Must stay in sync with
/// `scripts/stage-spine-android-assets.sh` and `v8-models/MANIFEST.json`.
const SPINE_MODELS: [(&str, u64, &str); 4] = [
    (
        "det.onnx",
        2_432_880,
        "3439588c030faea393a54515f51e983d8e155b19a2e8aba7891934c1cf0de526",
    ),
    (
        "rec.onnx",
        10_690_752,
        "897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615",
    ),
    (
        "keys.txt",
        26_250,
        "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492",
    ),
    (
        "migan_pipeline_v2.onnx",
        28_079_181,
        "6f1f3530a1a2324b19752018ce756088b07973cda8d7d890034ace5c8a48c40b",
    ),
];

/// ONNX Runtime shared object, shipped only in `jniLibs`. The Android path
/// comes from `nativeLibraryDir`; the name/size/SHA pin is shared with the
/// staging script that verifies the AAR member before placing it there.
const ORT_DYLIB: (&str, u64, &str) = (
    "libonnxruntime.so",
    36_307_784,
    "cdb41e8b7d0e3cb5e000c705e9904979c3b11de6e4614d2e4398e04ae8dcb1bb",
);

/// Serialise model resolution so concurrent status/generate calls cannot
/// extract or rename the same staging directory at the same time.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

/// The dedicated spine log. It is also copied into the diagnostics export.
pub fn log_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("spine").join("spine.log")
}

/// Append one line to `<app_data>/spine/spine.log`. Logging must never fail the
/// caller: every error is ignored.
pub fn log(app_data_dir: &Path, message: &str) {
    let path = log_path(app_data_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let line = message.replace('\r', "").replace('\n', "\\n");
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{millis} {line}");
    }
}

/// Chain a hook that writes the panic message and location to `spine.log`
/// before the previous hook runs.
pub fn install_panic_hook(app_data_dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()))
            .unwrap_or_else(|| "unknown location".to_owned());
        log(
            &app_data_dir,
            &format!("panic: {} at {location}", panic_text(info.payload())),
        );
        previous(info);
    }));
}

/// Ensure the spine models and ONNX Runtime shared library are available.
///
/// On Android, models are extracted from the APK into
/// `<app_data_dir>/spine/models/spine-v1/` and cached. `ORT_DYLIB_PATH` is set
/// to `<applicationInfo.nativeLibraryDir>/libonnxruntime.so`; if that file (or
/// the native library directory itself) is absent, resolution is a hard
/// error — there is no asset fallback to extract. Everywhere else the files
/// are read from `SPINE_MODELS_DIR` / `SPINE_MIGAN` and returned as-is.
///
/// The whole resolution is single-flight and panic-guarded: a panic (for
/// example `ndk_context::android_context()` when the context was never
/// initialised) becomes a normal error instead of aborting the process.
pub fn ensure_models(app_data_dir: &Path) -> Result<SpineModelPaths, String> {
    let _guard = match RESOLVE_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    log(app_data_dir, "ensure_models: start");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        #[cfg(target_os = "android")]
        {
            android_ensure_models(app_data_dir)
        }

        #[cfg(not(target_os = "android"))]
        {
            let _ = app_data_dir;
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
        Ok(paths) => log(
            app_data_dir,
            &format!("ensure_models: ready ({})", paths.ort_dylib.display()),
        ),
        Err(error) => log(app_data_dir, &format!("ensure_models: error: {error}")),
    }
    result
}

/// Map the expected model names to paths inside a model directory.
fn paths_in(root: &Path) -> SpineModelPaths {
    SpineModelPaths {
        det: root.join("det.onnx"),
        rec: root.join("rec.onnx"),
        keys: root.join("keys.txt"),
        migan: root.join("migan_pipeline_v2.onnx"),
        ort_dylib: root.join("libonnxruntime.so"),
    }
}

/// Canonical contents of `verified.json` for a set of assets. Comparing the
/// whole document means a partial or stale cache is rejected rather than
/// trusted.
fn manifest_document(version: &str, entries: &[(&str, u64, &str)]) -> String {
    let mut out = String::from("{\n  \"schema\": 1,\n  \"version\": \"");
    out.push_str(version);
    out.push_str("\",\n  \"files\": [\n");
    for (i, (name, bytes, sha)) in entries.iter().enumerate() {
        out.push_str("    {\"name\": \"");
        out.push_str(name);
        out.push_str("\", \"bytes\": ");
        out.push_str(&bytes.to_string());
        out.push_str(", \"sha256\": \"");
        out.push_str(sha);
        out.push_str("\"}");
        if i + 1 != entries.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

/// True when `verified.json` matches the expected manifest and every listed
/// file is still present at its expected length.
fn cache_valid(root: &Path, entries: &[(&str, u64, &str)]) -> bool {
    let verified = match fs::read_to_string(root.join("verified.json")) {
        Ok(text) => text,
        Err(_) => return false,
    };
    let version = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(MODEL_DIR_NAME);
    if verified != manifest_document(version, entries) {
        return false;
    }
    entries.iter().all(|(name, bytes, _)| {
        fs::metadata(root.join(name))
            .map(|meta| meta.is_file() && meta.len() == *bytes)
            .unwrap_or(false)
    })
}

/// Extract a set of APK assets into `cache_dir`, verify each one, then install
/// the directory atomically.
#[cfg(target_os = "android")]
fn extract_assets(
    entries: &[(&str, u64, &str)],
    cache_dir: &Path,
    tag: &str,
) -> Result<(), String> {
    let parent = cache_dir
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", cache_dir.display()))?;
    fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;

    let staged = parent.join(format!(".{tag}.tmp-{}", std::process::id()));
    if staged.exists() {
        fs::remove_dir_all(&staged)
            .map_err(|err| format!("remove stale {}: {err}", staged.display()))?;
    }

    // Assets live under `assets/spine/`; the manifest keeps the bare file name
    // so the cache directory stays flat.
    let names: Vec<String> = entries
        .iter()
        .map(|(name, _, _)| format!("spine/{name}"))
        .collect();
    let assets: Vec<asset_copy::Asset<'_>> = entries
        .iter()
        .zip(names.iter())
        .map(|((local, bytes, sha), name)| asset_copy::Asset {
            name,
            zstd: false,
            bytes: *bytes,
            sha256: sha,
            local,
            installed_bytes: *bytes,
            installed_sha256: sha,
        })
        .collect();

    let extract = (|| -> Result<(), String> {
        if !asset_copy::install_assets(&assets, &asset_copy::ApkAssets, &staged)? {
            return Err("the APK has no assets/spine/ bundle".to_owned());
        }
        Ok(())
    })();

    if let Err(err) = extract {
        let _ = fs::remove_dir_all(&staged);
        return Err(err);
    }

    // Verify-in-staging → verified.json → rename, via the shared install.
    asset_copy::install_verified_dir(&staged, cache_dir, tag, &manifest_document(tag, entries))
}

#[cfg(target_os = "android")]
fn android_ensure_models(app_data_dir: &Path) -> Result<SpineModelPaths, String> {
    let models_root = app_data_dir.join("spine").join("models");
    let cache_dir = models_root.join(MODEL_DIR_NAME);
    let mut paths = paths_in(&cache_dir);

    // Recover a half-renamed install from a process that died mid-rename,
    // before deciding whether the cache is usable (best effort: a verified
    // cache already in place is unaffected either way).
    if let Err(error) = crate::packs::recover_old_backups(&models_root) {
        log(
            app_data_dir,
            &format!("models: recovery sweep failed: {error}"),
        );
    }

    if cache_valid(&cache_dir, &SPINE_MODELS) {
        log(app_data_dir, "models: cache verified");
    } else {
        log(app_data_dir, "models: extracting bundle from APK assets");
        extract_assets(&SPINE_MODELS, &cache_dir, MODEL_DIR_NAME)?;
        log(app_data_dir, "models: bundle installed");
    }

    // The verified bundle above is the replacement GC may supersede against.
    let active_key = crate::packs::content_key(&manifest_document(MODEL_DIR_NAME, &SPINE_MODELS));
    if let Err(error) = crate::packs::gc_pack_root(
        &models_root,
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

/// Locate the ONNX Runtime shared library and point `ORT_DYLIB_PATH` at it:
/// Android's `nativeLibraryDir` lookup plus the environment only, with no
/// spine status or model call involved. Alignment calls this independently
/// of any spine resolution, so it never depends on the spine status call
/// having run first. An absent runtime is a hard, intelligible error.
///
/// On host builds there is no jniLibs slot to consult: the conventional
/// library name is returned without requiring a file, matching the host
/// model path's existing behaviour.
pub(crate) fn ensure_ort_dylib() -> Result<PathBuf, String> {
    #[cfg(target_os = "android")]
    {
        // `ndk_context::android_context()` panics when the runtime never
        // initialised it; callers outside spine's catch-unwind wrapper
        // (alignment) must see an error, not a panic.
        std::panic::catch_unwind(|| -> Result<PathBuf, String> {
            let dir = native_library_dir().map_err(|error| {
                format!(
                    "ONNX Runtime native library directory is missing: {error}; \
                     libonnxruntime.so is required to run models on this device — \
                     reinstall PocketLibrary, and if it persists export diagnostics"
                )
            })?;
            ensure_ort_dylib_in(&dir)
        })
        .unwrap_or_else(|payload| {
            Err(format!(
                "ONNX Runtime lookup panicked: {}",
                panic_text(payload.as_ref())
            ))
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(PathBuf::from(ORT_DYLIB.0))
    }
}

/// The testable core of `ensure_ort_dylib`: require the pinned library
/// inside the given native library directory and (on Android) set
/// `ORT_DYLIB_PATH` to it.
#[cfg(any(target_os = "android", test))]
pub(crate) fn ensure_ort_dylib_in(native_library_dir: &Path) -> Result<PathBuf, String> {
    let candidate = require_native_ort(native_library_dir)?;
    #[cfg(target_os = "android")]
    set_ort_dylib(&candidate);
    Ok(candidate)
}

/// Resolve the ONNX Runtime library Android installed from `jniLibs` into
/// `nativeLibraryDir`. An absent file is a hard, intelligible error (surfaced
/// in diagnostics via `spine.log`); there is deliberately no fallback copy.
#[cfg(any(target_os = "android", test))]
fn require_native_ort(native_library_dir: &Path) -> Result<PathBuf, String> {
    let candidate = native_library_dir.join(ORT_DYLIB.0);
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(format!(
            "ONNX Runtime library {} is missing from the APK native library \
             directory ({}); it is required to run models on this device — \
             reinstall PocketLibrary, and if it persists export diagnostics",
            ORT_DYLIB.0,
            candidate.display()
        ))
    }
}

#[cfg(target_os = "android")]
fn set_ort_dylib(path: &Path) {
    // Edition 2024 requires an unsafe block for environment mutation. The
    // value is process-wide and stable for the lifetime of the app.
    unsafe {
        std::env::set_var(ORT_DYLIB_ENV, path);
    }
}

/// Resolve `applicationInfo.nativeLibraryDir`, the directory Android installs
/// jniLibs shared objects into.
#[cfg(target_os = "android")]
fn native_library_dir() -> Result<PathBuf, String> {
    use crate::asset_copy::{android_context, jni_failure};
    use jni::JavaVM;
    use jni::objects::{JObject, JString};

    let ctx = android_context()?;
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|err| format!("JNI JavaVM::from_raw: {err}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|err| format!("JNI attach_current_thread: {err}"))?;

    // `ndk-context` holds a global reference to the app Context.
    let context = unsafe { JObject::from_raw(ctx.context() as jni::sys::jobject) };
    let app_info = env
        .call_method(
            &context,
            "getApplicationInfo",
            "()Landroid/content/pm/ApplicationInfo;",
            &[],
        )
        .and_then(|value| value.l())
        .map_err(|err| jni_failure(&mut env, "Context.getApplicationInfo", err))?;
    let dir_obj = env
        .get_field(&app_info, "nativeLibraryDir", "Ljava/lang/String;")
        .and_then(|value| value.l())
        .map_err(|err| jni_failure(&mut env, "ApplicationInfo.nativeLibraryDir", err))?;
    let dir = JString::from(dir_obj);
    let dir: String = env
        .get_string(&dir)
        .map_err(|err| jni_failure(&mut env, "read nativeLibraryDir", err))?
        .into();
    Ok(PathBuf::from(dir))
}

#[cfg(not(target_os = "android"))]
fn default_models_dir() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().unwrap_or(manifest_dir);
    repo_root.join(".scratch/spine-cover-art-prototype/v8-app/models")
}

#[cfg(not(target_os = "android"))]
fn default_migan() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().unwrap_or(manifest_dir);
    repo_root.join(
        ".scratch/spine-cover-art-prototype/v8-models/dist/inpaint-migan/migan_pipeline_v2.onnx",
    )
}

#[cfg(not(target_os = "android"))]
fn host_ensure_models() -> Result<SpineModelPaths, String> {
    let models_dir = std::env::var_os("SPINE_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(default_models_dir);
    let migan = std::env::var_os("SPINE_MIGAN")
        .map(PathBuf::from)
        .map(|path| {
            if path.is_dir() {
                path.join("migan_pipeline_v2.onnx")
            } else {
                path
            }
        })
        .unwrap_or_else(default_migan);
    host_ensure_models_from(&models_dir, &migan)
}

/// Host path: verify the developer-provided files and return them in place.
#[cfg(not(target_os = "android"))]
fn host_ensure_models_from(models_dir: &Path, migan: &Path) -> Result<SpineModelPaths, String> {
    let paths = SpineModelPaths {
        det: models_dir.join("det.onnx"),
        rec: models_dir.join("rec.onnx"),
        keys: models_dir.join("keys.txt"),
        migan: migan.to_path_buf(),
        ort_dylib: models_dir.join("libonnxruntime.so"),
    };

    let checks = [
        (&paths.det, SPINE_MODELS[0].1, SPINE_MODELS[0].2),
        (&paths.rec, SPINE_MODELS[1].1, SPINE_MODELS[1].2),
        (&paths.keys, SPINE_MODELS[2].1, SPINE_MODELS[2].2),
        (&paths.migan, SPINE_MODELS[3].1, SPINE_MODELS[3].2),
    ];
    for (path, bytes, sha) in checks {
        verify_file(path, bytes, sha)?;
    }

    // Host builds may or may not have a runtime next to the models. Return the
    // conventional path without requiring it so tests can run on CI.
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset_copy::verify_file;

    const HELLO_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    #[cfg(not(target_os = "android"))]
    fn host_missing_models_dir_is_a_clear_error() {
        let temp = tempfile::tempdir().expect("tempdir");
        let missing = temp.path().join("does-not-exist");
        let error = host_ensure_models_from(&missing, &missing.join("migan.onnx"))
            .expect_err("missing directory must fail");
        assert!(error.contains("missing"), "unexpected error: {error}");
    }

    #[test]
    fn hash_mismatch_is_rejected() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("model.bin");
        fs::write(&file, b"hello").expect("write");
        let wrong = "0000000000000000000000000000000000000000000000000000000000000000";
        let error = verify_file(&file, 5, wrong).expect_err("wrong hash must fail");
        assert!(
            error.contains("sha256 mismatch"),
            "unexpected error: {error}"
        );
        verify_file(&file, 5, HELLO_SHA).expect("correct hash");

        let error = verify_file(&file, 6, HELLO_SHA).expect_err("wrong size must fail");
        assert!(error.contains("size mismatch"), "unexpected error: {error}");
    }

    #[test]
    fn absent_native_runtime_is_a_hard_error_not_a_fallback() {
        let temp = tempfile::tempdir().expect("tempdir");
        let error = require_native_ort(temp.path()).expect_err("absent native runtime must fail");
        assert!(
            error.contains("libonnxruntime.so"),
            "error must name the missing library: {error}"
        );
        assert!(
            error.contains("missing"),
            "error must say the library is missing: {error}"
        );
        assert!(
            error.contains("native library"),
            "error must name the native library directory: {error}"
        );

        let present = temp.path().join("libonnxruntime.so");
        fs::write(&present, b"elf").expect("write runtime");
        assert_eq!(
            require_native_ort(temp.path()).expect("present runtime resolves"),
            present
        );
    }

    #[test]
    fn ort_location_resolves_without_any_spine_model_call() {
        // The split-out runtime step alignment depends on: a directory
        // lookup plus the pinned filename, no spine models involved.
        let temp = tempfile::tempdir().expect("tempdir");
        let error =
            ensure_ort_dylib_in(temp.path()).expect_err("absent runtime must be a hard error");
        assert!(error.contains("libonnxruntime.so"), "unexpected: {error}");
        assert!(error.contains("missing"), "unexpected: {error}");
        assert!(error.contains("native library"), "unexpected: {error}");

        let present = temp.path().join("libonnxruntime.so");
        fs::write(&present, b"elf").expect("write runtime");
        assert_eq!(
            ensure_ort_dylib_in(temp.path()).expect("present runtime resolves"),
            present
        );

        // Host builds return the conventional name without a jniLibs slot.
        #[cfg(not(target_os = "android"))]
        assert_eq!(
            ensure_ort_dylib().expect("host runtime name"),
            PathBuf::from("libonnxruntime.so")
        );
    }

    #[test]
    fn cached_directory_is_reused_until_contents_change() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = temp.path().join(MODEL_DIR_NAME);
        fs::create_dir_all(&cache).expect("create cache");
        let entries = [("model.bin", 3u64, HELLO_SHA)];
        fs::write(cache.join("model.bin"), b"abc").expect("write model");
        fs::write(
            cache.join("verified.json"),
            manifest_document(MODEL_DIR_NAME, &entries),
        )
        .expect("write json");

        // Hash is not re-checked on the fast path; the manifest and size are.
        assert!(cache_valid(&cache, &entries));
        fs::write(cache.join("model.bin"), b"abcd").expect("grow model");
        assert!(!cache_valid(&cache, &entries));

        fs::write(cache.join("model.bin"), b"abc").expect("restore model");
        fs::remove_file(cache.join("verified.json")).expect("remove json");
        assert!(!cache_valid(&cache, &entries));
    }
}

/// Copy the panic logs into the app's own external files directory so they can
/// be read without a computer.
///
/// The panic hooks write to app-private storage, which nothing but a debug
/// bridge can reach. On a device whose app dies during page boot, the reader
/// has no way to send the message this file exists to carry. Mirroring at the
/// earliest point of every launch — before any IPC can panic — puts the
/// previous launch's panic text into the device's shared Download folder under
/// `PocketLibrary-logs/`, which any file manager opens from its front page.
///
/// Every failure is ignored: this must never be the thing that breaks a boot.
pub fn mirror_logs_to_external(app: &tauri::AppHandle, data_dir: &Path) {
    // The user's shared Download folder via MediaStore: a file manager shows it
    // on the front page, which is the point when the reader has no computer.
    // No permission is needed on API 30+ for files the app creates itself.
    use tauri_plugin_android_fs::{AndroidFsExt, PublicDir};
    let storage = app.android_fs().public_storage();
    for name in ["spine.log", "diagnostics.log"] {
        let source = if name == "spine.log" {
            log_path(data_dir)
        } else {
            data_dir.join(name)
        };
        let Ok(text) = fs::read_to_string(&source) else {
            continue;
        };
        let _ = storage.write_new(
            None,
            PublicDir::GeneralPurpose(tauri_plugin_android_fs::PublicGeneralPurposeDir::Download),
            format!("PocketLibrary-logs/{name}"),
            Some("text/plain"),
            text,
        );
    }
}
