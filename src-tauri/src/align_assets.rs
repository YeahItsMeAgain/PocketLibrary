//! The alignment model bundle: vendored install, download fallback, verify.
//!
//! The bundle is wav2vec2-base-960h, int8 ONNX, with its vocabulary. Android
//! APKs ship it under `assets/align/` (the model as a zstd frame, the small
//! JSON files as-is); on first use it is copied into
//! `<app data>/align/models/<bundle id>/`, verified by size and SHA-256 and
//! cached, with no network. The download path remains only for a build that
//! genuinely lacks the asset (host/dev), resuming a partial file with an HTTP
//! range and leaving `.part` files behind so a cancel continues later. A build
//! with the asset never downloads: a corrupted asset is an error, not a reason
//! to fetch a third-party copy.
//!
//! Host development may point `ALIGN_MODELS_DIR` at an already downloaded
//! directory; that path is used as-is and never requires a network.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt as _;
use serde::Serialize;

use crate::asset_copy::{self, AssetSource};

/// Must match the ADR 0009 bundle id. `-en` is load-bearing.
pub const BUNDLE_ID: &str = "align-wav2vec2-base960h-int8-en-v1";

const DEFAULT_BASE_URL: &str = "https://huggingface.co/Xenova/wav2vec2-base-960h/resolve/main/";
/// Keep this much free after the bundle so the first audio decode is safe.
const STORAGE_HEADROOM: u64 = 64 * 1024 * 1024;
const VERIFIED_FILE: &str = "verified.json";

/// Serialise bundle resolution so two callers cannot install into the same
/// cache directory at once.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

struct BundleFile {
    /// Path inside the upstream repository (download fallback only).
    remote: &'static str,
    /// Flat file name in the installed bundle.
    local: &'static str,
    /// Size and SHA-256 of the installed (decompressed) file.
    bytes: u64,
    sha256: &'static str,
    /// Path inside the APK, when this build vendors the file.
    asset: Option<&'static str>,
    /// Size and SHA-256 of the asset bytes themselves, when it is compressed.
    packed: Option<(u64, &'static str)>,
}

/// The files that ship as one bundle. Sizes and hashes are the upstream
/// artefacts, checked before the model is ever loaded, and the vendored copy
/// matches them bit for bit after decompression.
const BUNDLE: [BundleFile; 4] = [
    BundleFile {
        remote: "onnx/model_quantized.onnx",
        local: "model.onnx",
        // Re-pinned 2026-11-30: Xenova replaced the quantised weights upstream
        // (95,212,816 -> 95,286,046 bytes). The APK now ships this file, so a
        // third-party republish can no longer break an installed build.
        bytes: 95_286_046,
        sha256: "cd5040c147381580ed73258143dd8e0c28e800a09e74ee42ee2b3e8cb4d760a3",
        asset: Some("align/model.onnx.zst"),
        // zstd -19 of the same file: 60,950,669 bytes (36% smaller).
        packed: Some((
            60_950_669,
            "b460e98116cd99ae01b5bc56f4fab1e871b1aa2533d2cf539d306025c8e73ce6",
        )),
    },
    BundleFile {
        remote: "config.json",
        local: "config.json",
        bytes: 2_094,
        sha256: "ceff8f92e6670ad3633779bd43b3559628c1a64b0868ef6046b23d62b85c69d5",
        asset: Some("align/config.json"),
        packed: None,
    },
    BundleFile {
        remote: "preprocessor_config.json",
        local: "preprocessor_config.json",
        bytes: 215,
        sha256: "8cdfd65ff4115423185a1512bdae100e2e0cd744f5b322417429944aaafd0827",
        asset: Some("align/preprocessor_config.json"),
        packed: None,
    },
    BundleFile {
        remote: "vocab.json",
        local: "vocab.json",
        bytes: 358,
        sha256: "4178db26b3c7570f6a47f14ac6a1c7b32950b8c2800fb097287e53776934f1c5",
        asset: Some("align/vocab.json"),
        packed: None,
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignModelPaths {
    pub model: PathBuf,
    pub vocab: PathBuf,
}

/// What the chip and Settings can say about the bundle.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignModelStatus {
    /// "missing" | "downloading" | "ready" | "error"
    pub state: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
}

fn total_bytes(files: &[BundleFile]) -> u64 {
    files.iter().map(|file| file.bytes).sum()
}

impl AlignModelStatus {
    pub fn missing() -> Self {
        Self {
            state: "missing".to_owned(),
            received_bytes: 0,
            total_bytes: total_bytes(&BUNDLE),
            error: None,
        }
    }

    pub fn ready() -> Self {
        Self {
            state: "ready".to_owned(),
            received_bytes: total_bytes(&BUNDLE),
            total_bytes: total_bytes(&BUNDLE),
            error: None,
        }
    }
}

pub fn models_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("align").join("models")
}

pub fn bundle_dir(app_data_dir: &Path) -> PathBuf {
    models_root(app_data_dir).join(BUNDLE_ID)
}

fn download_staging_dir(app_data_dir: &Path) -> PathBuf {
    models_root(app_data_dir).join(format!(".{BUNDLE_ID}.download"))
}

fn manifest_document(files: &[BundleFile]) -> String {
    let files: Vec<serde_json::Value> = files
        .iter()
        .map(|file| {
            serde_json::json!({
                "name": file.local,
                "bytes": file.bytes,
                "sha256": file.sha256,
            })
        })
        .collect();
    serde_json::json!({
        "schema": 1,
        "bundleId": BUNDLE_ID,
        "files": files,
    })
    .to_string()
}

/// True when the installed directory matches the manifest and file sizes.
pub fn bundle_ready(app_data_dir: &Path) -> bool {
    bundle_ready_in(&bundle_dir(app_data_dir), &BUNDLE)
}

fn bundle_ready_in(dir: &Path, files: &[BundleFile]) -> bool {
    let Ok(verified) = fs::read_to_string(dir.join(VERIFIED_FILE)) else {
        return false;
    };
    if verified != manifest_document(files) {
        return false;
    }
    files.iter().all(|file| {
        fs::metadata(dir.join(file.local))
            .map(|meta| meta.is_file() && meta.len() == file.bytes)
            .unwrap_or(false)
    })
}

fn paths_in(dir: &Path) -> AlignModelPaths {
    AlignModelPaths {
        model: dir.join("model.onnx"),
        vocab: dir.join("vocab.json"),
    }
}

/// Host development: use a directory that already contains the bundle files.
pub fn host_models() -> Option<AlignModelPaths> {
    let dir = std::env::var_os("ALIGN_MODELS_DIR").map(PathBuf::from)?;
    let model = ["model.onnx", "model_int8.onnx"]
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())?;
    let vocab = dir.join("vocab.json");
    if !vocab.is_file() {
        return None;
    }
    Some(AlignModelPaths { model, vocab })
}

