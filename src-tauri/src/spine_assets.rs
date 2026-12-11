//! On-device spine model assets: hosted pack download, verify, install.
//!
//! The four spine files (PP-OCR detector and recogniser, OCR keys, MI-GAN
//! inpainting pipeline) no longer ship in the APK. They arrive as one
//! project-hosted pack — a single content-addressed `.zst` archive attached
//! to the GitHub release that introduces these pins — fetched through the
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

use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::asset_copy::{self, AssetSource, panic_text, verify_file};
use crate::packs::{self, PackTransport};

/// The spine bundle id. The installed directory under
/// `<app_data_dir>/spine/models/` carries this name, so the bundle id and
/// the model directory name are one value with one source.
pub const BUNDLE_ID: &str = "spine-v1";
/// Subdirectory under `<app_data_dir>/spine/models/` holding the verified set.
pub const MODEL_DIR_NAME: &str = BUNDLE_ID;

/// Size of the hosted pack archive, as built by
/// `scripts/stage-spine-android-assets.sh` (zstd -19 `--single-thread` over
/// the concatenated model files; the multithreaded encoder is not
/// byte-stable, which is why the release tooling pins the single-threaded
/// form).
pub(crate) const PACK_BYTES: u64 = 36_161_135;

/// SHA-256 of the hosted pack archive. This is the pin the fetcher verifies
/// the download against; the URL's content-addressed name is derived from
/// its first 16 hex characters.
pub(crate) const PACK_SHA256: &str =
    "20db4697ba29124a4f34a0032571bad7439cc1814ad2cca995dc9de87ed86611";

/// Project-hosted release assets only — never a third-party upstream URL.
const RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download";

/// File name of the downloaded pack inside its hash-keyed staging directory
/// (the directory name already carries the pack hash).
const PACK_LOCAL_NAME: &str = "pack.zst";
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

/// The installed size of the whole bundle: the sum of the pinned files
/// (2,432,880 + 10,690,752 + 26,250 + 28,079,181 = 41,229,063). The pack
/// catalog imports this instead of copying the sum.
pub(crate) const TOTAL_INSTALLED_BYTES: u64 = 2_432_880 + 10_690_752 + 26_250 + 28_079_181;

fn total_installed_bytes(entries: &[(&str, u64, &str)]) -> u64 {
    entries.iter().map(|entry| entry.1).sum()
}

/// The content-addressed pack file name for a packed SHA-256:
/// `<bundle id>-<sha256[:16]>.zst`.
pub(crate) fn pack_name() -> String {
    pack_name_for(PACK_SHA256)
}

fn pack_name_for(sha256: &str) -> String {
    let short = sha256.get(..16).unwrap_or(sha256);
    format!("{BUNDLE_ID}-{short}.zst")
}

/// The project-hosted pack URL for the pinned pack. Packs attach to the app
/// release tag carrying these pins, and every later release re-attaches the
/// same content-addressed name (the release tooling builds the pack from the
/// same pinned sources), so deriving the tag from this build's own version
/// always names a release that carries the pack this build expects.
pub(crate) fn pack_url() -> String {
    format!(
        "{RELEASES_DOWNLOAD_BASE}/v{}/{}",
        env!("CARGO_PKG_VERSION"),
        pack_name()
    )
}

/// The URL to download from: the derived project-release URL, unless a host
/// or dev build overrides the base with `SPINE_BUNDLE_BASE_URL` (a directory
/// base the content-addressed pack name is appended to).
fn pack_download_url() -> String {
    match std::env::var("SPINE_BUNDLE_BASE_URL") {
        Ok(base) if !base.is_empty() => {
            format!(
                "{}/{pack_name}",
                base.trim_end_matches('/'),
                pack_name = pack_name()
            )
        }
        _ => pack_url(),
    }
}

pub fn models_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("spine").join("models")
}

pub fn bundle_dir(app_data_dir: &Path) -> PathBuf {
    models_root(app_data_dir).join(BUNDLE_ID)
}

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

/// Read-only installed check for status: never downloads, extracts or
/// verifies hashes. On Android this is the verified-cache check alone; on a
/// host build it is the installed cache or the developer-provided files at
/// their pinned sizes. Because it re-reads the filesystem on every call, a
/// pack installed by a background download (or by a previous process) is
/// visible immediately — no stale in-memory error can hide it.
pub fn cache_ready(app_data_dir: &Path) -> bool {
    ready_model_paths(app_data_dir).is_some()
}

