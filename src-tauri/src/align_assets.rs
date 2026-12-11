//! The alignment model bundle: hosted pack download, verify, install.
//!
//! The bundle is wav2vec2-base-960h, int8 ONNX, with its vocabulary. It no
//! longer ships in the APK: it arrives as one project-hosted pack, a single
//! content-addressed `.zst` archive attached to the GitHub release that
//! introduces these pins, and is fetched through the shared `packs` module
//! only when the verified cache under `<app data>/align/models/<bundle id>/`
//! is missing or stale. A pack download therefore never happens on a build
//! whose cache already verifies — in particular not after an APK upgrade,
//! because packs install in app-private storage beside the library database
//! and survive upgrades untouched.
//!
//! Pack format: one zstd frame (level 19, single-threaded in the release
//! tooling so the bytes are deterministic) whose decompressed payload is the
//! concatenation of the bundle's asset files in [`BUNDLE`] order —
//! `model.onnx.zst` (itself a zstd frame of the model), then `config.json`,
//! `preprocessor_config.json` and `vocab.json`. Each file's payload size and
//! SHA-256 are pinned below, so the split points are known without trusting
//! anything inside the archive; the fetched pack itself is verified against
//! [`PACK_BYTES`]/[`PACK_SHA256`] by the fetcher before it is unpacked, and
//! every unpacked asset and installed file is verified again on the way
//! through the existing packed-asset path (`asset_copy::install_assets`).
//! There is no third-party upstream URL anywhere: the pack URL is derived
//! from the bundle id and the compiled-in packed hash.
//!
//! Host development may point `ALIGN_MODELS_DIR` at an already downloaded
//! directory; that path is used as-is and never requires a network.
//!
//! Resolving here also initialises the ONNX Runtime location directly
//! (`spine_assets::ensure_ort_dylib`), so alignment never depends on a spine
//! status call having run first.

use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::Serialize;

use crate::asset_copy::{self, AssetSource};
use crate::packs::{self, PackTransport};

/// Must match the ADR 0009 bundle id. `-en` is load-bearing.
pub const BUNDLE_ID: &str = "align-wav2vec2-base960h-int8-en-v1";

/// Size of the hosted pack archive, as built by
/// `scripts/stage-align-android-assets.sh` (zstd -19 `--single-thread` of the
/// concatenated asset files; the multithreaded encoder is not byte-stable,
/// which is why the release tooling pins the single-threaded form).
pub(crate) const PACK_BYTES: u64 = 60_952_420;

/// SHA-256 of the hosted pack archive. This is the pin the fetcher verifies
/// the download against; the URL's content-addressed name is derived from
/// its first 16 hex characters.
pub(crate) const PACK_SHA256: &str =
    "2c8fab2a905306b60d4ca7d7c45d1793db4302a778e233cf42e17d436f9415b0";

/// Project-hosted release assets only — never a third-party upstream URL.
const RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download";

/// File name of the downloaded pack inside its hash-keyed staging directory
/// (the directory name already carries the pack hash).
const PACK_LOCAL_NAME: &str = "pack.zst";

const VERIFIED_FILE: &str = "verified.json";

/// Serialise bundle resolution so two callers cannot install into the same
/// cache directory at once.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

