//! The bundled dictionary asset: install once, then look words up in it.
//!
//! `dictionary.sqlite` (built by `scripts/build-dictionary-db.py`, vendored
//! under `.scratch/word-lookup/bundle/`) ships in the APK under
//! `assets/dictionary/`. On first use it is copied into
//! `<app data>/dictionary/<bundle id>/`, verified by size and SHA-256, and
//! cached there — the copy stays writable because the core dictionary
//! module stores online-fallback hits in its `online_cache` table, so it
//! is *not* re-hashed on later launches the way the immutable align model
//! is. A build without the asset (host checks) reports absence and the
//! command answers "unavailable"; a corrupted asset at install time is an
//! error, never a silent download.
//!
//! Host development may point `POCKETLIBRARY_DICTIONARY_DB` at a generated
//! bundle DB to use it as-is.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::asset_copy::{self, Asset, AssetSource};

/// Must match the bundle id `scripts/build-dictionary-db.py` stamps into
/// the DB `meta` table and the bundle manifest.
pub const BUNDLE_ID: &str = "dictionary-en-wordnet2025-simple-v1";
const DB_FILE: &str = "dictionary.sqlite";
const VERIFIED_FILE: &str = "verified.json";
/// Size and SHA-256 of the bundled DB (see
/// `.scratch/word-lookup/bundle/dictionary-bundle.json`).
const DB_BYTES: u64 = 26_046_464;
const DB_SHA256: &str = "7c1a2c7549cde61b88d6e599fbd795f033685c965ca7d47f893f0aaf94da3700";
const ASSET_NAME: &str = "dictionary/dictionary.sqlite";

/// Serialise installs so two lookups cannot install at once.
static RESOLVE_LOCK: Mutex<()> = Mutex::new(());

fn dictionary_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("dictionary")
}

fn bundle_dir(app_data_dir: &Path) -> PathBuf {
    dictionary_root(app_data_dir).join(BUNDLE_ID)
}

fn manifest_document() -> String {
    format!(
        "{{\n  \"bundle_id\": \"{BUNDLE_ID}\",\n  \"file\": \"{DB_FILE}\",\n  \"bytes\": {DB_BYTES},\n  \"sha256\": \"{DB_SHA256}\"\n}}\n"
    )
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

/// Ensure the dictionary DB is installed under `app_data_dir` and return
/// its path. Errors are plain messages for the command layer to fold into
/// an "unavailable" outcome.
pub fn ensure_dictionary_db(app_data_dir: &Path) -> Result<PathBuf, String> {
    if let Some(path) = host_db() {
        return Ok(path);
    }
    if let Some(path) = installed_db(app_data_dir) {
        return Ok(path);
    }
    let source = asset_copy::apk_asset_source()
        .ok_or_else(|| "no bundled dictionary asset in this build".to_owned())?;
    ensure_dictionary_db_with(app_data_dir, source)
}

fn ensure_dictionary_db_with(
    app_data_dir: &Path,
    source: &dyn AssetSource,
) -> Result<PathBuf, String> {
    let _guard = RESOLVE_LOCK
        .lock()
        .map_err(|_| "dictionary install lock poisoned")?;
    if let Some(path) = installed_db(app_data_dir) {
        return Ok(path);
    }
    let root = dictionary_root(app_data_dir);
    let staged = root.join(format!(".{BUNDLE_ID}.install"));
    let _ = fs::remove_dir_all(&staged);
    let asset = Asset {
        name: ASSET_NAME,
        zstd: false,
        bytes: DB_BYTES,
        sha256: DB_SHA256,
        local: DB_FILE,
        installed_bytes: DB_BYTES,
        installed_sha256: DB_SHA256,
    };
    if !asset_copy::install_assets(&[asset], source, &staged)? {
        return Err("no bundled dictionary asset in this build".to_owned());
    }
    fs::write(staged.join(VERIFIED_FILE), manifest_document())
        .map_err(|error| format!("write verified.json: {error}"))?;
    let target = bundle_dir(app_data_dir);
    let _ = fs::remove_dir_all(&target);
    fs::create_dir_all(&root).map_err(|error| format!("create {}: {error}", root.display()))?;
    fs::rename(&staged, &target)
        .map_err(|error| format!("install {}: {error}", target.display()))?;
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
    Ok(target.join(DB_FILE))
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

    #[test]
    fn absent_asset_is_an_error_not_a_download() {
        // The happy path (copy, verify, rename) is asset_copy's, covered
        // by its own tests; here the pins are the real bundle's, so only
        // the absence behaviour can be exercised with a tiny fixture.
        let temp = tempfile::tempdir().expect("tempdir");
        let sources = MapAssets(BTreeMap::new());
        let error = ensure_dictionary_db_with(temp.path(), &sources)
            .expect_err("absent asset must be an error at this layer");
        assert!(
            error.contains("no bundled dictionary"),
            "unexpected: {error}"
        );
    }
}
