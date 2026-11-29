# BitTorrent engines for PocketLibrary (Rust + Tauri v2, Android aarch64)

Research date: **2026-11-29**. Everything below was read from crates.io's API/HTML, docs.rs,
the upstream git repositories (raw file contents at the default branch), and GitHub's issue/PR
API. No crate was compiled and nothing in the repo was touched, so **no claim about "it builds
here" is mine** — where a build is claimed, it is quoted from someone else and attributed.

Repo note that matters for citation: the `librqbit` crate's `repository` field points at
**`github.com/ikatson/rqbit`**, not `rqbit/rqbit` (that path 404s).

---

## Verdict table

| Crate | Latest + date | Licence | Embedded engine? | No-upload? | Selective files? | Android risk | Verdict |
|---|---|---|---|---|---|---|---|
| **`librqbit`** | **9.1.0 — 2026-10-29** | Apache-2.0 | Yes, in-process (`Session`) | Runtime flag, gated behind the `disable-upload` cargo feature; enforced at bitfield/HAVE/request level | Yes — `AddTorrentOptions::only_files` (`Vec<usize>`) + `only_files_regex` | **Medium.** Compiles for `aarch64-linux-android` (evidence below). HTTPS needs `rustls-platform-verifier` JNI init or it *panics* on first HTTPS use in 9.1.0 | **Keep. Pin 9.1.0.** It is still the best fit; two known Android/TLS warts need a decision |
| `fx-torrent` | 0.10.5 — 2026-11-26 | Apache-2.0 | Yes (`FxSession`) | Runtime `TorrentFlags::UploadMode` (omit it to disallow upload) | Yes — `Torrent::prioritize_files` | Unknown. No Android CI/target matrix found; README says "Linux, MacOS and Windows" | Credible fallback if librqbit's TLS story blocks us. No fastresume state, so resume = re-hash |
| `torrent` (mogeko) | 0.1.10 — 2026-07-20 | MIT | Yes | **No** — no switch; `SessionConfig` only has upload *rate* and *slot* limits | **No** documented file-selection API | Unknown | Reject |
| `mtorrent` | 0.10.1 — 2026-10-10 | Apache-2.0 | **No** — `pub mod app; pub mod utils;` is the whole public API, engine is `pub(crate)` | n/a | README claims selective download | Unknown | Reject (not a library) |
| `cratetorrent` | 0.1.0 — 2020-12-22 | MIT OR Apache-2.0 | Yes | n/a | n/a | n/a | Reject (last commit 2022-03-29) |
| `irontide` | 1.7.0 — 2026-07-18 | **GPL-3.0-or-later** | Yes | Unknown | Unknown | n/a | Reject (licence) |
| `hightorrent` | 0.4.1 — 2026-05-28 | **AGPL-3.0-only** | Not a full client engine | n/a | n/a | n/a | Reject (licence + not an engine) |
| `urtorrent` | 0.14.3 — 2026-10-11 | Apache-2.0 | Yes | Unknown | Unknown | **High** — io_uring only, Linux | Reject |
| `magpie-bt-core` | 0.1.3 — 2026-04-20 | Apache-2.0 OR MIT | Half-built ("M0 in progress") | n/a | n/a | Unix only, pre-alpha | Reject (too early) |
| `typebit` | 0.1.10 — 2026-11-20 | non-standard | no_std engine | Unknown | Unknown | Unknown | Reject (licence undeclared/non-standard, 207 downloads) |
| `libtorrent-sys` + `libtorrent` | 1.0.0 / 0.1.1 — 2022-06 | MIT | FFI to libtorrent-rasterbar (C++) | Yes (libtorrent has flags) | Yes | **High** — must cross-build Boost + libtorrent for aarch64 Android | Reject |
| `lt-rs` | 0.1.4 — 2026-02-16 | MIT | FFI to libtorrent | Yes | Yes | **High** — same C++ cross-build | Reject |
| `transmission-rpc` | 0.5.0 — 2025-02-12 | MIT | No (daemon RPC) | n/a | n/a | n/a | Reject (needs a daemon) |
| `transmission_rs` | 0.8.13 — 2026-05-08 | MIT | No (daemon RPC) | n/a | n/a | n/a | Reject (needs a daemon) |
| `qbittorrent-api` | 0.7.1 — 2026-10-20 | **AGPL-3.0-only** | No (daemon RPC) | n/a | n/a | n/a | Reject (daemon + licence) |
| `qbit-rs` | 0.6.0 — 2026-07-19 | MIT | No (daemon RPC) | n/a | n/a | n/a | Reject (needs a daemon) |
| `deluge-rpc` | 0.8.0 — 2021-01-11 | GPL-3.0-only | No (daemon RPC) | n/a | n/a | n/a | Reject (dead + daemon + licence) |
| `aria2-rs` | 0.3.3 — 2025-06-15 | MIT/Apache-2.0 | No (aria2 daemon/sidecar) | n/a | n/a | n/a | Reject (sidecar binary) |
| `lava_torrent` | 0.11.1 — 2023-05-01 | MIT OR Apache-2.0 | **Parsing only** | — | — | — | Use only for metainfo parsing |
| `bendy` | 0.6.1 — 2025-11-10 | BSD-3-Clause | **Bencode only** | — | — | — | Not an engine |
| `serde_bencode` | 0.2.4 — 2023-10-09 | MIT | **Bencode only** | — | — | — | Not an engine |
| `torrent-parse` | — | — | **Does not exist on crates.io** | — | — | — | — |
| `btlink`, `rust-torrent` | — | — | **Do not exist on crates.io** | — | — | — | — |

---

## 1. `librqbit` — the pick

### 1.1 Version: 9.1.0 is current

