use std::fs;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "android"))]
use crate::asset_copy::verify_file;

use super::pack::{BUNDLE_ID, MODEL_DIR_NAME, SPINE_MODELS};

/// Resolved paths handed back to the spine pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineModelPaths {
    pub det: PathBuf,
    pub rec: PathBuf,
    pub keys: PathBuf,
    pub migan: PathBuf,
    pub ort_dylib: PathBuf,
}

pub fn models_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("spine").join("models")
}

pub fn bundle_dir(app_data_dir: &Path) -> PathBuf {
    models_root(app_data_dir).join(BUNDLE_ID)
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
pub(super) fn paths_in(root: &Path) -> SpineModelPaths {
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
pub(super) fn manifest_document(version: &str, entries: &[(&str, u64, &str)]) -> String {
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
pub(super) fn cache_valid(root: &Path, entries: &[(&str, u64, &str)]) -> bool {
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
pub(super) fn host_ensure_models() -> Result<SpineModelPaths, String> {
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