/// The model paths when the bundle is already installed, resolved read-only
/// (no download, no install). `None` when the pack is absent or stale. The
/// ONNX Runtime path in the returned set is the conventional name only —
/// loading the runtime belongs to [`ensure_models`], which sets
/// `ORT_DYLIB_PATH`; status display uses the model directory and sizes.
pub fn ready_model_paths(app_data_dir: &Path) -> Option<SpineModelPaths> {
    let cache = bundle_dir(app_data_dir);
    if cache_valid(&cache, &SPINE_MODELS) {
        return Some(paths_in(&cache));
    }
    #[cfg(not(target_os = "android"))]
    {
        host_ready_model_paths()
    }
    #[cfg(target_os = "android")]
    {
        None
    }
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

/// Resolve order, shared by the app and its tests: a verified cache first
/// (zero network — an upgraded app reuses the pack it already installed),
/// then the hosted pack download. There is no APK-asset step any more.
fn ensure_models_with(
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

/// Map the pinned files onto the shared asset installer, over the unpacked
/// payload files (each payload file is the installed file itself).
fn asset_specs<'a>(entries: &'a [(&'a str, u64, &'a str)]) -> Vec<asset_copy::Asset<'a>> {
    entries
        .iter()
        .map(|(name, bytes, sha)| asset_copy::Asset {
            name,
            zstd: false,
            bytes: *bytes,
            sha256: sha,
            local: name,
            installed_bytes: *bytes,
            installed_sha256: sha,
        })
        .collect()
}

/// An [`AssetSource`] over a plain directory: the unpacked pack payload.
struct DirAssets {
    root: PathBuf,
}

impl AssetSource for DirAssets {
    fn copy(&self, name: &str, dest: &Path) -> Result<(), String> {
        let source = self.root.join(name);
        fs::copy(&source, dest)
            .map(|_| ())
            .map_err(|error| format!("copy {}: {error}", source.display()))
    }
}

/// Split a verified pack into its payload files under `out_dir`, each
/// verified against its pinned size and SHA-256. The pack's own hash was
/// already verified by the fetcher; this is the second line of defence, and
/// any mismatch is an error — nothing unverified is adopted.
fn unpack_pack(pack: &Path, entries: &[(&str, u64, &str)], out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir)
        .map_err(|error| format!("create {}: {error}", out_dir.display()))?;
    let result = unpack_payload(pack, entries, out_dir);
    if result.is_err() {
        let _ = fs::remove_dir_all(out_dir);
    }
    result
}

fn unpack_payload(
    pack: &Path,
    entries: &[(&str, u64, &str)],
    out_dir: &Path,
) -> Result<(), String> {
    let input =
        File::open(pack).map_err(|error| format!("open pack {}: {error}", pack.display()))?;
    let mut decoder = zstd::stream::read::Decoder::new(input)
        .map_err(|error| format!("decode pack {}: {error}", pack.display()))?;
    let mut buffer = [0u8; 64 * 1024];
    for (name, expected, sha) in entries {
        let dest = out_dir.join(name);
        let mut written = 0u64;
        {
            let mut out = File::create(&dest)
                .map_err(|error| format!("create {}: {error}", dest.display()))?;
            while written < *expected {
                let want = std::cmp::min(buffer.len() as u64, expected - written) as usize;
                let read = decoder
                    .read(&mut buffer[..want])
                    .map_err(|error| format!("decode pack {}: {error}", pack.display()))?;
                if read == 0 {
                    return Err(format!(
                        "pack payload ended early at {name} ({written} of {expected} bytes)"
                    ));
                }
                out.write_all(&buffer[..read])
                    .map_err(|error| format!("write {}: {error}", dest.display()))?;
                written += read as u64;
            }
            out.flush()
                .map_err(|error| format!("flush {}: {error}", dest.display()))?;
        }
        verify_file(&dest, *expected, sha)?;
    }
    let mut extra = [0u8; 1];
    if decoder
        .read(&mut extra)
        .map_err(|error| format!("decode pack {}: {error}", pack.display()))?
        != 0
    {
        return Err("pack payload has trailing bytes after the pinned files".to_owned());
    }
    Ok(())
}

