use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::asset_copy;

/// The first 16 hex characters of a SHA-256, as used in content-addressed
/// pack and staging names. Shorter input is returned unchanged.
pub(super) fn hash16(sha256: &str) -> String {
    sha256.chars().take(16).collect()
}

/// A stable content key for a bundle manifest: the first 16 hex characters
/// of its SHA-256. Staging names keyed by this only match identical bytes.
pub(crate) fn content_key(document: &str) -> String {
    hash16(&asset_copy::sha256_hex(document.as_bytes()))
}

/// Download staging directory for one bundle+hash, beside the bundle dirs in
/// the pack root: `.<bundle-id>-<sha256[:16]>.download`.
pub(crate) fn download_staging_dir(root: &Path, bundle_id: &str, sha256: &str) -> PathBuf {
    root.join(format!(".{bundle_id}-{}.download", hash16(sha256)))
}

/// Install staging directory (verified contents ready to rename into place):
/// `.<bundle-id>-<sha256[:16]>.install`.
pub(crate) fn install_staging_dir(root: &Path, bundle_id: &str, sha256: &str) -> PathBuf {
    root.join(format!(".{bundle_id}-{}.install", hash16(sha256)))
}

/// The `.part` path for one file inside a staging directory. The file's own
/// hash is part of the name, so a resume offset can only ever append to
/// bytes of the identical file.
pub(crate) fn part_path(staging: &Path, local_name: &str, file_sha256: &str) -> PathBuf {
    staging.join(format!("{local_name}-{}.part", hash16(file_sha256)))
}

/// One download at a time per pack root. Returns the shared lock for a root:
/// the same root always returns the same lock, different roots never block
/// each other.
pub(crate) fn download_lock(root: &Path) -> Arc<Mutex<()>> {
    static LOCKS: Mutex<Option<BTreeMap<PathBuf, Arc<Mutex<()>>>>> = Mutex::new(None);
    let key = root.to_path_buf();
    let mut locks = LOCKS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    locks
        .get_or_insert_with(BTreeMap::new)
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_and_part_names_are_keyed_by_content_hash() {
        let sha = "b460e98116cd99ae01b5bc56f4fab1e871b1aa2533d2cf539d306025c8e73ce6";
        let root = Path::new("/data/models");
        assert_eq!(
            download_staging_dir(root, "align-v1", sha),
            Path::new("/data/models/.align-v1-b460e98116cd99ae.download")
        );
        assert_eq!(
            install_staging_dir(root, "align-v1", sha),
            Path::new("/data/models/.align-v1-b460e98116cd99ae.install")
        );
        assert_eq!(
            part_path(Path::new("/data/staged"), "model.onnx", sha),
            Path::new("/data/staged/model.onnx-b460e98116cd99ae.part")
        );
        // The content key is the first 16 hex of the document's SHA-256
        // (sha256("abc") = ba7816bf8f01cfea414140de5dae2223…).
        assert_eq!(content_key("abc"), "ba7816bf8f01cfea");
    }

    #[test]
    fn one_download_lock_per_pack_root() {
        let a1 = download_lock(Path::new("/data/a/models"));
        let a2 = download_lock(Path::new("/data/a/models"));
        let b = download_lock(Path::new("/data/b/models"));
        assert!(Arc::ptr_eq(&a1, &a2), "same root, same lock");
        assert!(
            !Arc::ptr_eq(&a1, &b),
            "different roots do not block each other"
        );
        let _guard = a1.lock().expect("first lock");
        assert!(
            a1.try_lock().is_err(),
            "a second download on the root is refused"
        );
        assert!(b.try_lock().is_ok(), "another root stays free");
    }
}
