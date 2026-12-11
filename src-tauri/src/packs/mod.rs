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
//!
//! Implementation is split by concern into the `storage`, `staging`,
//! `fetch`, `gc` and `sweep` submodules; the `pub(crate)` re-exports below
//! keep the `packs::` paths existing callers use.

mod fetch;
mod gc;
mod staging;
mod storage;
mod sweep;

#[allow(unused_imports)] // some re-exported paths are only used from test code
pub(crate) use fetch::{
    PackStream, PackTransport, WreqTransport, download_part, fetch_file_with_retry,
};
pub(crate) use gc::{GcOptions, gc_pack_root};
#[allow(unused_imports)]
pub(crate) use staging::{
    content_key, download_lock, download_staging_dir, install_staging_dir, part_path,
};
#[allow(unused_imports)]
pub(crate) use storage::{
    STORAGE_HEADROOM, available_bytes, check_storage, required_bytes, storage_guard,
};
pub(crate) use sweep::recover_old_backups;
