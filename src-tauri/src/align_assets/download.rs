use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::bundle::{
    BUNDLE, BUNDLE_ID, BundleFile, PACK_BYTES, PACK_LOCAL_NAME, PACK_SHA256, manifest_document,
    pack_download_url, pack_name_for, total_bytes,
};
use super::cache::{AlignModelPaths, bundle_dir, models_root, paths_in};
use crate::asset_copy::{self, AssetSource};
use crate::packs::{self, PackTransport};

/// Size of one file's payload bytes: its packed size when compressed, else
/// its installed size.
fn asset_bytes(file: &BundleFile) -> u64 {
    file.packed.map(|packed| packed.0).unwrap_or(file.bytes)
}

/// SHA-256 of one file's payload bytes, matching [`asset_bytes`].
fn asset_sha256(file: &BundleFile) -> &'static str {
    file.packed.map(|packed| packed.1).unwrap_or(file.sha256)
}

/// Map the bundle manifest onto the shared asset installer, over the
/// unpacked payload files.
fn asset_specs(files: &[BundleFile]) -> Vec<asset_copy::Asset<'_>> {
    files
        .iter()
        .map(|file| asset_copy::Asset {
            name: file.payload,
            zstd: file.packed.is_some(),
            bytes: asset_bytes(file),
            sha256: asset_sha256(file),
            local: file.local,
            installed_bytes: file.bytes,
            installed_sha256: file.sha256,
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
/// verified against its pinned payload size and SHA-256. The pack's own
/// hash was already verified by the fetcher; this is the second line of
/// defence, and any mismatch is an error — nothing unverified is adopted.
fn unpack_pack(pack: &Path, files: &[BundleFile], out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir)
        .map_err(|error| format!("create {}: {error}", out_dir.display()))?;
    let result = unpack_payload(pack, files, out_dir);
    if result.is_err() {
        let _ = fs::remove_dir_all(out_dir);
    }
    result
}

fn unpack_payload(pack: &Path, files: &[BundleFile], out_dir: &Path) -> Result<(), String> {
    let input =
        File::open(pack).map_err(|error| format!("open pack {}: {error}", pack.display()))?;
    let mut decoder = zstd::stream::read::Decoder::new(input)
        .map_err(|error| format!("decode pack {}: {error}", pack.display()))?;
    let mut buffer = [0u8; 64 * 1024];
    for file in files {
        let dest = out_dir.join(file.payload);
        let expected = asset_bytes(file);
        let mut written = 0u64;
        {
            let mut out = File::create(&dest)
                .map_err(|error| format!("create {}: {error}", dest.display()))?;
            while written < expected {
                let want = std::cmp::min(buffer.len() as u64, expected - written) as usize;
                let read = decoder
                    .read(&mut buffer[..want])
                    .map_err(|error| format!("decode pack {}: {error}", pack.display()))?;
                if read == 0 {
                    return Err(format!(
                        "pack payload ended early at {} ({written} of {expected} bytes)",
                        file.payload
                    ));
                }
                out.write_all(&buffer[..read])
                    .map_err(|error| format!("write {}: {error}", dest.display()))?;
                written += read as u64;
            }
            out.flush()
                .map_err(|error| format!("flush {}: {error}", dest.display()))?;
        }
        asset_copy::verify_file(&dest, expected, asset_sha256(file))?;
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
) -> Result<AlignModelPaths, String> {
    let transport = packs::WreqTransport::new()?;
    let lock = packs::download_lock(&models_root(app_data_dir));
    let _download_guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    tauri::async_runtime::block_on(download_pack_with(
        &transport,
        app_data_dir,
        &BUNDLE,
        PACK_BYTES,
        PACK_SHA256,
        &pack_download_url(),
        packs::available_bytes(app_data_dir),
        cancel,
        progress,
    ))
}

/// The pack download path, over an injected transport (the test seam mirrors
/// `ensure_bundle_with`'s injected download closure, one level down). The
/// pack lands in the pack-hash-keyed download staging directory, is
/// hash-verified by the fetcher (delete-and-retry-once on mismatch), then
/// unpacked and installed through the packed-asset path into a second
/// hash-keyed staging directory, and renamed over the cache only once every
/// installed file verifies — a failure at any step leaves an existing
/// verified install untouched.
pub(super) async fn download_pack_with<T: PackTransport + ?Sized>(
    transport: &T,
    app_data_dir: &Path,
    files: &[BundleFile],
    pack_bytes: u64,
    pack_sha256: &str,
    url: &str,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<AlignModelPaths, String> {
    let root = models_root(app_data_dir);
    let staging = packs::download_staging_dir(&root, BUNDLE_ID, pack_sha256);
    let pack_file = staging.join(PACK_LOCAL_NAME);

    // Reuse a pack file a previous attempt already fetched whole (e.g. it
    // was cancelled during unpacking); otherwise fetch through the shared
    // Range-resume fetcher, whose storage guard (installed + incoming pack
    // bytes + headroom) runs before the `.part` grows.
    if asset_copy::verify_file(&pack_file, pack_bytes, pack_sha256).is_ok() {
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
            total_bytes(files),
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
    unpack_pack(&pack_file, files, &unpacked)?;

    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    let install_staging = packs::install_staging_dir(&root, BUNDLE_ID, pack_sha256);
    let _ = fs::remove_dir_all(&install_staging);
    let specs = asset_specs(files);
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
        &manifest_document(files),
    )?;

    // The installed cache is verified now; the pack bytes have served their
    // purpose, so the download staging does not keep a second copy of the
    // model beside it.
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
    progress.store(total_bytes(files), Ordering::SeqCst);
    Ok(paths_in(&bundle_dir(app_data_dir)))
}

#[cfg(test)]
mod tests {
    use super::super::bundle::VERIFIED_FILE;
    use super::super::cache::bundle_ready_in;
    use super::super::test_support::*;
    use super::*;

    #[test]
    fn storage_guard_always_allows_a_small_bundle() {
        let temp = tempfile::tempdir().expect("tempdir");
        assert!(packs::storage_guard(temp.path(), 1, 1).is_ok());
    }

    #[test]
    fn a_pack_download_installs_the_pinned_bundle() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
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
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("install from the pack");

        assert_eq!(fs::read(&paths.model).unwrap(), MODEL_RAW);
        assert_eq!(fs::read(&paths.vocab).unwrap(), VOCAB);
        let cache = models_root(temp.path()).join(BUNDLE_ID);
        assert!(bundle_ready_in(&cache, &files));
        assert_eq!(
            fs::read_to_string(cache.join(VERIFIED_FILE)).unwrap(),
            manifest_document(&files)
        );
        assert!(
            !cache.join("model.onnx.zst").exists(),
            "the compressed frame is not left in the cache"
        );
        assert_eq!(
            transport.requests(),
            vec![(PACK_URL_TEST.to_owned(), None)],
            "exactly one pack request, no range on a fresh download"
        );
        assert_eq!(
            progress.load(Ordering::SeqCst),
            total_bytes(&files),
            "completion reports the installed total"
        );
        // The downloaded pack bytes are not kept beside the install.
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        assert!(
            !staging.join(PACK_LOCAL_NAME).exists(),
            "pack file cleaned up"
        );
    }

    #[test]
    fn a_pack_download_resumes_its_part_by_range() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        // First attempt ends after 8 bytes: the `.part` is kept.
        let first = FakeTransport::new(vec![whole(&pack[..8])]);
        let error = run_download(
            &first,
            temp.path(),
            &files,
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
        assert!(!bundle_ready_in(&bundle_dir(temp.path()), &files));

        // Second attempt resumes from the part offset.
        let second = FakeTransport::new(vec![FakeResponse {
            status: 206,
            chunks: vec![Ok(pack[8..].to_vec())],
        }]);
        let paths = run_download(
            &second,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("resume installs");
        assert_eq!(second.ranges(), vec![Some(8)]);
        assert_eq!(fs::read(&paths.model).unwrap(), MODEL_RAW);
        assert_eq!(fs::read(&paths.vocab).unwrap(), VOCAB);
    }

    #[test]
    fn an_already_downloaded_pack_is_reused_without_network() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        // A previous attempt got as far as saving the verified pack file
        // (e.g. it was cancelled during unpacking): reuse it as-is.
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        fs::create_dir_all(&staging).expect("staging");
        fs::write(staging.join(PACK_LOCAL_NAME), &pack).expect("saved pack");

        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let paths = run_download(
            &transport,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("install from the saved pack");
        assert!(transport.requests().is_empty(), "no request was made");
        assert_eq!(fs::read(&paths.model).unwrap(), MODEL_RAW);
    }

    #[test]
    fn a_cancelled_pack_download_keeps_its_part_and_installs_nothing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(true);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &files,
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
        assert!(!bundle_ready_in(&bundle_dir(temp.path()), &files));
    }

    #[test]
    fn a_hash_mismatched_pack_is_an_error_never_adopted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let mut wrong = pack.clone();
        wrong[0] ^= 0xff;
        // The fetcher deletes the corrupt part and retries exactly once.
        let transport = FakeTransport::new(vec![whole(&wrong), whole(&wrong)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("a corrupted pack must fail");
        assert!(error.contains("pinned hash"), "unexpected: {error}");
        assert!(
            error.contains("try downloading again"),
            "retryable: {error}"
        );
        assert_eq!(transport.ranges(), vec![None, None], "exactly one retry");
        let staging = packs::download_staging_dir(&models_root(temp.path()), BUNDLE_ID, &sha);
        assert!(
            !packs::part_path(&staging, PACK_LOCAL_NAME, &sha).exists(),
            "the corrupt part was deleted"
        );
        assert!(!staging.join(PACK_LOCAL_NAME).exists());
        assert!(!bundle_ready_in(&bundle_dir(temp.path()), &files));
    }

    #[test]
    fn a_tampered_pack_payload_is_an_error_never_adopted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        // A pack whose own hash verifies (it is served under its own pin)
        // but whose model payload is not the pinned frame: unpacking must
        // reject it, not adopt it.
        let tampered =
            zstd::encode_all(&b"a different model payload, deliberately longer\n"[..], 19)
                .expect("compress");
        let (pack, sha) = fixture_pack(&tampered, VOCAB);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("a tampered payload must fail");
        assert!(error.contains("sha256 mismatch"), "unexpected: {error}");
        assert!(!bundle_ready_in(&bundle_dir(temp.path()), &files));
    }

    #[test]
    fn a_failed_pack_install_leaves_the_existing_verified_install_untouched() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let good = FakeTransport::new(vec![whole(&pack)]);
        run_download(
            &good,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("initial install");
        let cache = bundle_dir(temp.path());
        assert!(bundle_ready_in(&cache, &files));

        // A replacement pack with a tampered payload fails verification in
        // staging, so the working install must stay exactly as it was.
        let tampered =
            zstd::encode_all(&b"a different model payload, deliberately longer\n"[..], 19)
                .expect("compress");
        let (bad_pack, bad_sha) = fixture_pack(&tampered, VOCAB);
        let bad = FakeTransport::new(vec![whole(&bad_pack)]);
        let error = run_download(
            &bad,
            temp.path(),
            &files,
            bad_pack.len() as u64,
            &bad_sha,
            None,
            &cancel,
            &progress,
        )
        .expect_err("the corrupted replacement must fail");
        assert!(error.contains("sha256 mismatch"), "unexpected: {error}");

        assert!(
            bundle_ready_in(&cache, &files),
            "the existing verified install is untouched"
        );
        assert_eq!(fs::read(cache.join("model.onnx")).unwrap(), MODEL_RAW);
        assert_eq!(fs::read(cache.join("vocab.json")).unwrap(), VOCAB);
    }

    #[test]
    fn the_storage_guard_refuses_before_any_pack_bytes_download() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(
            &transport,
            temp.path(),
            &files,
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
        assert!(!bundle_ready_in(&bundle_dir(temp.path()), &files));
    }
}
