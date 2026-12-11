use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::bundle::{BUNDLE, BUNDLE_ID, BundleFile, VERIFIED_FILE, manifest_document, total_bytes};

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

/// True when the installed directory matches the manifest and file sizes.
pub fn bundle_ready(app_data_dir: &Path) -> bool {
    bundle_ready_in(&bundle_dir(app_data_dir), &BUNDLE)
}

pub(super) fn bundle_ready_in(dir: &Path, files: &[BundleFile]) -> bool {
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

pub(super) fn paths_in(dir: &Path) -> AlignModelPaths {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset_copy::{sha256_file, verify_file};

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
}
