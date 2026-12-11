//! The dictionary pack: download once, then look words up in it.
//!
//! `dictionary.sqlite` (built by `scripts/build-dictionary-db.py`, vendored
//! under `.scratch/word-lookup/bundle/`) no longer ships in the APK. It is a
//! downloadable **pack** (ticket 11, superseding ADR 0015's bundled rule):
//! one raw, content-addressed SQLite file —
//! `dictionary-en-wordnet2025-simple-v1-<sha256[:16]>.sqlite`, byte-identical
//! to the DB the APK used to bundle — hosted on the stable `assets-v1`
//! GitHub release, fetched through the shared `packs` module when the
//! installed copy under `<app data>/dictionary/<bundle id>/` is missing, and
//! verified by size and SHA-256 before install. There is no zstd frame: the
//! hosted asset is the raw SQLite itself (see `docs/asset-packs.md`).
//!
//! The installed copy stays *writable* because the core dictionary module
//! stores online-fallback hits in its `online_cache` table, so it is *not*
//! re-hashed on later launches the way the immutable model packs are:
//! [`installed_db`] checks only its `verified.json` marker and the file
//! itself. That semantics is load-bearing and is preserved exactly.
//!
//! The mandatory Assets gate downloads this pack with the spine and align
//! packs before the library opens ([`ensure_dictionary_pack`], driven by
//! `pack_service`); word lookup itself calls [`ensure_dictionary_db`], which
//! delegates here with fresh atomics when nothing is installed yet.
//!
//! Host development may point `POCKETLIBRARY_DICTIONARY_DB` at a generated
//! bundle DB to use it as-is, and `DICTIONARY_BUNDLE_BASE_URL` may override
//! the pack download base (mirroring `SPINE_BUNDLE_BASE_URL` /
//! `ALIGN_BUNDLE_BASE_URL`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::asset_copy;
use crate::packs::{self, PackTransport};

/// Must match the bundle id `scripts/build-dictionary-db.py` stamps into
/// the DB `meta` table and the bundle manifest.
pub const BUNDLE_ID: &str = "dictionary-en-wordnet2025-simple-v1";
const DB_FILE: &str = "dictionary.sqlite";
const VERIFIED_FILE: &str = "verified.json";
/// Size of the bundled DB (see
/// `.scratch/word-lookup/bundle/dictionary-bundle.json`). The hosted pack is
/// the raw DB, so this is also the wire size.
pub(crate) const DB_BYTES: u64 = 26_046_464;
/// Alias mirroring the model packs' `PACK_BYTES` naming.
pub(crate) const PACK_BYTES: u64 = DB_BYTES;
/// SHA-256 of the bundled DB (see
/// `.scratch/word-lookup/bundle/dictionary-bundle.json`).
pub(crate) const DB_SHA256: &str =
    "7c1a2c7549cde61b88d6e599fbd795f033685c965ca7d47f893f0aaf94da3700";

/// Project-hosted release assets only — never a third-party upstream URL.
const RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download";

/// Serialise installs so two lookups cannot install at once.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

fn dictionary_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("dictionary")
}

fn bundle_dir(app_data_dir: &Path) -> PathBuf {
    dictionary_root(app_data_dir).join(BUNDLE_ID)
}

fn manifest_document_for(bytes: u64, sha256: &str) -> String {
    format!(
        "{{\n  \"bundle_id\": \"{BUNDLE_ID}\",\n  \"file\": \"{DB_FILE}\",\n  \"bytes\": {bytes},\n  \"sha256\": \"{sha256}\"\n}}\n"
    )
}

/// The content-addressed pack file name for a packed SHA-256:
/// `<bundle id>-<sha256[:16]>.sqlite` (raw SQLite, no `.zst` frame).
pub(crate) fn pack_name() -> String {
    pack_name_for(DB_SHA256)
}

fn pack_name_for(sha256: &str) -> String {
    let short = sha256.get(..16).unwrap_or(sha256);
    format!("{BUNDLE_ID}-{short}.sqlite")
}

