use std::fs;
use std::path::{Path, PathBuf};

use super::staging::hash16;

/// What GC may collect, and what it must keep at all costs.
pub(crate) struct GcOptions<'a> {
    /// The running app's pinned bundle id (R1).
    pub pinned_bundle_id: &'a str,
    /// The pinned pack's SHA-256; its staging directory and `.part` are the
    /// active ones to keep across upgrades and restarts (R3).
    pub active_pack_sha256: &'a str,
    /// True only once the replacement bundle is verified and installed.
    /// GC deletes superseded trees only under this condition (R2).
    pub replacement_verified: bool,
}

/// Parse a staging directory name into `(bundle id, content-hash key)`.
/// Recognises `.<bundle>-<sha16>.download`, `.<bundle>-<sha16>.install`,
/// the legacy un-keyed `.<bundle>.download` / `.<bundle>.install`, and
/// `.<bundle>.tmp-<pid>` extraction staging. The hash key is `None` for the
/// legacy shapes, which are never the active staging once hashing landed.
fn parse_staging_name(name: &str) -> Option<(String, Option<String>)> {
    let rest = name.strip_prefix('.')?;
    if rest.contains(".old-") {
        return None;
    }
    let core = if let Some(core) = rest.strip_suffix(".download") {
        core
    } else if let Some(core) = rest.strip_suffix(".install") {
        core
    } else if let Some(index) = rest.find(".tmp-") {
        &rest[..index]
    } else {
        return None;
    };
    if core.is_empty() {
        return None;
    }
    if core.len() > 17 {
        let (bundle, tail) = core.split_at(core.len() - 17);
        if let Some(tail) = tail.strip_prefix('-')
            && tail.len() == 16
            && tail.chars().all(|char| char.is_ascii_hexdigit())
        {
            return Some((bundle.to_owned(), Some(tail.to_owned())));
        }
    }
    Some((core.to_owned(), None))
}

