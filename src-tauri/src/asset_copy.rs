//! Copy bundle files into app-private storage, verify them, and cache the
//! result. The spine and alignment bundles install the same way — copy from
//! the unpacked pack payload, verify size and SHA-256, then rename the
//! staged directory into place. Neither bundle ships in the APK any more,
//! so there is no APK-asset source; JNI stays only for the Android context
//! the ONNX Runtime lookup needs (see `spine_assets`).
//!
//! An asset may be a zstd frame of the installed file (`Asset::zstd`), as
//! the alignment model is; the spine payload files ship plain.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

/// One file to install from `assets/`.
pub struct Asset<'a> {
    /// Path inside the APK's `assets/` directory, for example `spine/det.onnx`.
    pub name: &'a str,
    /// True when the asset is a zstd frame of the installed file.
    pub zstd: bool,
    /// Size and SHA-256 of the asset bytes themselves, as shipped.
    pub bytes: u64,
    pub sha256: &'a str,
    /// Installed file name, with the size and SHA-256 to verify after copy.
    pub local: &'a str,
    pub installed_bytes: u64,
    pub installed_sha256: &'a str,
}

/// A source of APK assets, so the install path can be exercised without the
/// Android runtime.
pub trait AssetSource {
    /// Copy `name` (a path under `assets/`) to `dest`.
    fn copy(&self, name: &str, dest: &Path) -> Result<(), String>;
}