`https://crates.io/api/v1/crates/librqbit` (read 2026-11-29) returns
`max_version` / `newest_version` / `max_stable_version` = **`9.1.0`**, and version `9.1.0`
created **2026-10-29T20:05:38Z**, licence `Apache-2.0`. So **9.1.0 is still current**; there is
no 9.1.1 or 9.2.x. The repo's `main` is also at workspace `version = "9.1.0"`
([Cargo.toml](https://github.com/ikatson/rqbit/blob/main/Cargo.toml)), last push
2026-11-03 (`api.github.com/repos/ikatson/rqbit`), i.e. 9.1.0 plus unmerged PRs.

Licence: the root [`LICENSE`](https://github.com/ikatson/rqbit/blob/main/LICENSE) is the Apache
2.0 text ("Copyright 2021 Igor Katson"). GitHub's API reports `NOASSERTION` for the repo, which
is a detector artefact, not a second licence.

The crate is `edition = "2024"` and declares **no `rust-version`**; its CI compatibility matrix
tests **1.94 and 1.97** (`.github/workflows/test.yml`, `check-rust-compat`), so the de-facto MSRV
is ~1.94. Any recent stable Android toolchain from that era is fine.

### 1.2 `disable-upload` — what it actually is (the brief is wrong here)

The feature exists. From [`crates/librqbit/Cargo.toml`](https://github.com/ikatson/rqbit/blob/main/crates/librqbit/Cargo.toml):

```toml
[features]
default = ["default-tls", "http-api-client"]
...
default-tls = [
    "reqwest/default-tls",
    "sha1w/sha1-crypto-hash",
    "librqbit-core/sha1-crypto-hash",
]
rust-tls = ["reqwest/rustls", "sha1w/sha1-ring", "librqbit-core/sha1-ring"]
...
disable-upload = []
```

`disable-upload` is an **empty feature**. It does not delete upload code; it *unlocks a runtime
switch*. In `session.rs` the option only exists under the feature:

```rust
#[cfg(feature = "disable-upload")]
pub disable_upload: bool,        // SessionOptions, session.rs:476-477
```

and the getter is a hard `false` without it (`crates/librqbit/src/torrent_state/mod.rs:127-134`):

```rust
#[cfg(feature = "disable-upload")]
pub fn disable_upload(&self) -> bool { self._disable_upload }

#[cfg(not(feature = "disable-upload"))]
pub const fn disable_upload(&self) -> bool { false }
```

**So: without the feature you cannot disable upload at all; with the feature you still must set
`SessionOptions::disable_upload: true` at runtime.** "Impossible at compile time" is not
achievable in the sense of *removing the code*; what is achievable is "the binary we ship has no
code path that will ever serve a piece, and the switch is not even present unless we turned it
on". The maintainer states the intent of the flag in
[issue #251](https://github.com/ikatson/rqbit/issues/251) (2024-10-03): *"moved upload disabling
under a feature flag, so that it's not exposed in CI builds, but still possible to do it if you
are ready to compile from source with non-default options."* Consequence:
[#314](https://github.com/ikatson/rqbit/issues/314) — the released `rqbit` binaries do **not**
have `--disable-upload`.

### 1.3 Does it stop uploading pieces we already have? Yes.

`crates/librqbit/src/torrent_state/live/mod.rs`:

* **No bitfield advertisement** (line 1224-1230):
  ```rust
  fn should_send_bitfield(&self) -> bool {
      if self.state.torrent().options.disable_upload() { return false; }
      self.state.get_approx_have_bytes() > 0
  }
  ```
* **No HAVE messages** (line 1232-1238): `should_transmit_have()` returns
  `!options.disable_upload()` — with a comment that they now announce HAVEs even for pieces the
  peer already claims, to avoid anti-leech bans, *except* when upload is disabled.
* **Piece requests are refused** (line 1482-1485):
  ```rust
  fn on_download_request(&self, request: Request) -> anyhow::Result<()> {
      if self.state.torrent().options.disable_upload() {
          anyhow::bail!("upload disabled, but peer requested a piece")
      }
  ```
* **No new peers once finished** (line 613-619): `task_peer_adder` skips every candidate when
  `disable_upload() && is_finished_and_no_active_streams()`.

That is mid-download blocking, not "stop seeding after completion". The remaining hole is
*incoming* connections: they are still accepted and handshaken (only the piece request is
refused) — see open PR [#667](https://github.com/ikatson/rqbit/pull/667), which adds the gate on
the incoming path. We close that hole ourselves by setting `listen: None` (see 1.4).

### 1.4 `SessionOptions` — the fields that matter

From `crates/librqbit/src/session.rs:424-487` (docs verbatim):

```rust
pub struct SessionOptions {
    /// DHT configuration. Set to None to disable DHT entirely.
    /// Defaults to DHT enabled with persistence.
    pub dht: Option<DhtSessionConfig>,

    /// What network device to bind to for DHT, BT-UDP, BT-TCP, trackers and LSD.
    /// On OSX will use IP(V6)_BOUND_IF, on Linux will use SO_BINDTODEVICE.
    pub bind_device_name: Option<String>,

    /// Disable tracker communication
    pub disable_trackers: bool,

    /// Enable fastresume, to restore state quickly after restart.
    pub fastresume: bool,

    /// Turn on to dump session contents into a file periodically, so that on next start
    /// all remembered torrents will continue where they left off.
    pub persistence: Option<SessionPersistenceConfig>,

    pub peer_id: Option<Id20>,

    /// Options for listening on TCP and/or uTP for incoming connections.
    pub listen: Option<ListenerOptions>,
    /// Options for connecting to peers (for outgiong connections).
    pub connect: Option<ConnectionOptions>,

    pub default_storage_factory: Option<BoxStorageFactory>,
    pub cancellation_token: Option<CancellationToken>,
    /// how many concurrent torrent initializations can happen
    pub concurrent_init_limit: Option<usize>,
    /// How many blocking threads does the tokio runtime have.
    pub runtime_worker_threads: Option<usize>,
    pub root_span: Option<tracing::Span>,
    pub ratelimits: LimitsConfig,
    pub blocklist_url: Option<String>,
    pub allowlist_url: Option<String>,
    pub trackers: HashSet<url::Url>,
    /// Default peer limit per torrent.
    pub peer_limit: Option<usize>,

    #[cfg(feature = "disable-upload")]
    pub disable_upload: bool,

    /// Disable LSD multicast
    pub disable_local_service_discovery: bool,

    /// Force IPv4 only.
    pub ipv4_only: bool,

    /// Override the client name and version used in User-Agent headers and
    /// peer extended handshakes. Defaults to "rqbit X.Y.Z".
    pub client_name_and_version: Option<String>,
}
```

Corrections and specifics:

* **There is no `peer_connect_timeout` on `SessionOptions`.** The brief's field name is from an
  older release. In 9.1.0 it lives on `PeerConnectionOptions`
  (`crates/librqbit/src/peer_connection.rs:69-86`) and is reached via
  `SessionOptions::connect.peer_opts` / `AddTorrentOptions::peer_opts`:
  ```rust
  pub struct PeerConnectionOptions {
      pub connect_timeout: Option<Duration>,
      pub read_write_timeout: Option<Duration>,
      pub keep_alive_interval: Option<Duration>,
      /// The most chunk requests to keep outstanding per peer (default 128, and
      /// never more than the peer's reqq). ...
      pub max_request_window: Option<usize>,
  }
  ```
* **`listen: None` really means no listener.** `session.rs:598-611`:
  `if let Some(listen_opts) = opts.listen.take() { ...start... } else { None }`. No TCP, no uTP,
  no UPnP. This is how we make "no seed" airtight without relying on `disable_upload` alone
  (and it also removes the inbound `ut_metadata` serving that #667 notes).
  Trade-off: without a listener there is no uTP socket, so outgoing uTP is unavailable —
  `stream_connect` only gets `utp_socket: listen_result...utp_socket` (`session.rs:734-744`).
  TCP-only outbound is fine for a downloader.
* **`ratelimits`** is `LimitsConfig { upload_bps: Option<NonZeroU32>, download_bps: Option<NonZeroU32> }`
  (`crates/librqbit/src/limits.rs`). Per-session and per-torrent (`AddTorrentOptions::ratelimits`).
* **`dht`** is `Option<DhtSessionConfig { bootstrap_addrs, port, persistence }>` with
  `persistence: Option<DhtPersistenceConfig>` (`session.rs:399-422`), default
  `Some(DhtPersistenceConfig::default())`. **Set this explicitly** — see 1.7.
* **`disable_local_service_discovery`** — LSD is `librqbit-lsd`, its own UDP-multicast (BEP 14)
  implementation over dual-stack sockets; `mdns-sd` is a dependency of the `rqbit` *CLI* crate,
  not of `librqbit` (`crates/librqbit_lsd/Cargo.toml`). Set it `true` — Android needs a
  `MulticastLock` for reliable multicast receive anyway.
* `disable_trackers` exists both per-session and per-torrent (`AddTorrentOptions::disable_trackers`).

### 1.5 Selective file download: `only_files` yes, `OnlyFiles` no

`AddTorrentOptions` (`crates/librqbit/src/session.rs:247-301`), verbatim:

```rust
/// Options for adding new torrents to the session.
//
// Serialize/deserialize is for Tauri.
#[derive(Default, Serialize, Deserialize)]
pub struct AddTorrentOptions {
    /// Start in paused state.
    pub paused: bool,
    /// A regex to only download files matching it.
    pub only_files_regex: Option<String>,
    /// An explicit list of file IDs to download.
    /// To see the file indices, run with "list_only".
    pub only_files: Option<Vec<usize>>,
    /// Allow writing on top of existing files, including when resuming a torrent.
    /// You probably want to set it, however for safety it's not default.
    ///
    /// Even when all the torrent pieces have been written, `overwrite` needs to
    /// be enabled in order to resume/seed the torrent.
    pub overwrite: bool,
    /// Only list the files in the torrent without starting it.
    pub list_only: bool,
    /// The output folder for the torrent. If not set, the session's default one will be used.
    pub output_folder: Option<String>,
    /// Sub-folder within session's default output folder. Will error if "output_folder" if also set.
    /// By default, multi-torrent files are downloaded to a sub-folder.
    pub sub_folder: Option<String>,
    /// Peer connection options, timeouts etc. If not set, session's defaults will be used.
    pub peer_opts: Option<PeerConnectionOptions>,
    pub force_tracker_interval: Option<Duration>,
    pub disable_trackers: bool,
    pub ratelimits: LimitsConfig,
    pub initial_peers: Option<Vec<SocketAddr>>,
    pub peer_limit: Option<usize>,
    pub preferred_id: Option<usize>,
    #[serde(skip)]
    pub storage_factory: Option<BoxStorageFactory>,
    pub trackers: Option<Vec<String>>,
}
```

Usage: add with `list_only: true` first, read `AddTorrentResponse::ListOnly { info, .. }` /
`TorrentDetailsResponse.files[].included`, then add again with
`only_files: Some(vec![...])`. `select!` is per-index; selection also exists as
`session.update_only_files(&handle, &HashSet<usize>)` at runtime (`api.rs:... api_torrent_action_update_only_files`),
so you can change the set mid-download. For magnets, the selection can be carried inside the
magnet string (`Magnet::from_id20(hash, trackers, only_files)`, see
`session_persistence/mod.rs::SerializedTorrent::into_add_torrent`).

**Two caveats you will actually hit:**

1. Pieces are the unit of transfer, so a piece that straddles a selected/unselected boundary is
   downloaded whole. For audio-only selection in a typical multi-file torrent that is noise.
2. `FilesystemStorage::init` opens **and creates every file in the torrent**, selected or not
   (`crates/librqbit/src/storage/filesystem/fs.rs:125-170` — a plain loop over
   `metadata.file_infos`). Unselected files therefore exist in the output folder (zero/short
   length until a boundary piece writes into them). The existing "copy out through the sink"
   step must copy only the files we selected, or it will copy video placeholders too.

### 1.6 Storage: sync trait, positioned vectored writes, fd-friendly

`crates/librqbit/src/storage/mod.rs`, module doc verbatim:

> This is deliberately sync, not async by design, for several reasons. […] On the write path
> (download), we write straight from the peer's socket buffer into the file. […] We use
> positioned vectored writes (pwritev). Tokio doesn't support that. Positioned so that writing
> can be done to files in parallel without locks. Vectored so that we issue 1 write call for a
> potentially non-contiguous chunk.

```rust
pub trait StorageFactory: Send + Sync + Any {
    type Storage: TorrentStorage;
    fn create(&self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata)
        -> anyhow::Result<Self::Storage>;
    fn create_and_init(...) -> ... { ... }
    fn is_type_id(&self, type_id: TypeId) -> bool { ... }
    fn clone_box(&self) -> BoxStorageFactory;
}

pub trait TorrentStorage: Send + Sync {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> anyhow::Result<()>;
    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> anyhow::Result<()>;
    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> anyhow::Result<()>;
    fn pwrite_all_vectored(&self, file_id: usize, offset: u64, bufs: [IoSlice<'_>; 2]) -> anyhow::Result<usize> { ... }
    fn remove_file(&self, file_id: usize, filename: &Path) -> anyhow::Result<()>;
    fn remove_directory_if_empty(&self, path: &Path) -> anyhow::Result<()>;
    fn ensure_file_length(&self, file_id: usize, length: u64) -> anyhow::Result<()>;
    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>>;
    fn on_piece_completed(&self, _piece_index: ValidPieceIndex) -> anyhow::Result<()> { Ok(()) }
}
```

* **Sync, not async** — confirmed by the doc and by the signature (no `async fn`).
* **Positioned vectored writes** — `pwrite_all_vectored([IoSlice; 2])`; the built-in impl calls
  `nix::sys::uio::pwritev` via `crates/librqbit/src/storage/filesystem/opened_file.rs`.
* **Could it write through an fd instead of a path?** The trait hands you `file_id` + offset +
  buffer and nothing else; you decide the mapping. So yes, an implementation that holds
  `OwnedFd`s (or SAF-backed `File`s) and ignores `Path` entirely is possible. **[inferred from
  the trait shape — I did not implement one.]** But: `json.rs::update_db` starts with
  ```rust
  if !torrent.shared.storage_factory.is_type_id(TypeId::of::<FilesystemStorageFactory>()) {
      bail!("storages other than FilesystemStorageFactory are not supported");
  }
  ```
  so **a custom `StorageFactory` and `SessionPersistenceConfig::Json` are mutually exclusive**.
  Since fastresume is a requirement, plan on `FilesystemStorageFactory` pointed at app-private
  storage, not a custom fd-based store.

### 1.7 Resume across process death (fastresume)

Two independent pieces:

**(a) Torrent list metadata** — `SessionPersistenceConfig::Json { folder }`
(`session.rs:385-397`). `JsonSessionPersistenceStore` writes, atomically via tmp+rename:

* `<folder>/session.json` — id → `{info_hash, trackers, output_folder, only_files, is_paused}`
* `<folder>/<info_hash>.torrent` — the metainfo bytes (so a magnet resumes without re-fetch)
* `<folder>/<info_hash>.bitv` — the have-bitfield

On `Session::new_with_opts`, if `persistence` is set, it replays every stored torrent
(`session.rs:868-880`) using `SerializedTorrent::into_add_torrent`, which **forces
`overwrite: true`** — matching the `overwrite` doc ("needed in order to resume").

**(b) The have-bitfield** — `DiskBackedBitV` (`crates/librqbit/src/bitv.rs`): an in-RAM
`BitBox` that is `pwrite`+`fsync`ed to `<infohash>.bitv` by a dedicated flusher task.

**Does it survive a kill mid-download? Yes, with a bounded loss.**
`crates/librqbit/src/torrent_state/live/mod.rs`:

```rust
const FLUSH_BITV_EVERY_BYTES: u64 = 16 * 1024 * 1024;   // line ~847
...
locked.unflushed_bitv_bytes += self.metadata.lengths().piece_length(id) as u64;
if locked.unflushed_bitv_bytes >= FLUSH_BITV_EVERY_BYTES { locked.try_flush_bitv(&self.shared, true) }
```
plus an async flush on completion and a flush on `Drop`. So a `SIGKILL` loses at most ~16 MiB of
*bitfield* state (the data itself is already `pwrite`n). On restart `validate_fastresume`
(`torrent_state/initializing.rs:86-187`) rejects a bitfield of the wrong length, then re-hashes
at least one piece per file plus a randomised sample (`MAX_FASTRESUME_CHECKS`), and on any
mismatch clears the bitfield and does a full check:

```rust
warn!(..., "data corrupted, ignoring fastresume data");
bitv_factory.clear(self.shared.id.into()).await
```

Note `fsync` is only on the `.bitv`, not on the data files, so a *power loss* (not a process
kill) can leave a piece that the bitfield claims; the sampling check is what catches it.
`fastresume: bool` in `SessionOptions` is a separate switch, and `persistence_factory`
(`session.rs:657`) only builds the real store when it is on.

**Android gotcha (important):** `SessionPersistenceConfig::default_json_persistence_folder()`
uses `get_configuration_directory("session")` → `directories::ProjectDirs::from(...)`
(`crates/librqbit_core/src/directories.rs`). On Android that returns `None`, so you **must** pass
`folder: Some(<app-private dir>)` and also pass an explicit `DhtPersistenceConfig { config_filename: Some(...) }`
or `persistence: None`. This is exactly the failure a user hit in
[issue #518](https://github.com/ikatson/rqbit/issues/518) (2025-12-09):
`error dumping DHT: error renaming ".../dht.json.tmp.9489" to ".../app_flutter": Is a directory`.

### 1.8 Android

* **No Android CI.** `.github/workflows/` has only `release-{linux,osx,windows}.yml` and
  `test.yml` (windows/macos/ubuntu matrix). The repo tree has no `android/` directory. So:
  upstream does not build or test Android.
* **Prior art exists, in a PR.** [#722](https://github.com/ikatson/rqbit/pull/722) (opened
  2026-10-31, still **open**) is titled *"fix(librqbit): don't panic on HTTPS on Android with
  rust-tls"*. Its problem statement:
  > With the `rust-tls` feature reqwest 0.13 verifies certificates through
  > `rustls-platform-verifier`. On Android that verifier panics (`Expect rustls-platform-verifier
  > to be initialized`) unless the embedding app ran the JNI init and bundled the verifier's
  > Kotlin component, which a library can't guarantee. Every `https://` tracker announce,
  > `.torrent` URL fetch or blocklist download then panics inside the task polling it; for a
  > magnet it is the `add_torrent` future itself, so metadata resolution dies together with DHT
  > discovery.

  and its verification note is the single best Android datapoint I found:
  > `cargo check -p librqbit --target aarch64-linux-android --no-default-features --features
  > rust-tls` (NDK 28) passes, so the `cfg(android)` code compiles. I did not run it on a device
  > in this PR's test run; the original panic was observed in an Android app embedding librqbit.

  That is: **cross-compilation for aarch64-linux-android works, with `rust-tls`, NDK 28** — and
  the only blocker is TLS trust-store init. The fix is a runtime panic, not a build failure.
* **Both TLS features hit that path in 9.1.0.** `librqbit` asks for `reqwest = "0.13"`, which
  today resolves to 0.13.5, whose features are
  ([crates.io reqwest 0.13.5](https://crates.io/api/v1/crates/reqwest)):
  ```json
  "default-tls": ["rustls"],
  "rustls": ["__rustls-aws-lc-rs", "dep:rustls-platform-verifier", "__rustls"],
  "rustls-no-provider": ["dep:rustls-platform-verifier", "__rustls"]
  ```
  So `librqbit/default-tls` → `reqwest/default-tls` → `reqwest/rustls` → **both** aws-lc-rs and
  `rustls-platform-verifier`. The brief's "OpenSSL (default TLS)" premise is out of date:
  **`librqbit` 9.1.0 needs no OpenSSL at all** on any target. (`openssl` appears only in the
  `rqbit` *binary* crate, optional and vendored — `crates/rqbit/Cargo.toml`.) The real fork in
  the road is rustls' Android trust store, not OpenSSL.
* **`aws-lc-rs` is officially fine on Android.** Its own platform table lists
  `aarch64-linux-android` with **Build ✓ Tests ✓**
  ([book/src/platform_support.md](https://github.com/aws/aws-lc-rs/blob/main/book/src/platform_support.md)),
  and non-FIPS builds need "the only build requirement is a C/C++ compiler" — no CMake, no
  bindgen, no Go ([book/src/platform_support.md](https://github.com/aws/aws-lc-rs/blob/main/book/src/platform_support.md)).
  PR [#692](https://github.com/ikatson/rqbit/pull/692) calls aws-lc-rs "no usable Android story";
  **that claim does not hold against aws-lc-rs' own docs or against #722's NDK 28 check.** It is
  a size/compile-time argument, not a portability one.
* **How to fix the verifier without patching:** `rustls-platform-verifier` 0.7.1 documents the
  Android setup (Gradle Maven repo + a Kotlin component + a JNI init) and exports
  `init_with_env(&mut JNIEnv, context)`, `init_with_refs(...)`, `init_with_runtime(...)`
  ([docs.rs](https://docs.rs/rustls-platform-verifier/0.7.1/rustls_platform_verifier/android/index.html)).
  A Tauri v2 Android app owns `MainActivity`, so it can call `init_with_env` from JNI before
  anything creates a `Session`. Cost: a Maven repo entry, a Kotlin dependency pinned to the
  `Cargo.lock` version, and one `external fun` bridge.
  Alternative with no JNI: PR #722's approach is to pin `webpki-root-certs` on Android — **only
  available as an unmerged PR**, so it means a `[patch.crates-io]`/git pin.
* **Transitive deps that could bite on Android, checked against the actual dependency list**
  (`crates.io` deps for `librqbit` 9.1.0 + `crates/librqbit/Cargo.toml`): `nix` (feature `uio`,
  for `pwritev` — Android is Linux-ABI, fine), `socket2`, `memmap2`, `rlimit` (only used by the
  free function `try_increase_nofile_limit()` in `lib.rs:123-125`, which the *binary* calls — we
  simply don't), `walkdir`, `regex`, `dashmap`, `governor`, `reqwest`, `uuid`,
  `librqbit-utp` 0.7.0 (which pulls `dontfrag`), `librqbit-dualstack-sockets` 0.7.0,
  `librqbit-lsd` (BEP-14 multicast, no `mdns-sd` — only if LSD is on, and we turn it off),
  `librqbit-upnp` (only if UPnP is on — off with `listen: None`).
  `windows` is a `cfg(windows)` dep. `SO_BINDTODEVICE` handling is under `cfg(target_os = "linux")`
  and we never set `bind_device_name`.
  Not verified: `dontfrag`'s behaviour on Android (used by uTP; disabling the listener removes
  it from the hot path anyway).
* **Tokio runtime:** `BlockingSpawner::new` inspects
  `tokio::runtime::Handle::current().runtime_flavor()` and only uses `block_in_place` on a
  multi-thread runtime, otherwise it calls the function directly
  (`crates/librqbit/src/spawn_utils.rs`). So it works on either flavour. Tauri v2's
  `tauri::async_runtime` builds `TokioRuntime::new()`, i.e. the default **multi-thread**
  runtime (`crates/tauri/src/async_runtime.rs`, `fn default_runtime()`), which is the good case.
  `Session::new_with_opts` is `async` and must be called inside that runtime.
  This combination is proven in-tree: rqbit itself ships a **Tauri v2 desktop app** that embeds
  `librqbit` in-process (`desktop/src-tauri/`, `tokio = { features = ["rt-multi-thread"] }`,
  `librqbit = { features = [..., "default-tls"] }`, `Session::new_with_opts(...)`,
  `#[cfg(feature = "disable-upload")] disable_upload: ...`) — a working reference implementation
  of exactly our integration.

### 1.9 Dependency count, size, edition

* **Direct, non-optional deps: 57** for `librqbit` 9.1.0 (crates.io dependency API; the count
  includes two `anyhow` entries and 12 `librqbit-*` sub-crates). Notable weight: `reqwest`,
  `tokio`, `serde`/`serde_json`/`serde_with`, `regex`, `dashmap`, `governor`, `axum-extra`
  (non-optional even without the `http-api` feature), `memmap2`, `walkdir`, `uuid`, `socket2`,
  `nix`, `rlimit`, `mime_guess`, `intervaltree`, `bitvec`.
* **Transitive: ~199 unique crates** — **approximate** and **[inferred]**: I BFS'd the crates.io
  sparse index (`index.crates.io`) over non-dev, non-optional deps from `librqbit` 9.1.0, taking
  each dependency's latest version rather than the exact resolved one, and I did not strip
  other-platform crates. The repo's committed `Cargo.lock` has **722 packages**, but that lock
  covers the CLI + the Tauri desktop app + sqlx/postgres + axum/prometheus, so it is *not* a
  librqbit figure.
* **Binary size impact: not stated anywhere.** rqbit's release binaries are 17–25 MB per
  [#314](https://github.com/ikatson/rqbit/issues/314) (8.0.0 artefacts, whole CLI with TLS and
  postgres), which is the only number I found in the sources and is not a librqbit-only figure.
  I could not measure (no cargo allowed).
* **Edition 2024, MSRV ~1.94** (see 1.1).

### 1.10 Known problems worth tracking

* [#667](https://github.com/ikatson/rqbit/pull/667) (**open**, 2026-09-17): `PeerStates::states`
  grows unbounded — "entries are created for every incoming connection and every address learned
  from trackers/DHT/PEX, but entries of peers that died or are no longer needed were never
  removed"; on the reporter's machine ~60k peers and "hundreds of MB of RSS". For a long single
  audiobook download this is a slow leak whose size depends on peer churn; with `listen: None`
  we remove the incoming half of the source. Unmerged, so 9.1.0 has it.
* [#525](https://github.com/ikatson/rqbit/issues/525) (open) "Memory leak / FD exhaustion" —
  #667's body says its second part fixes that report. Not verified independently.
* The Android HTTPS panic (1.8) — #722 open, #692 open.

---

## 2. Corrections to the brief

Stated plainly, because the ADR may inherit them:

1. **`disable-upload` is not a compile-time removal of upload code.** It is an opt-in feature
   that *adds* a runtime switch; without the feature you cannot turn upload off at all. (1.2)
2. **`SessionOptions` has no `peer_connect_timeout`.** It is `PeerConnectionOptions::connect_timeout`,
   reached via `SessionOptions::connect.peer_opts`. (1.4)
3. **`librqbit` 9.1.0 does not need OpenSSL**, on any target. Its `default-tls` resolves to
   reqwest 0.13's `rustls`. OpenSSL is only in the `rqbit` binary crate. (1.8)
4. **The option is `only_files: Option<Vec<usize>>`, not `OnlyFiles`.** (1.5)
5. **The repo is `ikatson/rqbit`**, not `rqbit/rqbit`.
6. **`btlink` and `rust-torrent` do not exist on crates.io** (searched; both 404 on the crate
   endpoint and return nothing from search). Same for `torrent-parse`.
7. **`aws-lc-rs` is not an Android blocker** — upstream lists `aarch64-linux-android` as
   build+test ✓. The Android blocker is `rustls-platform-verifier` needing JNI init. (1.8)
8. `librqbit` 9.1.0 **is** current — that part of the ADR holds. (1.1)

---

## 3. Alternatives

### 3.1 `fx-torrent` — 0.10.5, 2026-11-26, Apache-2.0 — the only serious fallback

`https://crates.io/api/v1/crates/fx-torrent`; repo `github.com/yoep/fx-torrent` (8 stars, last
push 2026-11-26).

* **Full engine, embeddable:** `FxSession::builder()...build()`, `add_torrent_from_uri`,
  `add_torrent_from_metadata`, `Torrent::stream()` for sequential/streaming reads.
* **Feature coverage** (README): multi-file torrents, validating existing files, resuming,
  magnet, DHT, ut_metadata, PEX, LSD, `FileStream`; plus a `tracker-server` feature (axum).
  Default features: `["dht","extension-metadata","extension-pex","extension-donothave","lsd","tracker-server"]`.
* **No-upload:** `TorrentFlags` has `UploadMode` ("Indicates if uploading data is allowed") and
  `SeedMode`; `Torrent::is_upload_allowed()` is
  `options.contains(UploadMode) || options.contains(SeedMode)`, so *omitting* the flag
  disables uploading (`torrent.rs:7835-7842`). Runtime only, per torrent — there is no
  cargo feature and no compile-time removal.
* **Selective files:** `Torrent::prioritize_files(Vec<(FileIndex, FilePriority)>)`
  (`torrent.rs:6427`), plus `prioritize_pieces`/`prioritize_bytes`. `FilePriority` is not
  documented on docs.rs (the alias page is empty), so treat the exact semantics as unverified.
* **Resume:** the only persistence-ish API is `SessionCache` — and it caches **metadata only**
  (`fn find_metadata/store_metadata`, in-memory `HashMap`; `src/session_cache.rs`). I found no
  API that persists the have-bitfield to disk, so "resuming torrent files" almost certainly
  means **re-validating existing files on start** (a full re-hash of 1.5 GB). **[inferred from
  the absence of any persistence API in the public surface + the README wording.]**
* **Android:** nothing. README says "supports both Linux, MacOS, and Windows". No target matrix,
  no `aarch64-linux-android` mention, no Android issue that I found. It is pure Rust + tokio, so
  it *probably* compiles, but that is speculation.
* **Verdict:** keep as plan B. It loses on fastresume (a hard requirement) and on Android
  evidence. Revisit only if librqbit's TLS/Android path proves untenable.

### 3.2 `torrent` (mogeko/torrent-rs) — 0.1.10, 2026-07-20, MIT — reject

Full engine: "bencode, metainfo, peer wire protocol, tracker communication, DHT, magnet links,
piece management, and session orchestration", BEP 3/5/6/9/10/11/14/15/19/23/29/32/52
([docs.rs/torrent/0.1.10](https://docs.rs/torrent/0.1.10/torrent/)).

Rejected on two hard requirements:

* **No no-upload switch.** `SessionConfig` has 35 fields, of which the upload-related ones are
  only `max_uploads: u32` ("Maximum upload slots (unchoke limit, BEP 3). Default: 8") and
  `upload_rate_limit: Option<u64>` ([docs.rs](https://docs.rs/torrent/0.1.10/torrent/session/struct.SessionConfig.html)).
  The crate has an explicit `SeedBuilder`/`session.seed_from(..)`, i.e. seeding is a first-class
  feature with no off switch.
* **No documented selective-file API**, and no persistence/resume-state config at all in
  `SessionConfig`.
* 329 lifetime downloads, docs.rs renders almost nothing (`all.html` lists 3 items). Unproven.

### 3.3 `mtorrent` — 0.10.1, 2026-10-10, Apache-2.0 — reject (not a library)

README checklist is impressive (BEP 3/12/15/10/11/9/7/5, protocol encryption, uTP, UPnP,
"Selective download"), but `mtorrent/src/lib.rs` is:

```rust
pub mod app;
pub mod utils;
pub(crate) mod core;
```

The engine is `pub(crate)`. The public API is "the application", which is why `rdeps` are GUIs
(`rill`, `mtorrent-egui`). docs.rs for `0.10.1` exposes effectively no documented items. Not
embeddable.

### 3.4 `cratetorrent` — 0.1.0, 2020-12-22 — reject (dead)

`https://crates.io/api/v1/crates/cratetorrent`: single release 0.1.0 on 2020-12-22, MIT OR
Apache-2.0, 2 477 downloads. `api.github.com/repos/mandreyel/cratetorrent`: not archived, but
last push **2022-03-29**, 41 open issues, 494 stars. No fork published on crates.io (search
returns only the original). 5+ years without a release is disqualifying for a network-facing
protocol implementation, and it predates BEP-52/hybrid torrents.

### 3.5 `irontide` — 1.7.0, 2026-07-18 — reject (licence)

`GPL-3.0-or-later` (crates.io), repo on codeberg. A GPL library linked into PocketLibrary forces
the whole app to GPL-3.0. Also `default = ["crypto-aws-lc"]`, with `crypto-ring`/`crypto-openssl`
alternatives. Not evaluated further: licence is a hard stop.

### 3.6 `hightorrent` — 0.4.1, 2026-05-28 — reject (licence + not an engine)

`AGPL-3.0-only`. "High-level torrent library … supports Bittorrent v1, v2 and hybrid torrents" —
metainfo/tracker/magnet layer (features include `magnet_force_name`, `sea_orm` migrations), from
a seedbox vendor. AGPL is a hard stop for a shipped app, and it is not a peer-wire engine.

### 3.7 `urtorrent` — 0.14.3, 2026-10-11, Apache-2.0 — reject

"A BitTorrent library for Linux on io_uring". Android kernels frequently ship without usable
io_uring (and seccomp filters in the app sandbox can block the syscalls). Linux-only by design.

### 3.8 `magpie-bt-core` — 0.1.3, 2026-04-20 — reject (pre-alpha)

README: "**Status**: M0 in progress … Unix only (Linux + macOS) for the M0 timeframe". 363
downloads. Not a candidate this year.

### 3.9 `typebit` — 0.1.10, 2026-11-20 — reject

`license: "non-standard"` on crates.io (i.e. no SPDX identifier — unusable for a shipped app
without legal review), 207 downloads, no_std engine with std adapters; unverified capability set.

### 3.10 libtorrent FFI (`libtorrent-sys`, `libtorrent`, `lt-rs`) — reject

* `libtorrent-sys` 1.0.0 (2022-06-03, MIT), "cxx bindings to libtorrent"; `libtorrent` 0.1.1
  (2022-06-13) is its Rust API. Both dead since 2022.
* `lt-rs` 0.1.4 (2026-02-16, MIT), "Safe Libtorrent bindings for rust" — newer but 588 downloads.
* All of them need **libtorrent-rasterbar** (C++ with Boost) built for `aarch64-linux-android`
  plus the C++ STL for the NDK. That is a multi-day cross-compilation project with an ongoing
  maintenance tax, for an engine whose no-upload/selective-file semantics are excellent but
  whose embedding cost is the opposite of "in-process, pure Rust". libtorrent-rasterbar is also
  BSD-3-Clause (fine), but the build story alone disqualifies it for a phone app.

### 3.11 RPC clients — reject (all of them)

These are HTTP/JSON-RPC front-ends to a **separate daemon**, which the brief rules out
(no daemon, no sidecar) and which is unimplementable on Android anyway:

| Crate | Version | Date | Licence | Target daemon |
|---|---|---|---|---|
| `transmission-rpc` | 0.5.0 | 2025-02-12 | MIT | Transmission |
| `transmission_rs` | 0.8.13 | 2026-05-08 | MIT | Transmission |
| `transmission-client` | 0.1.6 | 2025-08-03 | MIT | Transmission |
| `qbit-rs` | 0.6.0 | 2026-07-19 | MIT | qBittorrent Web API |
| `qbittorrent-api` | 0.7.1 | 2026-10-20 | **AGPL-3.0-only** | qBittorrent |
| `deluge-rpc` | 0.8.0 | 2021-01-11 | GPL-3.0-only | Deluge (dead since 2021) |
| `aria2-rs` | 0.3.3 | 2025-06-15 | MIT/Apache-2.0 | aria2 JSON-RPC |

(`transmission-sys` 0.3.2 / `transmission` 0.3.1 are 2019 FFI wrappers to libtransmission — same
C-library problem as libtorrent, plus dead.)

### 3.12 Parsing/metadata only (not engines)

* `lava_torrent` 0.11.1 (2023-05-01, MIT OR Apache-2.0) — bencode + `.torrent` parse/encode.
* `bendy` 0.6.1 (2025-11-10, BSD-3-Clause) — bencode with enforced canonicalisation (1.0 M
  downloads; the healthy choice if we ever need bencode ourselves).
* `serde_bencode` 0.2.4 (2023-10-09, MIT).
* `torrent-parse` — **does not exist on crates.io**.
* Adjacent but not engines: `mainline` 8.0.1 (DHT only, MIT), `n0-mainline` 0.8.0 (DHT only),
  `torrust-tracker` 3.0.0 (a *tracker*), `aquatic_*` (tracker side), `imdl` 0.1.16 (CLI for
  creating/inspecting torrents).

`librqbit` re-exports its own parsing layer anyway (`librqbit::Magnet`, `torrent_metainfo`,
`librqbit-bencode`), so no extra crate is needed for `.torrent` inspection, including for the
`list_only` step.

---

## 4. What this means for PocketLibrary

**Decision: keep `librqbit` 9.1.0.** Nothing better exists for "pure-Rust, in-process,
permissive licence, selective files, resume". The work is in configuration and in one Android
integration, not in choosing a different crate.

### 4.1 `core/Cargo.toml`

```toml
[dependencies]
# In-process BitTorrent engine. Default features are ["default-tls", "http-api-client"];
# we want neither the HTTP API server nor a TLS stack we can't configure per platform.
librqbit = { version = "=9.1.0", default-features = false, features = [
    "disable-upload",   # unlocks SessionOptions::disable_upload (see 1.2)
] }

[features]
# Desktop and any target where we accept the rustls stack:
torrent-tls = ["librqbit/rust-tls"]
```

Rationale for each choice:

* `=9.1.0` — pin exactly. There are open PRs (#667, #722, #692) that change behaviour in this
  area; a silent 9.2.0 bump could change the peer-map or TLS story.
* `default-features = false` — drops `http-api` (axum server) and `http-api-client`. It does
  **not** drop `reqwest` (it is a non-optional dep) but leaves it without a TLS backend.
* `disable-upload` — mandatory. Without it the `disable_upload` field does not exist and the
  getter is `const fn -> false`.
* **TLS is the one open decision.** Two viable configurations:
  1. **With `rust-tls`** (recommended if https trackers matter): works on desktop; on Android the
     build is fine (aws-lc-rs supports + tests `aarch64-linux-android`) but any HTTPS request
     *panics* unless the app initialises `rustls-platform-verifier` — Gradle Maven repo + Kotlin
     component + `init_with_env(&mut env, context)` from `MainActivity`, called **before** the
     first `Session` HTTPS request. Note this cost is shared with the app's own reqwest usage if
     Tauri is built with `tauri/rustls-tls` (which also maps to `reqwest/rustls-no-provider`).
  2. **Without any TLS feature**: reqwest has no TLS, so `https://` tracker announces and
     `AddTorrent::from_url("https://…")` fail at runtime with an error (not a panic). Acceptable
     only if the app's own platform HTTP layer fetches `.torrent` bytes and passes
     `AddTorrent::TorrentFileBytes`, and if DHT + `udp://` trackers are enough for peer discovery.
     Cheapest to ship, silently loses https-only swarms.
  Do **not** assume "default-tls" means OpenSSL — in reqwest 0.13 it means rustls, same code path
  as `rust-tls`.

### 4.2 `SessionOptions`

```rust
let opts = SessionOptions {
    // No inbound listener at all: no TCP accept, no uTP, no UPnP. This is what makes
    // "must not seed" airtight, and it keeps us out of #667's incoming-peer path.
    listen: None,

    // Outbound only; TCP is enough. Tighten the connect timeout for mobile radio.
    connect: Some(ConnectionOptions {
        enable_tcp: true,
        proxy_url: None,
        peer_opts: Some(PeerConnectionOptions {
            connect_timeout: Some(Duration::from_secs(10)),
            ..Default::default()
        }),
    }),

    dht: Some(DhtSessionConfig {
        // MUST be explicit on Android: directories::ProjectDirs returns None there.
        persistence: Some(DhtPersistenceConfig {
            config_filename: Some(app_data.join("torrent/dht.json")),
            ..Default::default()
        }),
        ..Default::default()
    }),

    // Fastresume. Folder MUST be explicit on Android (default uses ProjectDirs).
    persistence: Some(SessionPersistenceConfig::Json {
        folder: Some(app_data.join("torrent/session")),
    }),
    fastresume: true,

    // The compile-time-gated runtime switch. Pair with listen: None.
    disable_upload: true,

    // No LAN multicast (needs a MulticastLock on Android anyway).
    disable_local_service_discovery: true,

    // Keep the radio and the battery in mind for a multi-hour 1.5 GB pull.
    ratelimits: LimitsConfig { upload_bps: None, download_bps: Some(NonZeroU32::new(1_500_000).unwrap()) },
    peer_limit: Some(50),
    client_name_and_version: Some(format!("PocketLibrary/{}", env!("CARGO_PKG_VERSION"))),
    ..Default::default()
};
let session = Session::new_with_opts(app_data.join("torrent/data"), opts).await?;
```

### 4.3 Adding a torrent, progress, cancel

```rust
// 1. Discover which files exist without downloading data.
let listed = session.add_torrent(
    AddTorrent::TorrentFileBytes(bytes),
    Some(AddTorrentOptions { list_only: true, ..Default::default() }),
).await?;                       // -> AddTorrentResponse::ListOnly(ListOnlyResponse { info, .. })

// 2. Pick audio indices by extension, then add for real.
let added = session.add_torrent(
    AddTorrent::TorrentFileBytes(bytes),
    Some(AddTorrentOptions {
        only_files: Some(audio_indices),
        overwrite: true,          // required to resume an existing partial download
        output_folder: Some(dir), // app-private
        ..Default::default()
    }),
).await?;

// 3. Progress: TorrentStats { state, file_progress: Vec<u64>, progress_bytes,
//    total_bytes, finished, error, .. } — per-file progress is already there.
let stats = added.into_handle().unwrap().stats();

// 4. Cancel/cleanup.
session.pause(&handle).await?;              // keep partial data (resume later)
session.delete(handle.id().into(), true).await?;  // forget + delete files
```

After a process kill, calling `Session::new_with_opts` again with the same `persistence` folder
re-adds every stored torrent with `only_files` and `overwrite: true` intact — that is the resume
path, no extra code.

### 4.4 Concrete risks to put in the ADR

1. **Android HTTPS panic** unless `rustls-platform-verifier` is initialised (or TLS is left off,
   or PR #722 is carried as a patch). Decide before writing the download code; the init must
   happen before the first `Session`.
2. **Unselected files are still created** in the output folder (`fs.rs::init` loops over all
   files). The sink must copy only selected indices. Easy to miss, silently doubles the copy.
3. **`overwrite: true` is mandatory** for resume; the default is `false` and produces
   "error creating a new file (because allow_overwrite = false)".
4. **`ProjectDirs` does not work on Android** — every persistence path must be explicit. This is
   the same class of bug as issue #518.
5. **Custom `StorageFactory` + persistence are incompatible** (json.rs bails). Don't design the
   storage around an fd-writing abstraction if fastresume is wanted.
6. **Peer-map growth** (#667, unmerged) on long downloads; mitigated by `listen: None`, worsened
   by low-bandwidth peers. Worth a memory ceiling check on a device during the first 1.5 GB run.
7. **No compile-time proof of "cannot upload".** The strongest available combination is
   `disable-upload` feature + `disable_upload: true` + `listen: None`. If the ADR says "impossible
   at compile time", it is overstating what the library offers.

---

## 5. What I could not verify

* **That it builds in *our* workspace.** No `cargo` was run (per instructions). Every build claim
  above is quoted from a PR/CI/doc, not reproduced.
* **On-device Android behaviour** — no emulator, no device. Notably: whether the
  `rustls-platform-verifier` panic fires at `Client::builder().build()` inside
  `Session::new_with_opts` or on the first HTTPS request (PR #722 says the latter; the code in
  `session.rs:713-732` builds the client eagerly, so the ordering matters and I could not
  settle it), and whether `nix`/`dontfrag`/`memmap2` behave at runtime on Android (compile-side
  evidence only).
* **Exact transitive dependency count and binary-size delta.** My ~199 figure is an
  approximation over latest versions; no crate states a size impact.
* **Whether `librqbit` composes `--no-default-features --features "disable-upload,rust-tls"`.**
  #722 checked `--no-default-features --features rust-tls`; the extra `disable-upload` is an
  empty feature and should compose, but that exact triple was not reported by anyone.
* **`fx-torrent`'s Android status and its resume mechanism.** No CI matrix, no Android mention,
  and the "no persisted bitfield" conclusion is inferred from the absence of a persistence API.
* **`mtorrent`'s and `typebit`'s actual protocol depth** — docs.rs renders no public API for the
  former; the latter has 207 downloads and an undeclared licence.
* **Whether `qbit-rs`/`transmission_rs` have any embedded mode** — assumed RPC-only from their
  descriptions; not opened.
* **`librqbit`'s behaviour when a torrent's only trackers are `https://` and no TLS is
  compiled in** — I inferred "request fails with an error" from reqwest's feature gating rather
  than reading reqwest's error path.
