//! Shared pack infrastructure for the spine and alignment model bundles.
//!
//! A *pack* is the downloadable, content-addressed archive of one pinned
//! bundle; the *bundle* is the installed, verified set it unpacks to. This
//! module owns what both bundles share: the storage guard that reserves the
//! installed and incoming bytes before a download starts, content-hash
//! staging directories and `.part` names (so a resume offset only ever matches
//! identical bytes), the Range-resume fetcher with `.part` retention, cancel
//! and progress, the one-download-at-a-time lock per pack root, GC rules
//! R1–R5, and the startup sweep that recovers half-renamed backups.
//!
//! Packs install under the app-data directory (app-private internal storage,
//! beside the library database), keyed by bundle id — never the cache
//! directory (the OS purges it) and never the library folder. Callers pass
//! their pack root explicitly (the existing `align/models/` and
//! `spine/models/` directories today); nothing here guesses a location, and
//! GC and the sweep only ever enumerate that root's immediate children.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use futures_util::StreamExt as _;

use crate::asset_copy;

/// Keep this much free after a pack so the first decode is safe.
pub(crate) const STORAGE_HEADROOM: u64 = 64 * 1024 * 1024;

/// Bytes a pack download must leave free: the installed bundle and the
/// incoming pack bytes coexist (the `.part`, then the staged install beside
/// any previous install), so the guard reserves both — the ~2× rule — plus
/// headroom.
pub(crate) fn required_bytes(installed_bytes: u64, incoming_bytes: u64) -> u64 {
    installed_bytes
        .saturating_add(incoming_bytes)
        .saturating_add(STORAGE_HEADROOM)
}

/// Refuse when `available` free bytes cannot cover `required`. `None` means
/// the platform could not answer, which never refuses a download.
pub(crate) fn check_storage(available: Option<u64>, required: u64) -> Result<(), String> {
    let Some(available) = available else {
        return Ok(());
    };
    if available < required {
        return Err(format!(
            "This download needs {} MB free; only {} MB is available.",
            required / (1024 * 1024),
            available / (1024 * 1024)
        ));
    }
    Ok(())
}