pub fn model_paths(app_data_dir: &Path) -> Option<AlignModelPaths> {
    if let Some(paths) = host_models() {
        return Some(paths);
    }
    bundle_ready(app_data_dir).then(|| paths_in(&bundle_dir(app_data_dir)))
}

pub fn model_status(app_data_dir: &Path) -> AlignModelStatus {
    if model_paths(app_data_dir).is_some() {
        AlignModelStatus::ready()
    } else {
        AlignModelStatus::missing()
    }
}

/// Free bytes on the volume holding `path`, when the platform can answer.
#[cfg(unix)]
fn available_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            return None;
        }
    }
    let c_path = CString::new(probe.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statvfs` only writes into the provided struct and reads the
    // NUL-terminated path; both are valid for the duration of the call.
    unsafe {
        let mut stats: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c_path.as_ptr(), &mut stats) != 0 {
            return None;
        }
        Some((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
    }
}

#[cfg(not(unix))]
fn available_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Refuse a download that would leave the device without room for one decode.
pub fn storage_guard(app_data_dir: &Path, needed: u64) -> Result<(), String> {
    let Some(available) = available_bytes(app_data_dir) else {
        return Ok(());
    };
    let required = needed.saturating_add(STORAGE_HEADROOM);
    if available < required {
        return Err(format!(
            "The alignment model needs {} MB free; only {} MB is available.",
            required / (1024 * 1024),
            available / (1024 * 1024)
        ));
    }
    Ok(())
}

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
    let result = ensure_bundle_with(
        app_data_dir,
        &BUNDLE,
        asset_copy::apk_asset_source(),
        cancel,
        || {
            storage_guard(app_data_dir, total_bytes(&BUNDLE))?;
            tauri::async_runtime::block_on(download_bundle(app_data_dir, cancel, progress))
        },
    );
    if result.is_ok() {
        progress.store(total_bytes(&BUNDLE), Ordering::SeqCst);
    }
    result
}

/// Resolve order, shared by the app and its tests: a verified cache first, then
/// the APK's vendored copy, then the network. `assets` is None (or the APK has
/// no bundle) only on a build or a platform that ships nothing.
fn ensure_bundle_with(
    app_data_dir: &Path,
    files: &[BundleFile],
    assets: Option<&dyn AssetSource>,
    cancel: &AtomicBool,
    download: impl FnOnce() -> Result<AlignModelPaths, String>,
) -> Result<AlignModelPaths, String> {
    let cache = models_root(app_data_dir).join(BUNDLE_ID);
    if bundle_ready_in(&cache, files) {
        return Ok(paths_in(&cache));
    }

    if let Some(assets) = assets
        && let Some(specs) = asset_specs(files)
    {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_owned());
        }
        storage_guard(app_data_dir, install_bytes(files))?;
        let staged = models_root(app_data_dir).join(format!(".{BUNDLE_ID}.install"));
        let _ = fs::remove_dir_all(&staged);
        if asset_copy::install_assets(&specs, assets, &staged)? {
            fs::write(staged.join(VERIFIED_FILE), manifest_document(files))
                .map_err(|error| format!("write verified.json: {error}"))?;
            install_dir(&staged, &cache, BUNDLE_ID)?;
            return Ok(paths_in(&cache));
        }
    }

    download()
}

/// Map the bundle manifest onto the shared asset installer. None when this
/// build vendors no asset at all, so the caller downloads instead.
fn asset_specs(files: &[BundleFile]) -> Option<Vec<asset_copy::Asset<'_>>> {
    files
        .iter()
        .map(|file| {
            let name = file.asset?;
            let (bytes, sha256) = file.packed.unwrap_or((file.bytes, file.sha256));
            Some(asset_copy::Asset {
                name,
                zstd: file.packed.is_some(),
                bytes,
                sha256,
                local: file.local,
                installed_bytes: file.bytes,
                installed_sha256: file.sha256,
            })
        })
        .collect()
}

/// Peak disk an APK install needs: each compressed frame is held beside the
/// decompressed file until that file is verified.
fn install_bytes(files: &[BundleFile]) -> u64 {
    files
        .iter()
        .map(|file| file.bytes + file.packed.map(|packed| packed.0).unwrap_or(0))
        .sum()
}

async fn download_bundle(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<AlignModelPaths, String> {
    let base =
        std::env::var("ALIGN_BUNDLE_BASE_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_owned());
    let staging = download_staging_dir(app_data_dir);
    fs::create_dir_all(&staging)
        .map_err(|error| format!("create {}: {error}", staging.display()))?;

    let client = wreq::Client::builder()
        .http1_only()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .redirect(wreq::redirect::Policy::limited(8))
        .build()
        .map_err(|error| format!("build download client: {error}"))?;

    let mut total_done = 0u64;
    for file in &BUNDLE {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_owned());
        }
        let destination = staging.join(file.local);
        if asset_copy::verify_file(&destination, file.bytes, file.sha256).is_ok() {
            total_done = total_done.saturating_add(file.bytes);
            progress.store(total_done, Ordering::SeqCst);
            continue;
        }
        let part = staging.join(format!("{}.part", file.local));
        download_file(
            &client,
            &format!("{base}{}", file.remote),
            &part,
            file,
            cancel,
            progress,
            total_done,
        )
        .await?;
        asset_copy::verify_file(&part, file.bytes, file.sha256)?;
        fs::rename(&part, &destination)
            .map_err(|error| format!("install {}: {error}", destination.display()))?;
        total_done = total_done.saturating_add(file.bytes);
        progress.store(total_done, Ordering::SeqCst);
    }

    fs::write(staging.join(VERIFIED_FILE), manifest_document(&BUNDLE))
        .map_err(|error| format!("write verified.json: {error}"))?;
    install_dir(&staging, &bundle_dir(app_data_dir), BUNDLE_ID)?;
    Ok(paths_in(&bundle_dir(app_data_dir)))
}

async fn download_file(
    client: &wreq::Client,
    url: &str,
    part: &Path,
    file: &BundleFile,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<(), String> {
    let mut existing = fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
    if existing >= file.bytes {
        let _ = fs::remove_file(part);
        existing = 0;
    }
    let mut request = client
        .get(url)
        .header(wreq::header::ACCEPT_ENCODING, "identity");
    if existing > 0 {
        request = request.header(wreq::header::RANGE, format!("bytes={existing}-"));
    }
    let response = request
        .send()
        .await
        .map_err(|error| format!("download {}: {error}", file.remote))?;
    let status = response.status();
    if !(status.is_success() || status.as_u16() == 206) {
        return Err(format!("download {} answered {status}", file.remote));
    }
    if status.as_u16() != 206 && existing > 0 {
        // The server ignored the range: restart honestly from zero.
        existing = 0;
        let _ = fs::remove_file(part);
    }
    let mut out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .map_err(|error| format!("open {}: {error}", part.display()))?;
    progress.store(already_done.saturating_add(existing), Ordering::SeqCst);
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_owned());
        }
        let chunk = chunk.map_err(|error| format!("download {}: {error}", file.remote))?;
        out.write_all(&chunk)
            .map_err(|error| format!("write {}: {error}", part.display()))?;
        existing = existing.saturating_add(chunk.len() as u64);
        progress.store(already_done.saturating_add(existing), Ordering::SeqCst);
    }
    out.flush()
        .map_err(|error| format!("flush {}: {error}", part.display()))?;
    if existing != file.bytes {
        return Err(format!(
            "{} ended at {existing} bytes, expected {}",
            file.remote, file.bytes
        ));
    }
    Ok(())
}

/// Install a verified staging directory with one rename.
fn install_dir(staged: &Path, target: &Path, tag: &str) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent", target.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    if target.exists() {
        let backup = parent.join(format!(".{tag}.old-{}", std::process::id()));
        let _ = fs::remove_dir_all(&backup);
        fs::rename(target, &backup)
            .map_err(|error| format!("move old {} aside: {error}", target.display()))?;
        match fs::rename(staged, target) {
            Ok(()) => {
                let _ = fs::remove_dir_all(&backup);
                Ok(())
            }
            Err(error) => {
                let _ = fs::rename(&backup, target);
                Err(format!("install {}: {error}", target.display()))
            }
        }
    } else {
        fs::rename(staged, target).map_err(|error| format!("install {}: {error}", target.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset_copy::{sha256_file, verify_file};

    /// `zstd -19` of [`MODEL_RAW`]; the installed form is what is verified.
    const MODEL_RAW: &[u8] = b"alignment model fixture\n";
    const MODEL_PACKED: &[u8] = &[
        0x28, 0xb5, 0x2f, 0xfd, 0x24, 0x18, 0xc1, 0x00, 0x00, 0x61, 0x6c, 0x69, 0x67, 0x6e, 0x6d,
        0x65, 0x6e, 0x74, 0x20, 0x6d, 0x6f, 0x64, 0x65, 0x6c, 0x20, 0x66, 0x69, 0x78, 0x74, 0x75,
        0x72, 0x65, 0x0a, 0x61, 0x79, 0x2b, 0x36,
    ];
    const MODEL_SHA: &str = "dce242a0e301f379c71daa967eec9c562148f04e82c869fd00a2c79b66b45b12";
    const MODEL_PACKED_SHA: &str =
        "57075575abd1d4d195994871bf2e96aebd6e3850fc33976fd4664966c59c09e4";
    const VOCAB: &[u8] = b"vocab fixture\n";
    const VOCAB_SHA: &str = "30f7608e49f591748540324d8cf090f7d1e8395a48335b2279038ceead6f26b5";

    /// The shipped bundle, scaled down to two tiny files.
    fn test_bundle() -> [BundleFile; 2] {
        [
            BundleFile {
                remote: "model",
                local: "model.onnx",
                bytes: MODEL_RAW.len() as u64,
                sha256: MODEL_SHA,
                asset: Some("align/model.onnx.zst"),
                packed: Some((MODEL_PACKED.len() as u64, MODEL_PACKED_SHA)),
            },
            BundleFile {
                remote: "vocab.json",
                local: "vocab.json",
                bytes: VOCAB.len() as u64,
                sha256: VOCAB_SHA,
                asset: Some("align/vocab.json"),
                packed: None,
            },
        ]
    }

    struct TestAssets {
        root: PathBuf,
    }

    impl AssetSource for TestAssets {
        fn copy(&self, name: &str, dest: &Path) -> Result<(), String> {
            let source = self.root.join(name);
            if !source.is_file() {
                return Err(format!("no such asset: {name}"));
            }
            fs::copy(&source, dest)
                .map(|_| ())
                .map_err(|error| format!("copy {name}: {error}"))
        }
    }

    fn write_assets(root: &Path, model: &[u8], vocab: &[u8]) {
        fs::create_dir_all(root.join("align")).expect("asset dir");
        fs::write(root.join("align/model.onnx.zst"), model).expect("write model");
        fs::write(root.join("align/vocab.json"), vocab).expect("write vocab");
    }

    #[test]
    fn manifest_and_bundle_id_are_pinned() {
        assert_eq!(BUNDLE_ID, "align-wav2vec2-base960h-int8-en-v1");
        assert_eq!(BUNDLE.len(), 4);
        assert!(manifest_document(&BUNDLE).contains(BUNDLE_ID));
        // The vendored copy must decompress to exactly the pinned model.
        assert_eq!(BUNDLE[0].bytes, 95_286_046);
        assert_eq!(BUNDLE[0].packed.expect("model is compressed").0, 60_950_669);
    }

    #[test]
    fn verification_rejects_a_size_or_hash_change() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("model.bin");
        fs::write(&file, b"hello").expect("write");
        let sha = sha256_file(&file).expect("hash");
        verify_file(&file, 5, &sha).expect("valid");
        assert!(verify_file(&file, 6, &sha).is_err());
        assert!(verify_file(&file, 5, "00").is_err());
    }

    #[test]
    fn a_missing_or_stale_verified_file_is_not_ready() {
        let temp = tempfile::tempdir().expect("tempdir");
        assert!(!bundle_ready(temp.path()));
        let dir = bundle_dir(temp.path());
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join(VERIFIED_FILE), "{}").expect("write");
        assert!(!bundle_ready(temp.path()));
    }

    #[test]
    fn storage_guard_always_allows_a_small_bundle() {
        let temp = tempfile::tempdir().expect("tempdir");
        assert!(storage_guard(temp.path(), 1).is_ok());
    }

    #[test]
    fn a_vendored_bundle_installs_verifies_and_is_used() {
        let temp = tempfile::tempdir().expect("tempdir");
        let assets_dir = temp.path().join("assets");
        write_assets(&assets_dir, MODEL_PACKED, VOCAB);
        let assets = TestAssets { root: assets_dir };
        let files = test_bundle();
        let cancel = AtomicBool::new(false);

        let paths = ensure_bundle_with(temp.path(), &files, Some(&assets), &cancel, || {
            panic!("a vendored bundle must not download")
        })
        .expect("install from the APK");

        assert_eq!(fs::read(&paths.model).unwrap(), MODEL_RAW);
        assert_eq!(fs::read(&paths.vocab).unwrap(), VOCAB);
        let cache = models_root(temp.path()).join(BUNDLE_ID);
        assert!(bundle_ready_in(&cache, &files));
        assert_eq!(
            fs::read_to_string(cache.join(VERIFIED_FILE)).unwrap(),
            manifest_document(&files)
        );
        assert!(
            !cache.join(".model.onnx.zst").exists(),
            "the compressed frame is not left in the cache"
        );

        // A second call reuses the verified cache without touching the assets.
        let gone = TestAssets {
            root: temp.path().join("nowhere"),
        };
        ensure_bundle_with(temp.path(), &files, Some(&gone), &cancel, || {
            panic!("a verified cache must be reused")
        })
        .expect("cache hit");
    }

    #[test]
    fn an_apk_without_the_asset_falls_back_to_the_download_path() {
        let temp = tempfile::tempdir().expect("tempdir");
        let empty = TestAssets {
            root: temp.path().join("empty"),
        };
        let cancel = AtomicBool::new(false);
        let error = ensure_bundle_with(temp.path(), &BUNDLE, Some(&empty), &cancel, || {
            Err("download fallback ran".to_owned())
        })
        .expect_err("the download path must run");
        assert!(error.contains("download fallback"), "unexpected: {error}");
    }

    #[test]
    fn a_corrupted_asset_is_an_error_not_a_download() {
        let temp = tempfile::tempdir().expect("tempdir");
        let assets_dir = temp.path().join("assets");
        // A valid zstd frame of different content at the pinned length: the
        // pinned hash must reject it rather than trusting the frame.
        let tampered = zstd::encode_all(&b"a different model\n"[..], 19).expect("compress");
        write_assets(&assets_dir, &tampered, VOCAB);
        let assets = TestAssets { root: assets_dir };
        let mut files = test_bundle();
        files[0].packed = Some((tampered.len() as u64, MODEL_PACKED_SHA));
        let cancel = AtomicBool::new(false);

        let error = ensure_bundle_with(temp.path(), &files, Some(&assets), &cancel, || {
            panic!("a corrupted asset must not fall back to the network")
        })
        .expect_err("a hash mismatch must fail");
        assert!(error.contains("sha256 mismatch"), "unexpected: {error}");
        assert!(!bundle_ready(temp.path()), "nothing unverified is adopted");
    }
}