struct BundleFile {
    /// Name of this file inside the pack payload (and in the unpacked
    /// staging directory the asset installer copies from).
    payload: &'static str,
    /// Flat file name in the installed bundle.
    local: &'static str,
    /// Size and SHA-256 of the installed (decompressed) file.
    bytes: u64,
    sha256: &'static str,
    /// Size and SHA-256 of the payload bytes themselves, when the payload
    /// file is a compressed frame of the installed file.
    packed: Option<(u64, &'static str)>,
}

/// The files that ship as one bundle, in pack-payload order. Sizes and
/// hashes are checked before the model is ever loaded, and the pack payload
/// matches them bit for bit.
const BUNDLE: [BundleFile; 4] = [
    BundleFile {
        payload: "model.onnx.zst",
        local: "model.onnx",
        // Re-pinned 2026-11-30: Xenova replaced the quantised weights upstream
        // (95,212,816 -> 95,286,046 bytes). The installed bytes below are the
        // vendored weights; the pack is self-hosted, so a further upstream
        // republish can no longer break an installed build.
        bytes: 95_286_046,
        sha256: "cd5040c147381580ed73258143dd8e0c28e800a09e74ee42ee2b3e8cb4d760a3",
        // zstd -19 of the same file: 60,950,669 bytes (36% smaller).
        packed: Some((
            60_950_669,
            "b460e98116cd99ae01b5bc56f4fab1e871b1aa2533d2cf539d306025c8e73ce6",
        )),
    },
    BundleFile {
        payload: "config.json",
        local: "config.json",
        bytes: 2_094,
        sha256: "ceff8f92e6670ad3633779bd43b3559628c1a64b0868ef6046b23d62b85c69d5",
        packed: None,
    },
    BundleFile {
        payload: "preprocessor_config.json",
        local: "preprocessor_config.json",
        bytes: 215,
        sha256: "8cdfd65ff4115423185a1512bdae100e2e0cd744f5b322417429944aaafd0827",
        packed: None,
    },
    BundleFile {
        payload: "vocab.json",
        local: "vocab.json",
        bytes: 358,
        sha256: "4178db26b3c7570f6a47f14ac6a1c7b32950b8c2800fb097287e53776934f1c5",
        packed: None,
    },
];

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
/// or dev build overrides the base with `ALIGN_BUNDLE_BASE_URL` (a directory
/// base the content-addressed pack name is appended to).
fn pack_download_url() -> String {
    match std::env::var("ALIGN_BUNDLE_BASE_URL") {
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
    let result = ensure_bundle_with(app_data_dir, &BUNDLE, cancel, || {
        download_bundle(app_data_dir, cancel, progress)
    });
    if result.is_ok() {
        progress.store(total_bytes(&BUNDLE), Ordering::SeqCst);
    }
    result
}

/// Resolve order, shared by the app and its tests: a verified cache first
/// (zero network — an upgraded app reuses the pack it already installed),
/// then the hosted pack download. There is no APK-asset step any more.
fn ensure_bundle_with(
    app_data_dir: &Path,
    files: &[BundleFile],
    cancel: &AtomicBool,
    download: impl FnOnce() -> Result<AlignModelPaths, String>,
) -> Result<AlignModelPaths, String> {
    let root = models_root(app_data_dir);
    // Recover a half-renamed install from a process that died mid-rename
    // (best effort; verified caches are unaffected either way), then point
    // the ONNX Runtime at its jniLibs slot — alignment initialises the
    // runtime itself here, with no spine status call involved.
    let _ = packs::recover_old_backups(&root);
    crate::spine_assets::ensure_ort_dylib()?;

    let cache = root.join(BUNDLE_ID);
    if bundle_ready_in(&cache, files) {
        return Ok(paths_in(&cache));
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    download()
}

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
fn download_bundle(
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
async fn download_pack_with<T: PackTransport + ?Sized>(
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
    use super::*;
    use crate::asset_copy::{sha256_file, verify_file};
    use crate::packs::{PackStream, PackTransport};
    use std::collections::VecDeque;
    use std::pin::Pin;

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
    const PACK_URL_TEST: &str = "https://example.test/align-pack.zst";

    /// The shipped bundle, scaled down to two tiny files.
    fn test_bundle() -> [BundleFile; 2] {
        [
            BundleFile {
                payload: "model.onnx.zst",
                local: "model.onnx",
                bytes: MODEL_RAW.len() as u64,
                sha256: MODEL_SHA,
                packed: Some((MODEL_PACKED.len() as u64, MODEL_PACKED_SHA)),
            },
            BundleFile {
                payload: "vocab.json",
                local: "vocab.json",
                bytes: VOCAB.len() as u64,
                sha256: VOCAB_SHA,
                packed: None,
            },
        ]
    }

    /// Build a fixture pack: one zstd frame over the concatenated payload
    /// files, exactly the shipped format. Returns the pack bytes and its
    /// SHA-256 (the pin a test serves it under).
    fn fixture_pack(model_payload: &[u8], vocab: &[u8]) -> (Vec<u8>, String) {
        let mut payload = model_payload.to_vec();
        payload.extend_from_slice(vocab);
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
        files: &[BundleFile],
        pack_bytes: u64,
        pack_sha256: &str,
        available: Option<u64>,
        cancel: &AtomicBool,
        progress: &AtomicU64,
    ) -> Result<AlignModelPaths, String> {
        tauri::async_runtime::block_on(download_pack_with(
            transport,
            app_data_dir,
            files,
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
    fn manifest_and_bundle_id_are_pinned() {
        assert_eq!(BUNDLE_ID, "align-wav2vec2-base960h-int8-en-v1");
        assert_eq!(BUNDLE.len(), 4);
        assert!(manifest_document(&BUNDLE).contains(BUNDLE_ID));
        // The pack payload must reproduce exactly the pinned model.
        assert_eq!(BUNDLE[0].bytes, 95_286_046);
        assert_eq!(BUNDLE[0].packed.expect("model is compressed").0, 60_950_669);
        assert_eq!(BUNDLE[0].payload, "model.onnx.zst");
        // The hosted pack pin (single-threaded zstd -19 of the concatenated
        // payload files, built by scripts/stage-align-android-assets.sh).
        assert_eq!(PACK_BYTES, 60_952_420);
        assert_eq!(
            PACK_SHA256,
            "2c8fab2a905306b60d4ca7d7c45d1793db4302a778e233cf42e17d436f9415b0"
        );
    }

    #[test]
    fn pack_name_and_url_are_content_addressed_on_project_releases() {
        assert_eq!(
            pack_name(),
            "align-wav2vec2-base960h-int8-en-v1-2c8fab2a905306b6.zst"
        );
        assert_eq!(
            pack_url(),
            "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/\
             v0.4.0/align-wav2vec2-base960h-int8-en-v1-2c8fab2a905306b6.zst"
        );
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
    fn a_verified_cache_is_reused_without_network() {
        let temp = tempfile::tempdir().expect("tempdir");
        let files = test_bundle();
        let (pack, sha) = fixture_pack(MODEL_PACKED, VOCAB);
        let transport = FakeTransport::new(vec![whole(&pack)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        run_download(
            &transport,
            temp.path(),
            &files,
            pack.len() as u64,
            &sha,
            None,
            &cancel,
            &progress,
        )
        .expect("initial install");

        // The verified cache passes with zero network: the download closure
        // must not run at all (this is the APK-upgrade survival path).
        ensure_bundle_with(temp.path(), &files, &cancel, || {
            panic!("a verified cache must be reused without downloading")
        })
        .expect("cache hit");
    }

    #[test]
    fn a_missing_cache_runs_the_pack_download() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cancel = AtomicBool::new(false);
        let error = ensure_bundle_with(temp.path(), &BUNDLE, &cancel, || {
            Err("pack download ran".to_owned())
        })
        .expect_err("the download path must run");
        assert!(error.contains("pack download"), "unexpected: {error}");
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
