use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::cache::{SpineModelPaths, bundle_dir, manifest_document, models_root, paths_in};
use super::pack::{
    BUNDLE_ID, PACK_BYTES, PACK_LOCAL_NAME, PACK_SHA256, SPINE_MODELS, pack_download_url,
    pack_name_for, total_installed_bytes,
};
use crate::asset_copy::{self, AssetSource, verify_file};
use crate::packs::{self, PackTransport};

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
pub(super) fn download_bundle(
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
pub(super) async fn download_pack_with<T: PackTransport + ?Sized>(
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

#[cfg(test)]
mod tests {
    use super::super::cache::cache_valid;
    use super::super::test_support::*;
    use super::*;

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
}