/// Download fallback entry point: one download at a time for this pack
/// root, then the shared fetcher. Blocking; the worker calls it.
fn download_bundle(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<SpineModelPaths, String> {
    let transport = packs::WreqTransport::new()?;
    let lock = packs::download_lock(&models_root(app_data_dir));
    let _download_guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    tauri::async_runtime::block_on(download_pack_with(
        &transport,
        app_data_dir,
        &SPINE_MODELS,
        PACK_BYTES,
        PACK_SHA256,
        &pack_download_url(),
        packs::available_bytes(app_data_dir),
        cancel,
        progress,
    ))
}

/// The pack download path, over an injected transport (the test seam mirrors
/// `ensure_models_with`'s injected download closure, one level down). The
/// pack lands in the pack-hash-keyed download staging directory, is
/// hash-verified by the fetcher (delete-and-retry-once on mismatch), then
/// unpacked and installed through the shared asset path into a second
/// hash-keyed staging directory, and renamed over the cache only once every
/// installed file verifies — a failure at any step leaves an existing
/// verified install untouched.
async fn download_pack_with<T: PackTransport + ?Sized>(
    transport: &T,
    app_data_dir: &Path,
    entries: &[(&str, u64, &str)],
    pack_bytes: u64,
    pack_sha256: &str,
    url: &str,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<SpineModelPaths, String> {
    let root = models_root(app_data_dir);
    let staging = packs::download_staging_dir(&root, BUNDLE_ID, pack_sha256);
    let pack_file = staging.join(PACK_LOCAL_NAME);

    // Reuse a pack file a previous attempt already fetched whole (e.g. it
    // was cancelled during unpacking); otherwise fetch through the shared
    // Range-resume fetcher, whose storage guard (installed + incoming pack
    // bytes + headroom) runs before the `.part` grows.
    if verify_file(&pack_file, pack_bytes, pack_sha256).is_ok() {
        progress.store(pack_bytes, Ordering::SeqCst);
    } else {
        let part = packs::download_part(
            transport,
            &pack_name_for(pack_sha256),
            url,
            &staging,
            PACK_LOCAL_NAME,
            pack_bytes,
            pack_sha256,
            total_installed_bytes(entries),
            pack_bytes,
            available,
            cancel,
            progress,
            0,
        )
        .await?;
        fs::rename(&part, &pack_file)
            .map_err(|error| format!("install {}: {error}", pack_file.display()))?;
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    let unpacked = staging.join("unpacked");
    let _ = fs::remove_dir_all(&unpacked);
    unpack_pack(&pack_file, entries, &unpacked)?;

    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    let install_staging = packs::install_staging_dir(&root, BUNDLE_ID, pack_sha256);
    let _ = fs::remove_dir_all(&install_staging);
    let specs = asset_specs(entries);
    if !asset_copy::install_assets(
        &specs,
        &DirAssets {
            root: unpacked.clone(),
        },
        &install_staging,
    )? {
        return Err(format!(
            "pack {} unpacked without its pinned files",
            pack_name_for(pack_sha256)
        ));
    }

    asset_copy::install_verified_dir(
        &install_staging,
        &bundle_dir(app_data_dir),
        BUNDLE_ID,
        &manifest_document(BUNDLE_ID, entries),
    )?;

    // The installed cache is verified now; the pack bytes have served their
    // purpose, so the download staging does not keep a second copy of the
    // models beside it.
    let _ = fs::remove_file(&pack_file);
    let _ = fs::remove_dir_all(&unpacked);
    let _ = packs::gc_pack_root(
        &root,
        &packs::GcOptions {
            pinned_bundle_id: BUNDLE_ID,
            active_pack_sha256: pack_sha256,
            replacement_verified: true,
        },
    );
    progress.store(total_installed_bytes(entries), Ordering::SeqCst);
    Ok(paths_in(&bundle_dir(app_data_dir)))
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
fn host_model_dirs() -> (PathBuf, PathBuf) {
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
    (models_dir, migan)
}

#[cfg(not(target_os = "android"))]
fn host_ensure_models() -> Result<SpineModelPaths, String> {
    let (models_dir, migan) = host_model_dirs();
    host_ensure_models_from(&models_dir, &migan)
}

/// Read-only host check behind `ready_model_paths`: the developer-provided
/// files at their pinned sizes (existence and length only — hashing them on
/// every status call would be waste, and the generation path hash-verifies
/// via [`host_ensure_models_from`] before loading anything).
#[cfg(not(target_os = "android"))]
fn host_ready_model_paths() -> Option<SpineModelPaths> {
    let (models_dir, migan) = host_model_dirs();
    let paths = SpineModelPaths {
        det: models_dir.join("det.onnx"),
        rec: models_dir.join("rec.onnx"),
        keys: models_dir.join("keys.txt"),
        migan,
        ort_dylib: models_dir.join("libonnxruntime.so"),
    };
    let sized = [&paths.det, &paths.rec, &paths.keys, &paths.migan]
        .into_iter()
        .zip(SPINE_MODELS.iter())
        .all(|(path, (_, bytes, _))| {
            fs::metadata(path)
                .map(|meta| meta.is_file() && meta.len() == *bytes)
                .unwrap_or(false)
        });
    sized.then_some(paths)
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

    // -- Pack tests (mirroring align_assets) ---------------------------------

    use crate::packs::{PackStream, PackTransport};
    use std::collections::VecDeque;
    use std::pin::Pin;

    const DET_RAW: &[u8] = b"detector fixture\n";
    const DET_SHA: &str = "2c30b9eff393b3e029a9266650fe0d1c795188c0526fd3f65859558704b3f2ec";
    const KEYS_RAW: &[u8] = b"keys fixture\n";
    const KEYS_SHA: &str = "8598e9a1e0d013a198e706fee093b3760ccb5a25708d23f8e1f68c556841bc64";
    const PACK_URL_TEST: &str = "https://example.test/spine-pack.zst";

    /// The shipped bundle, scaled down to two tiny files.
    fn test_entries() -> [(&'static str, u64, &'static str); 2] {
        [
            ("det.onnx", DET_RAW.len() as u64, DET_SHA),
            ("keys.txt", KEYS_RAW.len() as u64, KEYS_SHA),
        ]
    }

    /// Build a fixture pack: one zstd frame over the concatenated payload
    /// files, exactly the shipped format.
    fn fixture_pack(entries: &[(&str, u64, &str)]) -> (Vec<u8>, String) {
        let mut payload = Vec::new();
        for (name, _, _) in entries {
            let raw = match *name {
                "det.onnx" => DET_RAW,
                "keys.txt" => KEYS_RAW,
                other => panic!("unknown fixture file {other}"),
            };
            payload.extend_from_slice(raw);
        }
        let pack = zstd::encode_all(&payload[..], 19).expect("compress fixture pack");
        let sha = asset_copy::sha256_hex(&pack);
        (pack, sha)
    }

    struct FakeResponse {
        status: u16,
        chunks: Vec<Result<Vec<u8>, String>>,
    }

    /// Scripted transport: records every URL and range request, plays back
    /// the queued responses in order.
    #[derive(Default)]
    struct FakeTransport {
        responses: Mutex<VecDeque<FakeResponse>>,
        requests: Mutex<Vec<(String, Option<u64>)>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<FakeResponse>) -> Self {
            Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<(String, Option<u64>)> {
            self.requests.lock().expect("requests").clone()
        }

        fn ranges(&self) -> Vec<Option<u64>> {
            self.requests()
                .into_iter()
                .map(|(_, range)| range)
                .collect()
        }
    }

    impl PackTransport for FakeTransport {
        fn fetch<'a>(
            &'a self,
            url: &'a str,
            range_from: Option<u64>,
        ) -> Pin<Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>>
        {
            self.requests
                .lock()
                .expect("requests")
                .push((url.to_owned(), range_from));
            let response = self
                .responses
                .lock()
                .expect("responses")
                .pop_front()
                .expect("fake transport ran out of scripted responses");
            Box::pin(async move {
                let stream: PackStream = Box::pin(futures_util::stream::iter(response.chunks));
                Ok((response.status, stream))
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_download(
        transport: &FakeTransport,
        app_data_dir: &Path,
        entries: &[(&str, u64, &str)],
        pack_bytes: u64,
        pack_sha256: &str,
        available: Option<u64>,
        cancel: &AtomicBool,
        progress: &AtomicU64,
    ) -> Result<SpineModelPaths, String> {
        tauri::async_runtime::block_on(download_pack_with(
            transport,
            app_data_dir,
            entries,
            pack_bytes,
            pack_sha256,
            PACK_URL_TEST,
            available,
            cancel,
            progress,
        ))
    }

    fn whole(bytes: &[u8]) -> FakeResponse {
        FakeResponse {
            status: 200,
            chunks: vec![Ok(bytes.to_vec())],
        }
    }

    #[test]
    fn manifest_bundle_id_and_pack_pin_are_pinned() {
        assert_eq!(BUNDLE_ID, "spine-v1");
        assert_eq!(MODEL_DIR_NAME, "spine-v1");
        assert_eq!(
            SPINE_MODELS,
            [
                (
                    "det.onnx",
                    2_432_880,
                    "3439588c030faea393a54515f51e983d8e155b19a2e8aba7891934c1cf0de526"
                ),
                (
                    "rec.onnx",
                    10_690_752,
                    "897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615"
                ),
                (
                    "keys.txt",
                    26_250,
                    "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492"
                ),
                (
                    "migan_pipeline_v2.onnx",
                    28_079_181,
                    "6f1f3530a1a2324b19752018ce756088b07973cda8d7d890034ace5c8a48c40b"
                ),
            ]
        );
        assert_eq!(total_installed_bytes(&SPINE_MODELS), 41_229_063);
        assert_eq!(TOTAL_INSTALLED_BYTES, 41_229_063);
        // The hosted pack pin (single-threaded zstd -19 of the concatenated
        // files, built by scripts/stage-spine-android-assets.sh).
        assert_eq!(PACK_BYTES, 36_161_135);
        assert_eq!(
            PACK_SHA256,
            "20db4697ba29124a4f34a0032571bad7439cc1814ad2cca995dc9de87ed86611"
        );
    }

    #[test]
    fn pack_name_and_url_are_content_addressed_on_project_releases() {
        assert_eq!(pack_name(), "spine-v1-20db4697ba29124a.zst");
        assert_eq!(
            pack_url(),
            "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/\
             v0.4.0/spine-v1-20db4697ba29124a.zst"
        );
    }

    #[test]
    fn a_pack_download_installs_the_pinned_bundle_flat() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let split = 5;
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 200,
            chunks: vec![Ok(pack[..split].to_vec()), Ok(pack[split..].to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let paths = run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("install from the pack");

        // Flat installed layout matching paths_in/engine expectations.
        assert_eq!(paths.det, bundle_dir(temp.path()).join("det.onnx"));
        assert_eq!(paths.keys, bundle_dir(temp.path()).join("keys.txt"));
        assert_eq!(fs::read(&paths.det).unwrap(), DET_RAW);
        assert_eq!(fs::read(&paths.keys).unwrap(), KEYS_RAW);
        let cache = bundle_dir(temp.path());
        assert!(cache_valid(&cache, &entries));
        assert_eq!(
            fs::read_to_string(cache.join("verified.json")).unwrap(),
            manifest_document(BUNDLE_ID, &entries)
        );
        assert_eq!(
            transport.requests(),
            vec![(PACK_URL_TEST.to_owned(), None)],
            "exactly one pack request, no range on a fresh download"
        );
        assert_eq!(
            progress.load(Ordering::SeqCst),
            total_installed_bytes(&entries),
            "completion reports the installed total"
        );
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        assert!(
            !staging.join(PACK_LOCAL_NAME).exists(),
            "pack file cleaned up"
        );
    }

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
    fn a_pack_download_resumes_its_part_by_range() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let first = FakeTransport::new(vec![whole(&pack[..8])]);
        let error = run_download(
            &first,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("a short read must fail");
        assert!(error.contains("ended at 8 bytes"), "unexpected: {error}");
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        let part = packs::part_path(&staging, PACK_LOCAL_NAME, &sha);
        assert_eq!(
            fs::read(&part).unwrap(),
            pack[..8],
            "the part is kept for resume"
        );
        assert!(!cache_valid(&bundle_dir(temp.path()), &entries));

        let second = FakeTransport::new(vec![FakeResponse {
            status: 206,
            chunks: vec![Ok(pack[8..].to_vec())],
        }]);
        let paths = run_download(
            &second,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("resume installs");
        assert_eq!(second.ranges(), vec![Some(8)]);
        assert_eq!(fs::read(&paths.det).unwrap(), DET_RAW);
        assert_eq!(fs::read(&paths.keys).unwrap(), KEYS_RAW);
    }

    #[test]
    fn an_already_downloaded_pack_is_reused_without_network() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        fs::create_dir_all(&staging).expect("staging");
        fs::write(staging.join(PACK_LOCAL_NAME), &pack).expect("saved pack");

        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let paths = run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("install from the saved pack");
        assert!(transport.requests().is_empty(), "no request was made");
        assert_eq!(fs::read(&paths.det).unwrap(), DET_RAW);
    }

    #[test]
    fn a_cancelled_pack_download_keeps_its_part_and_installs_nothing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(true);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("cancelled");
        assert_eq!(error, "cancelled");
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        let part = packs::part_path(&staging, PACK_LOCAL_NAME, &sha);
        assert!(part.exists(), "the part is kept for a later resume");
        assert!(!cache_valid(&bundle_dir(temp.path()), &entries));
    }

    #[test]
    fn a_hash_mismatched_pack_is_an_error_never_adopted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let mut wrong = pack.clone();
        wrong[0] ^= 0xff;
        let transport = FakeTransport::new(vec![whole(&wrong), whole(&wrong)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("a corrupted pack must fail");
        assert!(error.contains("pinned hash"), "unexpected: {error}");
        assert_eq!(transport.ranges(), vec![None, None], "exactly one retry");
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        assert!(
            !packs::part_path(&staging, PACK_LOCAL_NAME, &sha).exists(),
            "the corrupt part was deleted"
        );
        assert!(!staging.join(PACK_LOCAL_NAME).exists());
        assert!(!cache_valid(&bundle_dir(temp.path()), &entries));
    }

    #[test]
    fn a_tampered_pack_payload_is_an_error_never_adopted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        // A pack whose own hash verifies (served under its own pin) but
        // whose payload is not the pinned files: unpacking must reject it.
        // Keep the total payload length so the split reaches verification.
        let mut payload = DET_RAW.to_vec();
        payload.extend_from_slice(b"a different keys payload!!");
        let pack = zstd::encode_all(&payload[..], 19).expect("compress");
        let sha = asset_copy::sha256_hex(&pack);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("a tampered payload must fail");
        assert!(error.contains("sha256 mismatch"), "unexpected: {error}");
        assert!(!cache_valid(&bundle_dir(temp.path()), &entries));
    }

    #[test]
    fn a_failed_pack_install_leaves_the_existing_verified_install_untouched() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let good = FakeTransport::new(vec![whole(&pack)]);
        run_download(
            &good,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("initial install");
        let cache = bundle_dir(temp.path());
        assert!(cache_valid(&cache, &entries));

        // A replacement pack with a tampered payload fails verification in
        // staging, so the working install must stay exactly as it was.
        let mut payload = DET_RAW.to_vec();
        payload.extend_from_slice(b"a different keys payload!!");
        let bad_pack = zstd::encode_all(&payload[..], 19).expect("compress");
        let bad_sha = asset_copy::sha256_hex(&bad_pack);
        let bad = FakeTransport::new(vec![whole(&bad_pack)]);
        let error = run_download(
            &bad,
            temp.path(),
            &entries,
            bad_pack.len() as u64,
            &bad_sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("the corrupted replacement must fail");
        assert!(error.contains("sha256 mismatch"), "unexpected: {error}");

        assert!(
            cache_valid(&cache, &entries),
            "the existing verified install is untouched"
        );
        assert_eq!(fs::read(cache.join("det.onnx")).unwrap(), DET_RAW);
        assert_eq!(fs::read(cache.join("keys.txt")).unwrap(), KEYS_RAW);
    }

    #[test]
    fn the_storage_guard_refuses_before_any_pack_bytes_download() {
        let temp = tempfile::tempdir().expect("tempdir");
        let entries = test_entries();
        let (pack, sha) = fixture_pack(&entries);
        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &entries,
            pack.len() as u64,
            &sha,
            Some(1),
            &cancel,
            &progress,
        )
        .expect_err("no room for installed + incoming + headroom must be refused");
        assert!(error.contains("MB free"), "unexpected: {error}");
        assert!(transport.requests().is_empty(), "no request was made");
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        assert!(
            !staging.exists(),
            "not even the staging directory was created"
        );
        assert!(!cache_valid(&bundle_dir(temp.path()), &entries));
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