/// The project-hosted pack URL for the pinned pack, on the stable
/// `assets-v1` release (never GitHub's Latest release — the app release owns
/// Latest so `/releases/latest/download/latest.json` resolves). The
/// content-addressed name carries the pinned hash, so one stable tag serves
/// every build whose pins are unchanged.
pub(crate) fn pack_url() -> String {
    format!("{RELEASES_DOWNLOAD_BASE}/assets-v1/{}", pack_name())
}

/// The URL to download from: the derived project-release URL, unless a host
/// or dev build overrides the base with `DICTIONARY_BUNDLE_BASE_URL` (a
/// directory base the content-addressed pack name is appended to).
fn pack_download_url() -> String {
    match std::env::var("DICTIONARY_BUNDLE_BASE_URL") {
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

/// The host-development override, used as-is and never copied.
fn host_db() -> Option<PathBuf> {
    let path = std::env::var_os("POCKETLIBRARY_DICTIONARY_DB")?;
    let path = PathBuf::from(path);
    path.is_file().then_some(path)
}

/// Ready when a previous install left its verified marker and DB behind.
/// The DB is deliberately not re-hashed: the online cache writes into it.
fn installed_db(app_data_dir: &Path) -> Option<PathBuf> {
    let dir = bundle_dir(app_data_dir);
    let db = dir.join(DB_FILE);
    (dir.join(VERIFIED_FILE).is_file() && db.is_file()).then_some(db)
}

/// Whether the dictionary is usable right now, without downloading: a host
/// override DB, or a previous install's verified marker and DB. The DB is
/// not re-hashed (see [`installed_db`]). For `pack_service::pack_installed`.
pub(crate) fn dictionary_ready(app_data_dir: &Path) -> bool {
    host_db().is_some() || installed_db(app_data_dir).is_some()
}

/// Ensure the dictionary DB is installed under `app_data_dir` and return
/// its path. Errors are plain messages for the command layer to fold into
/// an "unavailable" outcome. When nothing is installed yet this downloads
/// the pack with fresh cancel/progress atomics (the lookup path has no
/// supervisor of its own); the pack gate normally installs it first.
pub fn ensure_dictionary_db(app_data_dir: &Path) -> Result<PathBuf, String> {
    if let Some(path) = host_db() {
        return Ok(path);
    }
    if let Some(path) = installed_db(app_data_dir) {
        return Ok(path);
    }
    let cancel = AtomicBool::new(false);
    let progress = AtomicU64::new(0);
    ensure_dictionary_pack(app_data_dir, &cancel, &progress)
}

/// Download (or reuse) the dictionary pack and install it, for the pack
/// supervisor. One download at a time for the dictionary root, then the
/// shared Range-resume fetcher; blocking, the supervisor worker calls it.
pub fn ensure_dictionary_pack(
    app_data_dir: &Path,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<PathBuf, String> {
    if let Some(path) = host_db() {
        progress.store(DB_BYTES, Ordering::SeqCst);
        return Ok(path);
    }
    if let Some(path) = installed_db(app_data_dir) {
        progress.store(DB_BYTES, Ordering::SeqCst);
        return Ok(path);
    }
    let _ = packs::recover_old_backups(&dictionary_root(app_data_dir));
    let transport = packs::WreqTransport::new()?;
    let lock = packs::download_lock(&dictionary_root(app_data_dir));
    let _download_guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let _guard = RESOLVE_LOCK
        .lock()
        .map_err(|_| "dictionary install lock poisoned".to_owned())?;
    tauri::async_runtime::block_on(download_dictionary_with(
        &transport,
        app_data_dir,
        DB_BYTES,
        DB_SHA256,
        &pack_download_url(),
        packs::available_bytes(app_data_dir),
        cancel,
        progress,
    ))
}

/// The pack download path, over an injected transport (the test seam,
/// mirroring the align/spine `download_pack_with`). The raw pack lands in
/// the pack-hash-keyed download staging directory and is hash-verified by
/// the fetcher (delete-and-retry-once on mismatch, storage guard reserving
/// installed + incoming bytes), then copied into a second hash-keyed
/// install staging directory, verified again, given its `verified.json`,
/// and renamed over any previous install only once verified — a failure at
/// any step leaves an existing install untouched. The installed DB is not
/// made immutable: later launches trust `verified.json` + file only (see
/// the module docs), so the online cache can keep writing into it.
async fn download_dictionary_with<T: PackTransport + ?Sized>(
    transport: &T,
    app_data_dir: &Path,
    pack_bytes: u64,
    pack_sha256: &str,
    url: &str,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<PathBuf, String> {
    if let Some(path) = host_db() {
        return Ok(path);
    }
    if let Some(path) = installed_db(app_data_dir) {
        progress.store(pack_bytes, Ordering::SeqCst);
        return Ok(path);
    }
    let root = dictionary_root(app_data_dir);
    let staging = packs::download_staging_dir(&root, BUNDLE_ID, pack_sha256);
    let pack_file = staging.join(DB_FILE);

    // Reuse a pack file a previous attempt already fetched whole (e.g. it
    // was cancelled during install); otherwise fetch through the shared
    // Range-resume fetcher, whose storage guard (installed + incoming pack
    // bytes + headroom, ~2x for this raw pack) runs before the `.part` grows.
    if asset_copy::verify_file(&pack_file, pack_bytes, pack_sha256).is_ok() {
        progress.store(pack_bytes, Ordering::SeqCst);
    } else {
        let part = packs::download_part(
            transport,
            &pack_name_for(pack_sha256),
            url,
            &staging,
            DB_FILE,
            pack_bytes,
            pack_sha256,
            pack_bytes,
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
    let install_staging = packs::install_staging_dir(&root, BUNDLE_ID, pack_sha256);
    let _ = fs::remove_dir_all(&install_staging);
    fs::create_dir_all(&install_staging)
        .map_err(|error| format!("create {}: {error}", install_staging.display()))?;
    let staged_db = install_staging.join(DB_FILE);
    fs::copy(&pack_file, &staged_db)
        .map_err(|error| format!("copy {}: {error}", pack_file.display()))?;
    // The fetcher already verified the download; verify the staged copy too
    // (the align/spine second line of defence) before it can be adopted.
    asset_copy::verify_file(&staged_db, pack_bytes, pack_sha256)?;

    asset_copy::install_verified_dir(
        &install_staging,
        &bundle_dir(app_data_dir),
        BUNDLE_ID,
        &manifest_document_for(pack_bytes, pack_sha256),
    )?;

    // The installed DB is verified now; the pack bytes have served their
    // purpose, so the download staging does not keep a second copy beside it.
    let _ = fs::remove_file(&pack_file);
    // A bundle bump leaves the superseded DB behind; drop other bundle
    // directories only after the new one is verified in place.
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name != BUNDLE_ID && !name.to_string_lossy().starts_with('.') {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    progress.store(pack_bytes, Ordering::SeqCst);
    Ok(bundle_dir(app_data_dir).join(DB_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::pin::Pin as StdPin;
    use std::sync::Mutex;

    use crate::packs::PackStream;

    struct FakeResponse {
        status: u16,
        chunks: Vec<Result<Vec<u8>, String>>,
    }

    /// Scripted transport: records every range request and plays back the
    /// queued responses in order (the packs fetcher tests' seam, copied so
    /// the dictionary pack path is exercised end to end without a network).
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

    fn whole(bytes: &[u8]) -> FakeResponse {
        FakeResponse {
            status: 200,
            chunks: vec![Ok(bytes.to_vec())],
        }
    }

    /// A tiny stand-in DB: the real pins are asserted separately below, so
    /// the download path can be exercised with fixture bytes and their own
    /// computed hash.
    const FIXTURE: &[u8] = b"SQLite format 3\0fixture dictionary bytes";

    fn run_download<T: PackTransport + ?Sized>(
        transport: &T,
        app_data_dir: &Path,
        cancel: &AtomicBool,
        progress: &AtomicU64,
    ) -> Result<PathBuf, String> {
        let sha = asset_copy::sha256_hex(FIXTURE);
        tauri::async_runtime::block_on(download_dictionary_with(
            transport,
            app_data_dir,
            FIXTURE.len() as u64,
            &sha,
            "https://example.test/dictionary.sqlite",
            None,
            cancel,
            progress,
        ))
    }

    #[test]
    fn dictionary_pins_are_the_bundled_db() {
        assert_eq!(BUNDLE_ID, "dictionary-en-wordnet2025-simple-v1");
        assert_eq!(DB_BYTES, 26_046_464);
        assert_eq!(PACK_BYTES, DB_BYTES);
        assert_eq!(
            DB_SHA256,
            "7c1a2c7549cde61b88d6e599fbd795f033685c965ca7d47f893f0aaf94da3700"
        );
        assert!(manifest_document_for(DB_BYTES, DB_SHA256).contains(DB_SHA256));
    }

    #[test]
    fn pack_name_and_url_are_content_addressed_on_assets_v1() {
        assert_eq!(
            pack_name(),
            "dictionary-en-wordnet2025-simple-v1-7c1a2c7549cde61b.sqlite"
        );
        assert_eq!(
            pack_url(),
            "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/\
             assets-v1/dictionary-en-wordnet2025-simple-v1-7c1a2c7549cde61b.sqlite"
        );
    }

    #[test]
    fn a_downloaded_dictionary_installs_verified_and_stays_writable() {
        let temp = tempfile::tempdir().expect("tempdir");
        let transport = FakeTransport::new(vec![whole(FIXTURE)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let path = run_download(&transport, temp.path(), &cancel, &progress)
            .expect("install from the pack");

        assert_eq!(fs::read(&path).unwrap(), FIXTURE);
        let dir = bundle_dir(temp.path());
        assert_eq!(path, dir.join(DB_FILE));
        assert_eq!(
            fs::read_to_string(dir.join(VERIFIED_FILE)).unwrap(),
            manifest_document_for(FIXTURE.len() as u64, &asset_copy::sha256_hex(FIXTURE))
        );
        assert_eq!(
            transport.requests(),
            vec![None],
            "exactly one pack request, no range on a fresh download"
        );
        assert_eq!(progress.load(Ordering::SeqCst), FIXTURE.len() as u64);

        // The installed DB is writable (the online cache writes into it):
        // readiness must survive content changes without a re-hash, exactly
        // as the old bundled install behaved.
        fs::write(&path, b"mutated by the online cache").expect("mutate installed db");
        assert_eq!(installed_db(temp.path()), Some(path.clone()));
        assert!(dictionary_ready(temp.path()));
    }

    #[test]
    fn a_cancelled_dictionary_download_keeps_its_part_and_installs_nothing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let transport = FakeTransport::new(vec![whole(FIXTURE)]);
        let cancel = AtomicBool::new(true);
        let progress = AtomicU64::new(0);

        let error =
            run_download(&transport, temp.path(), &cancel, &progress).expect_err("cancelled");
        assert_eq!(error, "cancelled");
        assert!(installed_db(temp.path()).is_none());
        let sha = asset_copy::sha256_hex(FIXTURE);
        let staging = packs::download_staging_dir(&dictionary_root(temp.path()), BUNDLE_ID, &sha);
        assert!(
            packs::part_path(&staging, DB_FILE, &sha).exists(),
            "the part is kept for a later resume"
        );
    }

    #[test]
    fn a_hash_mismatched_dictionary_pack_is_never_adopted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut wrong = FIXTURE.to_vec();
        wrong[0] ^= 0xff;
        // The fetcher deletes the corrupt part and retries exactly once.
        let transport = FakeTransport::new(vec![whole(&wrong), whole(&wrong)]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = run_download(&transport, temp.path(), &cancel, &progress)
            .expect_err("a corrupted pack must fail");
        assert!(error.contains("pinned hash"), "unexpected: {error}");
        assert_eq!(transport.requests(), vec![None, None], "exactly one retry");
        assert!(installed_db(temp.path()).is_none());
    }
}