/// Collect superseded pack trees in `root`, obeying GC rules R1–R5:
///
/// - **R1** the pinned bundle directory is never deleted;
/// - **R2** a superseded bundle (or staging) is deleted only after its
///   replacement is verified — with `replacement_verified: false` GC is a
///   no-op;
/// - **R3** the active bundle+hash staging directory, with its `.part`, is
///   kept across upgrades and restarts; superseded-hash staging goes only
///   under R2;
/// - **R4** GC enumerates only `root`'s immediate children — it never
///   traverses the spine-art cache, model directories outside the given
///   root, symlinks, or the kept trees;
/// - **R5** the only deletions are inside the pack root itself, of the
///   superseded trees above. `.old-<pid>` backups are the recovery sweep's
///   job and are left alone here.
///
/// Returns the paths deleted, for logging.
pub(crate) fn gc_pack_root(root: &Path, options: &GcOptions<'_>) -> Result<Vec<PathBuf>, String> {
    if !options.replacement_verified || !root.exists() {
        return Ok(Vec::new());
    }
    let active_key = hash16(options.active_pack_sha256);
    let mut removed = Vec::new();
    let entries =
        fs::read_dir(root).map_err(|error| format!("read {}: {error}", root.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", root.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("stat {}: {error}", entry.path().display()))?;
        if !file_type.is_dir() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let delete = if name == options.pinned_bundle_id {
            false // R1
        } else if name.starts_with('.') {
            match parse_staging_name(&name) {
                Some((bundle, sha))
                    if bundle == options.pinned_bundle_id
                        && sha.as_deref() == Some(active_key.as_str()) =>
                {
                    false // R3: active bundle+hash staging and its `.part`
                }
                Some(_) => true,
                None => false, // `.old-` backups (sweep) and unknown dot entries
            }
        } else {
            true // a superseded bundle directory, verified replacement in place
        };
        if delete {
            fs::remove_dir_all(&path)
                .map_err(|error| format!("remove {}: {error}", path.display()))?;
            removed.push(path);
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::download_staging_dir;

    const ACTIVE_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OLD_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn gc_fixture(temp: &Path) -> PathBuf {
        let root = temp.join("models");
        let pinned = root.join("spine-v1");
        fs::create_dir_all(&pinned).expect("pinned");
        fs::write(pinned.join("verified.json"), "{}").expect("pinned sentinel");
        let superseded = root.join("spine-v0");
        fs::create_dir_all(&superseded).expect("superseded");
        fs::write(superseded.join("model.bin"), b"old").expect("superseded sentinel");
        let active = download_staging_dir(&root, "spine-v1", ACTIVE_SHA);
        fs::create_dir_all(&active).expect("active staging");
        fs::write(active.join("model.part"), b"partial").expect("active part");
        let old_staging = download_staging_dir(&root, "spine-v1", OLD_SHA);
        fs::create_dir_all(&old_staging).expect("old staging");
        fs::write(old_staging.join("model.part"), b"stale").expect("old part");
        let legacy = root.join(".spine-v1.download");
        fs::create_dir_all(&legacy).expect("legacy staging");
        fs::write(legacy.join("model.part"), b"legacy").expect("legacy part");
        // A long legacy bundle id: its last 17 characters are not a hash
        // key, and GC must still recognise the staging shape.
        let legacy_long = root.join(".align-wav2vec2-base960h-int8-en-v1.download");
        fs::create_dir_all(&legacy_long).expect("long legacy staging");
        fs::write(legacy_long.join("model.part"), b"legacy").expect("long legacy part");
        let tmp = root.join(".spine-v1.tmp-4242");
        fs::create_dir_all(&tmp).expect("tmp staging");
        fs::write(tmp.join("model.bin"), b"tmp").expect("tmp file");
        let backup = root.join(".spine-v1.old-4242");
        fs::create_dir_all(&backup).expect("backup");
        fs::write(backup.join("model.bin"), b"backup").expect("backup sentinel");
        fs::write(root.join("notes.txt"), b"keep").expect("notes file");
        // Outside the pack root: the spine-art cache analogue GC must never touch.
        let outside = temp.join("books");
        fs::create_dir_all(&outside).expect("outside");
        fs::write(outside.join("book.bin"), b"art").expect("outside sentinel");
        root
    }

    #[test]
    fn gc_keeps_everything_until_a_replacement_is_verified() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = gc_fixture(temp.path());

        let removed = gc_pack_root(
            &root,
            &GcOptions {
                pinned_bundle_id: "spine-v1",
                active_pack_sha256: ACTIVE_SHA,
                replacement_verified: false,
            },
        )
        .expect("gc before verification is a no-op");

        assert!(removed.is_empty(), "nothing is deleted: {removed:?}");
        assert!(root.join("spine-v0").exists(), "R2: superseded kept");
        assert!(
            download_staging_dir(&root, "spine-v1", OLD_SHA).exists(),
            "R3: superseded-hash staging kept until R2 allows it"
        );
    }

    #[test]
    fn gc_after_verification_obeys_r1_to_r5() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = gc_fixture(temp.path());
        let active_staging = download_staging_dir(&root, "spine-v1", ACTIVE_SHA);

        let removed = gc_pack_root(
            &root,
            &GcOptions {
                pinned_bundle_id: "spine-v1",
                active_pack_sha256: ACTIVE_SHA,
                replacement_verified: true,
            },
        )
        .expect("gc");

        // R1: the pinned running bundle is never deleted.
        assert_eq!(
            fs::read_to_string(root.join("spine-v1/verified.json")).unwrap(),
            "{}"
        );
        // R3: the active bundle+hash `.part` survives untouched.
        assert_eq!(
            fs::read(active_staging.join("model.part")).unwrap(),
            b"partial"
        );
        // R2: after its replacement is verified, the superseded bundle and
        // superseded-hash staging (including legacy un-keyed staging) go.
        assert!(!root.join("spine-v0").exists(), "superseded bundle removed");
        assert!(!download_staging_dir(&root, "spine-v1", OLD_SHA).exists());
        assert!(
            !root.join(".spine-v1.download").exists(),
            "legacy staging removed"
        );
        assert!(
            !root
                .join(".align-wav2vec2-base960h-int8-en-v1.download")
                .exists(),
            "long legacy staging removed"
        );
        assert!(
            !root.join(".spine-v1.tmp-4242").exists(),
            "tmp staging removed"
        );
        assert!(removed.contains(&root.join("spine-v0")));
        // R4/R5: only pack-root children are touched — the recovery sweep
        // owns `.old-` backups, plain files stay, and nothing outside the
        // pack root (the spine-art cache analogue) is traversed.
        assert!(
            root.join(".spine-v1.old-4242").exists(),
            "sweep owns backups"
        );
        assert!(root.join("notes.txt").exists(), "plain files are not GC's");
        assert_eq!(
            fs::read(temp.path().join("books/book.bin")).unwrap(),
            b"art"
        );
    }

    #[test]
    fn gc_on_a_missing_root_is_a_noop() {
        let temp = tempfile::tempdir().expect("tempdir");
        let removed = gc_pack_root(
            &temp.path().join("nowhere"),
            &GcOptions {
                pinned_bundle_id: "spine-v1",
                active_pack_sha256: ACTIVE_SHA,
                replacement_verified: true,
            },
        )
        .expect("missing root");
        assert!(removed.is_empty());
    }
}