/// Free bytes on the volume holding `path`, when the platform can answer.
#[cfg(unix)]
pub(crate) fn available_bytes(path: &Path) -> Option<u64> {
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
pub(crate) fn available_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Refuse before any `.part` grows when the device cannot hold the installed
/// bundle and the incoming pack bytes side by side, plus headroom.
pub(crate) fn storage_guard(
    path: &Path,
    installed_bytes: u64,
    incoming_bytes: u64,
) -> Result<(), String> {
    check_storage(
        available_bytes(path),
        required_bytes(installed_bytes, incoming_bytes),
    )
}

/// The first 16 hex characters of a SHA-256, as used in content-addressed
/// pack and staging names. Shorter input is returned unchanged.
fn hash16(sha256: &str) -> String {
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

/// A streamed pack download body. Errors are already-contextualised strings.
pub(crate) type PackStream =
    Pin<Box<dyn futures_util::Stream<Item = Result<Vec<u8>, String>> + Send>>;

/// The HTTP seam the fetcher runs over, so tests can script status codes and
/// chunks without a network — the same injected-seam style as
/// `asset_copy::AssetSource`. `range_from` is `Some(offset)` only for a
/// resume request; the transport answers with the status actually received
/// (206 for a partial body, 200 when a server ignores the range).
pub(crate) trait PackTransport: Send + Sync {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> Pin<Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>>;
}

/// The real transport: the download client the alignment bundle already used,
/// shared unchanged (identity encoding, bounded redirects, long timeout).
pub(crate) struct WreqTransport {
    client: wreq::Client,
}

impl WreqTransport {
    pub(crate) fn new() -> Result<Self, String> {
        let client = wreq::Client::builder()
            .http1_only()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(600))
            .redirect(wreq::redirect::Policy::limited(8))
            .build()
            .map_err(|error| format!("build download client: {error}"))?;
        Ok(Self { client })
    }
}

impl PackTransport for WreqTransport {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> Pin<Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>>
    {
        Box::pin(async move {
            let url = url.to_owned();
            let mut request = self
                .client
                .get(&url)
                .header(wreq::header::ACCEPT_ENCODING, "identity");
            if let Some(from) = range_from.filter(|from| *from > 0) {
                request = request.header(wreq::header::RANGE, format!("bytes={from}-"));
            }
            let response = request
                .send()
                .await
                .map_err(|error| format!("download {url}: {error}"))?;
            let status = response.status().as_u16();
            let label = url.clone();
            let stream = response.bytes_stream().map(move |chunk| {
                chunk
                    .map(|bytes| bytes.to_vec())
                    .map_err(|error| format!("download {label}: {error}"))
            });
            let stream: PackStream = Box::pin(stream);
            Ok((status, stream))
        })
    }
}

enum FetchFailure {
    /// The bytes arrived complete but not identical to the pinned hash.
    HashMismatch(String),
    /// Anything else (network, short read, cancel, status): `.part` is kept.
    Other(String),
}

/// Download one file to its hash-keyed `.part`, resuming by Range when a
/// usable `.part` is already there. A Range-ignoring server (200 instead of
/// 206) restarts the file from zero rather than appending the whole body to
/// the partial one. Progress is reported as `already_done + part bytes`.
/// Cancellation keeps the `.part` for a later resume.
///
/// Hash mismatch is the one failure that does not keep the `.part`: the
/// corrupt bytes are deleted and the download retried exactly once, then a
/// retryable error is surfaced. A corrupted source is therefore never
/// adopted.
pub(crate) async fn fetch_file_with_retry<T: PackTransport + ?Sized>(
    transport: &T,
    label: &str,
    url: &str,
    part: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<(), String> {
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        match fetch_once(
            transport,
            label,
            url,
            part,
            expected_bytes,
            expected_sha256,
            cancel,
            progress,
            already_done,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(FetchFailure::Other(message)) => return Err(message),
            Err(FetchFailure::HashMismatch(message)) => {
                let _ = fs::remove_file(part);
                if attempt >= 2 {
                    return Err(format!(
                        "{message}; the downloaded bytes did not match their pinned hash \
                         after one retry — please try downloading again"
                    ));
                }
            }
        }
    }
}

async fn fetch_once<T: PackTransport + ?Sized>(
    transport: &T,
    label: &str,
    url: &str,
    part: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<(), FetchFailure> {
    let mut existing = fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
    if existing > expected_bytes {
        let _ = fs::remove_file(part);
        existing = 0;
    }
    if existing == expected_bytes && existing > 0 {
        // A complete `.part` from an interrupted run: trust it only if it
        // verifies, otherwise it enters the delete-and-retry-once path.
        return match asset_copy::verify_file(part, expected_bytes, expected_sha256) {
            Ok(()) => {
                progress.store(already_done.saturating_add(existing), Ordering::SeqCst);
                Ok(())
            }
            Err(error) => Err(FetchFailure::HashMismatch(error)),
        };
    }

    let range_from = (existing > 0).then_some(existing);
    let (status, mut stream) = transport
        .fetch(url, range_from)
        .await
        .map_err(FetchFailure::Other)?;
    let mut restart = false;
    match status {
        206 => {}
        200..=299 => {
            // The server ignored the range: restart honestly from zero.
            restart = existing > 0;
        }
        _ => {
            return Err(FetchFailure::Other(format!(
                "download {label} answered {status}"
            )));
        }
    }

    let mut options = fs::OpenOptions::new();
    options.create(true);
    if restart || existing == 0 {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    let mut out = options
        .open(part)
        .map_err(|error| FetchFailure::Other(format!("open {}: {error}", part.display())))?;
    if restart {
        existing = 0;
    }
    progress.store(already_done.saturating_add(existing), Ordering::SeqCst);

    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::SeqCst) {
            return Err(FetchFailure::Other("cancelled".to_owned()));
        }
        let chunk = chunk.map_err(FetchFailure::Other)?;
        out.write_all(&chunk)
            .map_err(|error| FetchFailure::Other(format!("write {}: {error}", part.display())))?;
        existing = existing.saturating_add(chunk.len() as u64);
        progress.store(already_done.saturating_add(existing), Ordering::SeqCst);
    }
    out.flush()
        .map_err(|error| FetchFailure::Other(format!("flush {}: {error}", part.display())))?;

    if existing != expected_bytes {
        return Err(FetchFailure::Other(format!(
            "{label} ended at {existing} bytes, expected {expected_bytes}"
        )));
    }
    match asset_copy::verify_file(part, expected_bytes, expected_sha256) {
        Ok(()) => Ok(()),
        Err(error) if error.contains("sha256 mismatch") => Err(FetchFailure::HashMismatch(error)),
        Err(error) => Err(FetchFailure::Other(error)),
    }
}

/// Guard, then fetch one file into its hash-keyed `.part` inside `staging`,
/// returning the `.part` path. The guard runs before the staging directory
/// or `.part` is created, so a refused download leaves nothing behind.
/// `available` is the injected free-space answer (see `available_bytes`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_part<T: PackTransport + ?Sized>(
    transport: &T,
    label: &str,
    url: &str,
    staging: &Path,
    local_name: &str,
    expected_bytes: u64,
    expected_sha256: &str,
    installed_bytes: u64,
    incoming_bytes: u64,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<PathBuf, String> {
    check_storage(available, required_bytes(installed_bytes, incoming_bytes))?;
    fs::create_dir_all(staging)
        .map_err(|error| format!("create {}: {error}", staging.display()))?;
    let part = part_path(staging, local_name, expected_sha256);
    fetch_file_with_retry(
        transport,
        label,
        url,
        &part,
        expected_bytes,
        expected_sha256,
        cancel,
        progress,
        already_done,
    )
    .await?;
    Ok(part)
}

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

/// Startup recovery sweep for half-renamed installs. When a process dies
/// between moving the old install aside as `.<tag>.old-<pid>` and renaming
/// the staged replacement into place, exactly one of these holds on the
/// next launch:
///
/// - `<tag>` exists: the install completed (or never started), so every
///   backup for it is stale and is removed;
/// - `<tag>` is missing: the newest backup (by modification time) is
///   renamed back to `<tag>`, restoring the previous working install, and
///   the remaining backups are removed.
///
/// Only `root`'s immediate children are enumerated, and only names matching
/// the backup pattern are touched. Returns the backup paths handled
/// (removed, or restored from), for logging.
pub(crate) fn recover_old_backups(root: &Path) -> Result<Vec<PathBuf>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let entries =
        fs::read_dir(root).map_err(|error| format!("read {}: {error}", root.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", root.display()))?;
        if !entry
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false)
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix('.') else {
            continue;
        };
        let Some(index) = rest.find(".old-") else {
            continue;
        };
        let (tag, pid) = rest.split_at(index);
        let pid = &pid[".old-".len()..];
        if tag.is_empty() || pid.is_empty() || pid.parse::<u64>().is_err() {
            continue;
        }
        groups.entry(tag.to_owned()).or_default().push(entry.path());
    }

    let mut handled = Vec::new();
    for (tag, backups) in groups {
        let target = root.join(&tag);
        if target.exists() {
            for backup in backups {
                fs::remove_dir_all(&backup)
                    .map_err(|error| format!("remove {}: {error}", backup.display()))?;
                handled.push(backup);
            }
        } else {
            let newest = backups
                .iter()
                .max_by_key(|backup| {
                    (
                        fs::metadata(backup)
                            .and_then(|meta| meta.modified())
                            .unwrap_or(UNIX_EPOCH),
                        (*backup).clone(),
                    )
                })
                .expect("a group has at least one backup")
                .clone();
            fs::rename(&newest, &target).map_err(|error| {
                format!(
                    "restore {} to {}: {error}",
                    newest.display(),
                    target.display()
                )
            })?;
            handled.push(newest.clone());
            for backup in backups {
                if backup == newest {
                    continue;
                }
                let _ = fs::remove_dir_all(&backup);
                handled.push(backup);
            }
        }
    }
    Ok(handled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_guard_reserves_installed_plus_incoming_plus_headroom() {
        // 100 MB installed + 61 MB incoming: the guard needs both, not one.
        let required = required_bytes(100_000_000, 61_000_000);
        assert_eq!(required, 161_000_000 + STORAGE_HEADROOM);
        assert!(check_storage(Some(required), required).is_ok());
        assert!(check_storage(Some(required - 1), required).is_err());
        // Only room for the pack alone is not enough.
        assert!(check_storage(Some(61_000_000), required).is_err());
        // Unknown free space never refuses.
        assert!(check_storage(None, required).is_ok());
    }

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

    use std::collections::VecDeque;
    use std::pin::Pin as StdPin;

    struct FakeResponse {
        status: u16,
        chunks: Vec<Result<Vec<u8>, String>>,
    }

    /// Scripted transport: records every range request and plays back the
    /// queued responses in order.
    struct FakeTransport {
        responses: Mutex<VecDeque<FakeResponse>>,
        requests: Mutex<Vec<Option<u64>>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<FakeResponse>) -> Self {
            Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<Option<u64>> {
            self.requests.lock().expect("requests").clone()
        }
    }

    impl PackTransport for FakeTransport {
        fn fetch<'a>(
            &'a self,
            _url: &'a str,
            range_from: Option<u64>,
        ) -> StdPin<
            Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>,
        > {
            self.requests.lock().expect("requests").push(range_from);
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

    const CONTENT: &[u8] = b"0123456789abcdef";
    const WRONG: &[u8] = b"0123456789abcdeX";

    fn fetch(
        transport: &FakeTransport,
        part: &Path,
        cancel: &AtomicBool,
        progress: &AtomicU64,
    ) -> Result<(), String> {
        let sha = asset_copy::sha256_hex(CONTENT);
        tauri::async_runtime::block_on(fetch_file_with_retry(
            transport,
            "model",
            "https://example.test/model",
            part,
            CONTENT.len() as u64,
            &sha,
            cancel,
            progress,
            0,
        ))
    }

    #[test]
    fn fetcher_resumes_a_part_by_range_and_reports_progress() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, &CONTENT[..6]).expect("partial part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 206,
            chunks: vec![Ok(CONTENT[6..10].to_vec()), Ok(CONTENT[10..].to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("resume");

        assert_eq!(transport.requests(), vec![Some(6)]);
        assert_eq!(fs::read(&part).unwrap(), CONTENT);
        assert_eq!(progress.load(Ordering::SeqCst), CONTENT.len() as u64);
    }

    #[test]
    fn fetcher_restarts_when_the_server_ignores_the_range() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, b"XXXXXX").expect("stale part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 200,
            chunks: vec![Ok(CONTENT.to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("restart from zero");

        assert_eq!(transport.requests(), vec![Some(6)]);
        assert_eq!(
            fs::read(&part).unwrap(),
            CONTENT,
            "the whole body replaces the partial file instead of appending"
        );
    }

    #[test]
    fn a_complete_part_is_reused_without_network_only_when_it_verifies() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, CONTENT).expect("complete part");
        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("verified part reused");
        assert!(transport.requests().is_empty(), "no request was made");
    }

    #[test]
    fn hash_mismatch_deletes_the_part_and_retries_once() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        let transport = FakeTransport::new(vec![
            FakeResponse {
                status: 200,
                chunks: vec![Ok(WRONG.to_vec())],
            },
            FakeResponse {
                status: 200,
                chunks: vec![Ok(CONTENT[..8].to_vec()), Ok(CONTENT[8..].to_vec())],
            },
        ]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("retry succeeds");

        assert_eq!(
            transport.requests(),
            vec![None, None],
            "the retry starts fresh because the corrupt part was deleted"
        );
        assert_eq!(fs::read(&part).unwrap(), CONTENT);
    }

    #[test]
    fn hash_mismatch_twice_surfaces_a_retryable_error_and_keeps_nothing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        let transport = FakeTransport::new(vec![
            FakeResponse {
                status: 200,
                chunks: vec![Ok(WRONG.to_vec())],
            },
            FakeResponse {
                status: 200,
                chunks: vec![Ok(b"fedcba9876543210".to_vec())],
            },
        ]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = fetch(&transport, &part, &cancel, &progress)
            .expect_err("a corrupted source is never adopted");
        assert!(error.contains("pinned hash"), "unexpected error: {error}");
        assert!(
            error.contains("try downloading again"),
            "error must be retryable: {error}"
        );
        assert_eq!(transport.requests().len(), 2, "exactly one retry");
        assert!(!part.exists(), "the corrupt part was deleted");
    }

    #[test]
    fn cancel_keeps_the_part_for_a_later_resume() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, &CONTENT[..6]).expect("partial part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 206,
            chunks: vec![Ok(CONTENT[6..].to_vec())],
        }]);
        let cancel = AtomicBool::new(true);
        let progress = AtomicU64::new(0);

        let error = fetch(&transport, &part, &cancel, &progress).expect_err("cancelled");
        assert_eq!(error, "cancelled");
        assert_eq!(fs::read(&part).unwrap(), CONTENT[..6]);
    }

    #[test]
    fn a_short_read_keeps_the_part_so_the_next_attempt_resumes() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 200,
            chunks: vec![Ok(CONTENT[..8].to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = fetch(&transport, &part, &cancel, &progress).expect_err("short read");
        assert!(
            error.contains("ended at 8 bytes"),
            "unexpected error: {error}"
        );
        assert_eq!(fs::read(&part).unwrap(), CONTENT[..8]);
    }

    #[test]
    fn the_storage_guard_refuses_before_the_part_grows() {
        let temp = tempfile::tempdir().expect("tempdir");
        let staging = temp.path().join("staging");
        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let sha = asset_copy::sha256_hex(CONTENT);

        let error = tauri::async_runtime::block_on(download_part(
            &transport,
            "model",
            "https://example.test/model",
            &staging,
            "model.onnx",
            CONTENT.len() as u64,
            &sha,
            100,
            61,
            Some(100 + STORAGE_HEADROOM),
            &cancel,
            &progress,
            0,
        ))
        .expect_err("room for only part of the pack must be refused");
        assert!(error.contains("MB free"), "unexpected error: {error}");
        assert!(transport.requests().is_empty(), "no request was made");
        assert!(
            !staging.exists(),
            "not even the staging directory was created"
        );
    }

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

    #[test]
    fn sweep_removes_stale_backups_when_the_install_is_present() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("models");
        let target = root.join("spine-v1");
        fs::create_dir_all(&target).expect("target");
        fs::write(target.join("model.bin"), b"current").expect("current sentinel");
        for pid in [111, 222] {
            let backup = root.join(format!(".spine-v1.old-{pid}"));
            fs::create_dir_all(&backup).expect("backup");
            fs::write(backup.join("model.bin"), b"stale").expect("stale sentinel");
        }
        let keep = root.join("keepme");
        fs::create_dir_all(&keep).expect("unrelated dir");

        let handled = recover_old_backups(&root).expect("sweep");

        assert_eq!(handled.len(), 2, "both stale backups handled");
        assert_eq!(fs::read(target.join("model.bin")).unwrap(), b"current");
        assert!(keep.exists(), "unrelated entries are untouched");
        assert!(
            recover_old_backups(&temp.path().join("nowhere"))
                .expect("missing root")
                .is_empty()
        );
    }

    #[test]
    fn sweep_restores_the_newest_backup_when_the_install_is_missing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("models");
        let older = root.join(".spine-v1.old-111");
        fs::create_dir_all(&older).expect("older backup");
        fs::write(older.join("model.bin"), b"older").expect("older sentinel");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let newer = root.join(".spine-v1.old-222");
        fs::create_dir_all(&newer).expect("newer backup");
        fs::write(newer.join("model.bin"), b"newer").expect("newer sentinel");

        let handled = recover_old_backups(&root).expect("sweep");

        assert_eq!(handled.len(), 2);
        assert_eq!(
            fs::read(root.join("spine-v1/model.bin")).unwrap(),
            b"newer",
            "process death mid-rename restores the newest backup"
        );
        assert!(!older.exists() && !newer.exists(), "backups were consumed");
    }
}
