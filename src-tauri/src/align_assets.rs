//! The alignment model bundle: download, resume, verify and storage guard.
//!
//! The bundle is wav2vec2-base-960h, int8 ONNX, with its vocabulary. It is
//! downloaded once into `<app data>/align/models/<bundle id>/`, resuming a
//! partial file with an HTTP range, then every file is SHA-256 verified before
//! the staged directory is renamed into place. A cancel leaves the `.part`
//! files behind so the next run continues instead of starting over.
//!
//! Host development may point `ALIGN_MODELS_DIR` at an already downloaded
//! directory; that path is used as-is and never requires a network.

use std::fs::{self, File};
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt as _;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Must match the ADR 0009 bundle id. `-en` is load-bearing.
pub const BUNDLE_ID: &str = "align-wav2vec2-base960h-int8-en-v1";

const DEFAULT_BASE_URL: &str = "https://huggingface.co/Xenova/wav2vec2-base-960h/resolve/main/";
/// Keep this much free after the bundle so the first audio decode is safe.
const STORAGE_HEADROOM: u64 = 64 * 1024 * 1024;
const VERIFIED_FILE: &str = "verified.json";

struct BundleFile {
    /// Path inside the upstream repository.
    remote: &'static str,
    /// Flat file name in the installed bundle.
    local: &'static str,
    bytes: u64,
    sha256: &'static str,
}

/// The files that ship as one bundle. Sizes and hashes are the upstream
/// artefacts, checked before the model is ever loaded.
const BUNDLE: [BundleFile; 4] = [
    BundleFile {
        remote: "onnx/model_quantized.onnx",
        local: "model.onnx",
        // Re-pinned 2026-11-30: Xenova replaced the quantised weights upstream
        // (95,212,816 -> 95,286,046 bytes), so every download failed the hash
        // check and the alignment chip reported "the model failed to load".
        bytes: 95_286_046,
        sha256: "cd5040c147381580ed73258143dd8e0c28e800a09e74ee42ee2b3e8cb4d760a3",
    },
    BundleFile {
        remote: "config.json",
        local: "config.json",
        bytes: 2_094,
        sha256: "ceff8f92e6670ad3633779bd43b3559628c1a64b0868ef6046b23d62b85c69d5",
    },
    BundleFile {
        remote: "preprocessor_config.json",
        local: "preprocessor_config.json",
        bytes: 215,
        sha256: "8cdfd65ff4115423185a1512bdae100e2e0cd744f5b322417429944aaafd0827",
    },
    BundleFile {
        remote: "vocab.json",
        local: "vocab.json",
        bytes: 358,
        sha256: "4178db26b3c7570f6a47f14ac6a1c7b32950b8c2800fb097287e53776934f1c5",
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

impl AlignModelStatus {
    pub fn missing() -> Self {
        Self {
            state: "missing".to_owned(),
            received_bytes: 0,
            total_bytes: BUNDLE.iter().map(|file| file.bytes).sum(),
            error: None,
        }
    }

    pub fn ready() -> Self {
        Self {
            state: "ready".to_owned(),
            received_bytes: BUNDLE.iter().map(|file| file.bytes).sum(),
            total_bytes: BUNDLE.iter().map(|file| file.bytes).sum(),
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

fn staging_dir(app_data_dir: &Path) -> PathBuf {
    models_root(app_data_dir).join(format!(".{BUNDLE_ID}.download"))
}

fn manifest_document() -> String {
    let files: Vec<serde_json::Value> = BUNDLE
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
    let dir = bundle_dir(app_data_dir);
    let Ok(verified) = fs::read_to_string(dir.join(VERIFIED_FILE)) else {
        return false;
    };
    if verified != manifest_document() {
        return false;
    }
    BUNDLE.iter().all(|file| {
        fs::metadata(dir.join(file.local))
            .map(|meta| meta.is_file() && meta.len() == file.bytes)
            .unwrap_or(false)
    })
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
    bundle_ready(app_data_dir).then(|| AlignModelPaths {
        model: bundle_dir(app_data_dir).join("model.onnx"),
        vocab: bundle_dir(app_data_dir).join("vocab.json"),
    })
}

pub fn model_status(app_data_dir: &Path) -> AlignModelStatus {
    if model_paths(app_data_dir).is_some() {
        AlignModelStatus::ready()
    } else {
        AlignModelStatus::missing()
    }
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("open {} for hashing: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

fn verify_file(path: &Path, expected_bytes: u64, expected_sha: &str) -> Result<(), String> {
    let meta =
        fs::metadata(path).map_err(|error| format!("missing {}: {error}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() != expected_bytes {
        return Err(format!(
            "{} size mismatch: expected {expected_bytes}, got {}",
            path.display(),
            meta.len()
        ));
    }
    let actual = sha256_file(path)?;
    if actual != expected_sha {
        return Err(format!(
            "{} sha256 mismatch: expected {expected_sha}, got {actual}",
            path.display()
        ));
    }
    Ok(())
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

/// Download (or finish downloading) the bundle. Blocking; the worker calls it.
pub fn ensure_bundle(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<AlignModelPaths, String> {
    if let Some(paths) = model_paths(app_data_dir) {
        return Ok(paths);
    }
    let total: u64 = BUNDLE.iter().map(|file| file.bytes).sum();
    storage_guard(app_data_dir, total)?;
    let runtime = tauri::async_runtime::block_on(download_bundle(app_data_dir, cancel, progress))?;
    Ok(runtime)
}

async fn download_bundle(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<AlignModelPaths, String> {
    let base =
        std::env::var("ALIGN_BUNDLE_BASE_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_owned());
    let staging = staging_dir(app_data_dir);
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
        if verify_file(&destination, file.bytes, file.sha256).is_ok() {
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
        verify_file(&part, file.bytes, file.sha256)?;
        fs::rename(&part, &destination)
            .map_err(|error| format!("install {}: {error}", destination.display()))?;
        total_done = total_done.saturating_add(file.bytes);
        progress.store(total_done, Ordering::SeqCst);
    }

    fs::write(staging.join(VERIFIED_FILE), manifest_document())
        .map_err(|error| format!("write verified.json: {error}"))?;
    install_dir(&staging, &bundle_dir(app_data_dir))?;
    Ok(AlignModelPaths {
        model: bundle_dir(app_data_dir).join("model.onnx"),
        vocab: bundle_dir(app_data_dir).join("vocab.json"),
    })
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
fn install_dir(staged: &Path, target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent", target.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    if target.exists() {
        let backup = parent.join(format!(".{BUNDLE_ID}.old-{}", std::process::id()));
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

    const HELLO: &[u8] = b"hello";

    #[test]
    fn manifest_and_bundle_id_are_pinned() {
        assert_eq!(BUNDLE_ID, "align-wav2vec2-base960h-int8-en-v1");
        assert_eq!(BUNDLE.len(), 4);
        assert!(manifest_document().contains(BUNDLE_ID));
    }

    #[test]
    fn verification_rejects_a_size_or_hash_change() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("model.bin");
        fs::write(&file, HELLO).expect("write");
        let sha = sha256_file(&file).expect("hash");
        verify_file(&file, HELLO.len() as u64, &sha).expect("valid");
        assert!(verify_file(&file, HELLO.len() as u64 + 1, &sha).is_err());
        assert!(verify_file(&file, HELLO.len() as u64, "00").is_err());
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
}