/// Copy a set of assets into `staged` and verify every installed file.
///
/// The smallest asset is copied once as a presence probe: a build that
/// predates the vendored bundle answers `Ok(false)` and the caller may download
/// instead. Once that file can be read, every failure — a missing sibling, a
/// short read, a decompression error or a hash mismatch — is an error, so a
/// corrupted asset is never silently used or silently replaced by a fetch.
pub fn install_assets(
    assets: &[Asset<'_>],
    source: &dyn AssetSource,
    staged: &Path,
) -> Result<bool, String> {
    fs::create_dir_all(staged).map_err(|error| format!("create {}: {error}", staged.display()))?;

    let mut order: Vec<&Asset<'_>> = assets.iter().collect();
    order.sort_by_key(|asset| asset.bytes);
    let Some(first) = order.first() else {
        return Ok(false);
    };

    let probe = staged.join(".probe");
    if source.copy(first.name, &probe).is_err() {
        let _ = fs::remove_dir_all(staged);
        return Ok(false);
    }
    let _ = fs::remove_file(&probe);

    for asset in &order {
        if let Err(error) = copy_asset(asset, source, staged) {
            let _ = fs::remove_dir_all(staged);
            return Err(error);
        }
    }
    Ok(true)
}

fn copy_asset(asset: &Asset<'_>, source: &dyn AssetSource, staged: &Path) -> Result<(), String> {
    let destination = staged.join(asset.local);
    if asset.zstd {
        let packed = staged.join(format!(".{}.zst", asset.local));
        source.copy(asset.name, &packed)?;
        verify_file(&packed, asset.bytes, asset.sha256)?;
        let input =
            File::open(&packed).map_err(|error| format!("open {}: {error}", packed.display()))?;
        let output = File::create(&destination)
            .map_err(|error| format!("create {}: {error}", destination.display()))?;
        zstd::stream::copy_decode(input, output)
            .map_err(|error| format!("decompress {}: {error}", asset.name))?;
        let _ = fs::remove_file(&packed);
    } else {
        source.copy(asset.name, &destination)?;
    }
    verify_file(&destination, asset.installed_bytes, asset.installed_sha256)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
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

/// Write `verified.json` into a verified staging directory, then install it
/// atomically. The caller has already verified every staged file; this is the
/// shared tail of the spine and alignment installs. If the write or the
/// rename fails, the existing install at `target` is left untouched.
pub(crate) fn install_verified_dir(
    staged: &Path,
    target: &Path,
    tag: &str,
    verified_document: &str,
) -> Result<(), String> {
    fs::write(staged.join("verified.json"), verified_document)
        .map_err(|error| format!("write verified.json: {error}"))?;
    install_dir(staged, target, tag)
}

/// Atomically move `staged` to `target`, keeping the old directory aside as
/// `.<tag>.old-<pid>` until the rename has succeeded. On failure the old
/// directory is renamed back, so a working install is never replaced by a
/// half-finished one. A leftover backup from a process that died mid-rename
/// is recovered by the pack sweep (`packs::recover_old_backups`), not here.
pub(crate) fn install_dir(staged: &Path, target: &Path, tag: &str) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", target.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;

    if target.exists() {
        let backup = parent.join(format!(".{tag}.old-{}", std::process::id()));
        if backup.exists() {
            fs::remove_dir_all(&backup)
                .map_err(|error| format!("remove stale {}: {error}", backup.display()))?;
        }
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

/// Verify one file's byte size and SHA-256 before it is trusted.
pub(crate) fn verify_file(
    path: &Path,
    expected_bytes: u64,
    expected_sha: &str,
) -> Result<(), String> {
    let meta =
        fs::metadata(path).map_err(|error| format!("missing {}: {error}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() != expected_bytes {
        return Err(format!(
            "{} size mismatch: expected {expected_bytes} bytes, got {} bytes",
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

pub(crate) fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

/// `ndk_context::android_context()` panics when the runtime never initialised
/// it. Turn that panic into a normal error so the process survives.
#[cfg(target_os = "android")]
pub(crate) fn android_context() -> Result<ndk_context::AndroidContext, String> {
    std::panic::catch_unwind(ndk_context::android_context).map_err(|payload| {
        format!(
            "Android context is not initialised: {}",
            panic_text(payload.as_ref())
        )
    })
}

/// Clear a pending Java exception left by a failed JNI call, then format the
/// error. Leaving the exception pending would make the next JNI call fail or
/// abort the thread.
#[cfg(target_os = "android")]
pub(crate) fn jni_failure(
    env: &mut jni::JNIEnv,
    context: &str,
    error: impl std::fmt::Display,
) -> String {
    let pending = env.exception_check().unwrap_or(false);
    if pending {
        let _ = env.exception_clear();
    }
    if pending {
        format!("{context}: {error} (cleared pending JNI exception)")
    } else {
        format!("{context}: {error}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct MapAssets(BTreeMap<&'static str, Vec<u8>>);

    impl AssetSource for MapAssets {
        fn copy(&self, name: &str, dest: &Path) -> Result<(), String> {
            let bytes = self
                .0
                .get(name)
                .ok_or_else(|| format!("no such asset: {name}"))?;
            fs::write(dest, bytes).map_err(|error| format!("write {}: {error}", dest.display()))
        }
    }

    const PLAIN: &[u8] = b"plain asset";
    const PACKED_RAW: &[u8] = b"packed asset\n";

    #[test]
    fn installs_plain_and_zstd_assets_then_verifies_the_plain_form() {
        let temp = tempfile::tempdir().expect("tempdir");
        let packed = zstd::encode_all(PACKED_RAW, 19).expect("compress");
        let packed_sha = sha256_bytes(&packed);
        let packed_bytes = packed.len() as u64;
        let raw_sha = sha256_bytes(PACKED_RAW);
        let plain_sha = sha256_bytes(PLAIN);
        let sources = MapAssets(BTreeMap::from([
            ("align/packed.zst", packed),
            ("align/plain.json", PLAIN.to_vec()),
        ]));
        let assets = [
            Asset {
                name: "align/plain.json",
                zstd: false,
                bytes: PLAIN.len() as u64,
                sha256: &plain_sha,
                local: "plain.json",
                installed_bytes: PLAIN.len() as u64,
                installed_sha256: &plain_sha,
            },
            Asset {
                name: "align/packed.zst",
                zstd: true,
                bytes: packed_bytes,
                sha256: &packed_sha,
                local: "packed.bin",
                installed_bytes: PACKED_RAW.len() as u64,
                installed_sha256: &raw_sha,
            },
        ];
        let staged = temp.path().join("staged");
        assert!(
            install_assets(&assets, &sources, &staged).expect("install"),
            "both assets are present"
        );
        assert_eq!(fs::read(staged.join("plain.json")).unwrap(), PLAIN);
        assert_eq!(fs::read(staged.join("packed.bin")).unwrap(), PACKED_RAW);
        assert!(!staged.join(".packed.bin.zst").exists(), "frame is removed");
    }

    #[test]
    fn a_missing_first_asset_reports_absence() {
        let temp = tempfile::tempdir().expect("tempdir");
        let sources = MapAssets(BTreeMap::new());
        let sha = sha256_bytes(PLAIN);
        let assets = [Asset {
            name: "align/plain.json",
            zstd: false,
            bytes: PLAIN.len() as u64,
            sha256: &sha,
            local: "plain.json",
            installed_bytes: PLAIN.len() as u64,
            installed_sha256: &sha,
        }];
        let staged = temp.path().join("staged");
        assert!(!install_assets(&assets, &sources, &staged).expect("absent"));
    }

    #[test]
    fn a_tampered_asset_is_an_error() {
        let temp = tempfile::tempdir().expect("tempdir");
        let sources = MapAssets(BTreeMap::from([("align/plain.json", b"tampered".to_vec())]));
        let sha = sha256_bytes(PLAIN);
        let assets = [Asset {
            name: "align/plain.json",
            zstd: false,
            bytes: PLAIN.len() as u64,
            sha256: &sha,
            local: "plain.json",
            installed_bytes: PLAIN.len() as u64,
            installed_sha256: &sha,
        }];
        let error = install_assets(&assets, &sources, &temp.path().join("staged"))
            .expect_err("hash mismatch must fail");
        assert!(error.contains("size mismatch"), "unexpected error: {error}");
    }

    #[test]
    fn install_verified_dir_replaces_the_old_install_only_on_success() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("models");
        let target = root.join("bundle-v1");
        fs::create_dir_all(&target).expect("old target");
        fs::write(target.join("model.bin"), b"old").expect("old sentinel");
        let staged = root.join(".bundle-v1-install");
        fs::create_dir_all(&staged).expect("staged");
        fs::write(staged.join("model.bin"), b"new").expect("new model");

        install_verified_dir(&staged, &target, "bundle-v1", "{\"schema\":1}\n")
            .expect("install verified staging");

        assert_eq!(fs::read(target.join("model.bin")).unwrap(), b"new");
        assert_eq!(
            fs::read_to_string(target.join("verified.json")).unwrap(),
            "{\"schema\":1}\n",
            "verified.json is written in staging before the rename"
        );
        assert!(!staged.exists(), "staging was renamed, not copied");
        let leftovers: Vec<_> = fs::read_dir(&root)
            .expect("root")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".old-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "no .old backup is left behind after a successful install: {leftovers:?}"
        );
    }

    #[test]
    fn a_failed_install_leaves_the_existing_verified_install_untouched() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("models");
        let target = root.join("bundle-v1");
        fs::create_dir_all(&target).expect("old target");
        fs::write(target.join("model.bin"), b"old").expect("old sentinel");
        fs::write(target.join("verified.json"), "{\"schema\":1}\n").expect("old verified");

        // The staged directory does not exist, so neither the verified.json
        // write nor the rename can succeed.
        let missing = root.join(".bundle-v1-install");
        let error = install_verified_dir(&missing, &target, "bundle-v1", "{\"schema\":1}\n")
            .expect_err("installing a missing staging directory must fail");
        assert!(error.contains("verified.json"), "unexpected error: {error}");

        assert_eq!(fs::read(target.join("model.bin")).unwrap(), b"old");
        assert_eq!(
            fs::read_to_string(target.join("verified.json")).unwrap(),
            "{\"schema\":1}\n"
        );
        let leftovers: Vec<_> = fs::read_dir(&root)
            .expect("root")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".old-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "no .old backup is left: {leftovers:?}"
        );

        // The rename step itself, given a missing staging directory after
        // verified.json somehow exists, must also restore the old install.
        let staged = root.join(".bundle-v1-install");
        fs::create_dir_all(&staged).expect("staged");
        fs::remove_dir_all(&staged).expect("remove staged again");
        assert!(install_dir(&staged, &target, "bundle-v1").is_err());
        assert_eq!(fs::read(target.join("model.bin")).unwrap(), b"old");
    }

    fn sha256_bytes(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }
}
