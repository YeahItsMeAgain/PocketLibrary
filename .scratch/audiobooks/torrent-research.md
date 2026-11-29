# BitTorrent for audiobooks — engine, sources, and how it has to be embedded

Research note, 2026-11-29. Three parallel investigations (Rust crates, existing
AudiobookBay clients, mobile embedding) plus a spot-check of every load-bearing
claim against upstream source. Raw reports are in `/tmp/opencode/audiobooks-research/`
(`rust-torrent-crates.md`, `audiobookbay-clients.md`, `mobile-torrent-embedding.md`);
this file is the digest, with the corrections that matter before any code is written.

Extends `.scratch/audiobooks/sources-probe.md` §3 (which asked "is a client
feasible?") — that note was written from docs and page reads; this one reads the
crate's source, the shipping apps, and the projects that already scrape the site.
Nothing here was downloaded, no account created, no login attempted.

---

## 0. Verdict

**Keep `librqbit` — the ADR's conclusion survives, five of its reasons do not.**

`librqbit` 9.1.0 (2026-10-29, Apache-2.0, repo `ikatson/rqbit`) is still current and
still the only crate that is a full in-process engine, permissively licensed,
capable of selective file download, and able to resume after process death.
`fx-torrent` 0.10.5 (2026-11-26, Apache-2.0) is the only real fallback and has no
persisted resume state. Everything else is dead, unmaintained, a daemon RPC client,
or explicitly licensed against this use.

The shipping shape is **not** hypothetical: `ventic/ventic` (Tauri v2, Android TV,
★186, MIT) runs librqbit in-process behind a `dataSync` foreground service, and its
`src-tauri/Cargo.toml` is public. That is the closest analogue that exists.

The work is therefore: one dependency, a handful of `SessionOptions` values, one
Kotlin foreground service, and the staging→SAF copy — not a client implementation.

---

## 1. Corrections to ADR 0010 (fix these before writing code)

The ADR is `docs/adr/0010-torrent-acquisition.md`. Each item below was verified by
reading the source at tag `v9.1.0`, not a summary of it.

### 1.1 "`disable-upload` removes the upload path at compile time" — wrong

`crates/librqbit/Cargo.toml`:

```toml
disable-upload = []
```

It is an **empty feature**. What it does is unlock a runtime field:

```rust
// crates/librqbit/src/session.rs
#[cfg(feature = "disable-upload")]
pub disable_upload: bool,
```

Without the feature the field does not exist; with it, `disable_upload: true` does
genuinely refuse to serve pieces (no bitfield/HAVE advertisement, piece requests
`bail!`, no new peers once complete). But the guarantee is
**feature + runtime flag + `listen: None`**, not a compile-time removal. The ADR
must not claim "impossible at compile time" — that overstates the library.

`listen: None` matters as much as the flag: no inbound TCP/uTP listener, no UPnP
port forward. Outbound-only plus no piece serving is the tightest posture available.

### 1.2 "The default TLS feature pulls OpenSSL" — wrong, and the whole TLS story changes

`librqbit`'s features are:

```toml
default = ["default-tls", "http-api-client"]
default-tls = ["reqwest/default-tls", ...]
rust-tls    = ["reqwest/rustls", ...]
```

`reqwest` is pinned to `0.13` in the rqbit workspace, and reqwest 0.13.1 defines:

```toml
default-tls = ["rustls"]
rustls = ["__rustls-aws-lc-rs", "dep:rustls-platform-verifier", "__rustls"]
```

So **both** features resolve to rustls with `aws-lc-rs` **and**
`rustls-platform-verifier`. There is no OpenSSL anywhere in this path, so "use
`rust-tls` to avoid OpenSSL on Android" is not the reason to choose it. Which
feature you pick changes nothing about the provider; it changes which reqwest
feature set is enabled.

### 1.3 The real Android blocker is the platform verifier, and it panics

`ikatson/rqbit#722` (open, opened 2026-10-31, unmerged) states it in its own words:

> With the `rust-tls` feature reqwest 0.13 verifies certificates through
> `rustls-platform-verifier`. On Android that verifier panics
> (`Expect rustls-platform-verifier to be initialized`) unless the embedding app ran
> the JNI init and bundled the verifier's Kotlin component, which a library can't
> guarantee. Every `https://` tracker announce, `.torrent` URL fetch or blocklist
> download then panics inside the task polling it; for a magnet it is the
> `add_torrent` future itself, so metadata resolution dies together with DHT
> discovery.

Three ways out, in order of cost:

1. **Initialise the verifier from the app** — Gradle Maven repo + Kotlin component +
   `init_with_env(&mut env, context)` from `MainActivity`, before the first
   `Session` HTTPS request. Correct, but it is native code in the shell and a
   startup-order constraint.
2. **Carry PR #722 as a small local patch / vendor** — on Android it pins the trust
   store to `webpki-root-certs` and skips the platform verifier. The PR author
   verified `cargo check --target aarch64-linux-android` with NDK 28.
3. **Compile no TLS feature at all.** `https://` trackers and
   `AddTorrent::from_url("https://…")` then fail with an error instead of a panic;
   DHT and `udp://` trackers still find peers. Acceptable **only** because our own
   `.torrent` fetch already goes through the app's HTTP layer (`wreq`, rustls +
   webpki-roots), so bytes arrive via `AddTorrent::TorrentFileBytes` and the engine
   never needs HTTPS itself.

Option 3 is the cheapest first slice and it fails safe; note it silently loses
HTTPS-only swarms, which for audiobooks are the minority (ABB's trackers are
mostly `udp://`, and DHT works without them).

### 1.4 "Custom storage" and fastresume are mutually exclusive

`storage::StorageFactory` is a sync trait with positioned writes
(`pwrite_all`, `pwrite_all_vectored` — `pwritev`), which is why the "write pieces
straight into a SAF file descriptor" idea looks tempting. It does not compose with
resume: session persistence bails when the storage is not
`FilesystemStorageFactory`. So: **default filesystem storage into app-private
storage, then copy out.** That is also the option `sources-probe.md` §3.3 already
chose, now with a hard reason rather than a preference.

### 1.5 Smaller corrections

- `SessionOptions` has **no** `peer_connect_timeout`; it is
  `connect: Some(ConnectionOptions { peer_opts: Some(PeerConnectionOptions { connect_timeout, ... }), .. })`.
- The repo is `ikatson/rqbit`; `librqbit` is the library crate, `rqbit` the app.
- `btlink`, `rust-torrent` and `torrent-parse` do not exist on crates.io.

---

## 2. Engine choice, with the rejections

| Crate | Latest | Licence | Verdict |
|---|---|---|---|
| **librqbit** | 9.1.0, 2026-10-29 | Apache-2.0 | **pick** — in-process, DHT + BEP-9, `only_files`, fastresume, `disable-upload` |
| fx-torrent | 0.10.5, 2026-11-26 | Apache-2.0 | fallback only — no persisted resume bitfield |
| torrent (mogeko) | 0.1.10, 2026-07-20 | MIT | reject — no DHT/selective-file story |
| cratetorrent | 0.1.0, **2020-12-22** | MIT/Apache-2.0 | reject — dead, no BEP-9 |
| mtorrent / typebit / magpie-bt-core | 0.1–0.10, 2025–26 | mixed | reject — not engines / pre-alpha |
| irontide, hightorrent | 2026 | AGPL/other | reject — licence |
| libtorrent FFI (`libtorrent-sys`, `lt-rs`) | — | — | reject — C++ toolchain, Android build cost |
| `transmission-rpc`, `qbittorrent-api`, `qbit-rs` | — | permissive | reject — daemon RPC clients; nothing to talk to in-process |
| `lava_torrent`, `bendy`, `serde_bencode` | — | permissive | parse only — useful, not an engine |

`librqbit`'s transitive graph is large (~200 crates by the report's approximation;
the exact number needs `cargo tree` on this workspace). It requires a
**multi-thread** tokio runtime (`block_in_place` in `session.rs`), which
`tauri::async_runtime` already provides; on Android this is just threads.

---

## 3. Configuration that matters

`core/Cargo.toml`:

```toml
# Pin exactly: open PRs #667, #692 and #722 touch peer-map and TLS behaviour.
librqbit = { version = "=9.1.0", default-features = false, features = [
    "disable-upload",  # unlocks SessionOptions::disable_upload
] }

[features]
# Off for the first Android slice (see 1.3, option 3).
torrent-tls = ["librqbit/rust-tls"]
```

`SessionOptions`:

```rust
SessionOptions {
    listen: None,                          // no TCP/uTP accept, no UPnP
    connect: Some(ConnectionOptions {
        enable_tcp: true,
        peer_opts: Some(PeerConnectionOptions {
            connect_timeout: Some(Duration::from_secs(10)),   // mobile radio
            ..Default::default()
        }),
        ..Default::default()
    }),
    dht: Some(DhtSessionConfig {
        // Android: directories::ProjectDirs is None, so every path must be explicit.
        persistence: Some(DhtPersistenceConfig {
            config_filename: Some(data_dir.join("torrent/dht.json")),
            ..Default::default()
        }),
        ..Default::default()
    }),
    persistence: Some(SessionPersistenceConfig::Json {
        folder: Some(data_dir.join("torrent/session")),
    }),
    fastresume: true,
    disable_upload: true,
    disable_local_service_discovery: true, // needs a MulticastLock on Android anyway
    ratelimits: LimitsConfig { download_bps: Some(1_500_000), ..Default::default() },
    peer_limit: Some(50),
    client_name_and_version: Some(format!("PocketLibrary/{}", env!("CARGO_PKG_VERSION"))),
    ..Default::default()
}
```

Adding the torrent itself:

```rust
// 1. File list and sizes without transferring data.
let listed = session.add_torrent(
    AddTorrent::TorrentFileBytes(bytes),
    Some(AddTorrentOptions { list_only: true, ..Default::default() }),
).await?;                                  // AddTorrentResponse::ListOnly { info, .. }

// 2. Audio indices by extension.
session.add_torrent(AddTorrent::TorrentFileBytes(bytes), Some(AddTorrentOptions {
    only_files: Some(audio_indices),
    overwrite: true,          // MANDATORY to resume; default false errors out
    output_folder: Some(staging),
    ..Default::default()
})).await?;

// 3. Progress: TorrentStats { progress_bytes, total_bytes, finished, file_progress, .. }
// 4. Cancel: session.pause(&handle).await?  (keeps data)  /  session.delete(id, true)
```

Three traps, all verified in the source:

1. **Unselected files are still created.** `storage/filesystem/fs.rs::init` loops
   over *all* `metadata.file_infos` and creates them. The landing sink must copy
   only the selected indices, or it will copy gigabytes of empty files.
2. **`overwrite: true` is required for resume.** Without it the engine fails with
   "error creating a new file (because allow_overwrite = false)".
3. **Never let a persistence path default.** `directories::ProjectDirs` returns
   `None` on Android (same class of bug as rqbit issue #518).

---

## 4. AudiobookBay: what already exists, and the patterns to copy

### 4.1 The indexer landscape

- **Prowlarr no longer has it.** The indexer was a native C# class, deleted
  2023-05-08 (`4990e53d`, "Fixed: AudioBookBay removed"). The `Indexers` repo has
  no `audiobookbay.yml` (585 definitions checked).
- **Jackett still ships it**, as `src/Jackett.Common/Indexers/Definitions/AudioBookBay.cs`
  (last touched 2025-06-04, `149814f8`). It is the reference implementation:
  `requestDelay = 6.1`, `?s=<lowercased>&tt=1`, rows `div.post:has(div.postTitle)`,
  base64 `re-ab` card re-inflation, and `Download()` reads
  `td:contains("Info Hash:") ~ td` then synthesises a magnet.
- Two maintained community YAMLs exist as substitutes:
  `jpdexter101-lang/abb-torznab` (MIT, 2026-10-19) and
  `rusty4444/abb-reveal` (MIT, 2026-11-12).
- **Nobody uses a hash cache.** Eight independent projects (Jackett aside:
  `JamesRy96/audiobookbay-automated` ★273, `calibrain/shelfmark`,
  `JeremiahM37/librarr` in Go, `prajwalch/TorrentSearch` in Kotlin,
  `kernelzeroday/audiobookbay-cli` in Rust, two browser extensions,
  `JaegerMaster/audiobookbay-search`) all build the magnet locally from the hash and
  trackers printed on the post page. The cache route belongs to generic
  magnet→`.torrent` tools (Flexget, `magnet-to-torrent`, BtResourceGrabber).

### 4.2 Measured behaviour (2026-11-29, no login)

| Request | Result |
|---|---|
| `GET /?s=project+hail+mary` | `200`, title `Project Hail Mary Audiobook`, 9 posts |
| `GET /?s=Project+Hail+Mary` | `200`, **final URL `/`**, front-page title — capitalised query silently dropped |
| detail page `/abss/<slug>/` | `Info Hash:` row with lowercase 40-hex, 10 `Tracker:` rows, **no `magnet:`** |
| `GET /downld0?downfs=…` as guest | `200 text/html`, **88 bytes**: meta refresh to `member/login.php` |
| `GET /feed/`, `/?s=<q>&feed=rss2` | `200`, RSS with title/link/description — **no hash, no magnet** |

Mirrors, with the scheme that actually works: `https://audiobookbay.lu` (the only
one with valid TLS), `http://audiobookbay.is`, `.fi`, `.se`, `.li`, `.ws`,
`http://theaudiobookbay.se` (broken cert), `http://audiobookbay.nl` (redirects to
`.lu`).

Other operational facts, all from project code or the probe: search must be
**lowercased** and punctuation-folded; detect a dropped search by `<title>`
(`Unabridged Audiobooks Free Online`) rather than by final URL; pace ~1 s minimum
per mirror, globally (Jackett uses 6.1 s); a real Chrome UA is required (404 for
non-browser agents); `500`s are normal under load and must not read as "no
results"; datacenter/VPN IPs are blocked, mobile carrier IPs are not.

### 4.3 Rules for the parser we would write

- Rows: `div.post` that contains a `div.postTitle h2 a` child (`scraper` has no
  `:has`, so select `div.post` and filter).
- Title/link: `div.postTitle h2 a`; detail link is usually `/abss/<slug>/`.
- Body: `div.postContent` flattened to text with whitespace collapsed, then
  `Format:`, `Bitrate:`, `File Size:`, `Posted:` regexes — values are wrapped in
  styled `<span>`s.
- Base64 cards: decode `div.post.re-ab` text to markup containing `postTitle` with a
  real HTML parser (the decoded payload nests `<div>`s).
- Hash: strip **all** whitespace, accept 40 or 64 hex (v1/v2), uppercase before
  building the magnet; prefer `td[1]` over `td:last-child` (the download row has a
  hidden third cell).
- Magnet: `magnet:?xt=urn:btih:<UPPER>&dn=<percent-encoded title>&tr=…`, page
  trackers first then a small maintained fallback list. Every project does this;
  a synthesised magnet means metadata must come from the swarm (BEP-9), which is
  peer contact but not upload.
- Seeders/leechers: the site publishes none. Report unknown, never `0`.

### 4.4 The `.torrent` cache, if we keep it

The existing probe proved `itorrents.net/torrent/<HASH>.torrent` served 13/13
hashes; from a second host `itorrents.net` also answered while **`itorrents.org`
returned a Cloudflare 403** to a datacenter IP. So treat the cache as a
best-effort speed-up, not a dependency:

- try `.torrent` first (file list and sizes known before starting), fall back to
  a locally built magnet;
- verify `Content-Type` is `application/x-bittorrent` or `application/octet-stream`
  before parsing (established practice in `lwhiteley/magnet-to-torrent`);
- keep the fallback chain in one place (`btcache.me`, sharded
  `bt.box.n0808.com/<first2>/<last2>/<hash>.torrent`, `reflektor.karmorra.info`);
- never generate a magnet for a hash we did not read from a page — ADR 0010
  already fixes this rule, and it stays.

---

## 5. Architecture: four ways, one that meets the requirements

| | (a) in-process librqbit | (b) intent hand-off | (c) aria2 sidecar | (d) desktop sync |
|---|---|---|---|---|
| Ships | engine + a `dataSync` FGS | ~30 lines | `libaria2.so` in `jniLibs` + RPC | nothing |
| Meets "unattended, private, no upload, then SAF" | **yes** | **no** — upload is the user's client's choice, the file lands in *their* client, and we never learn it finished | mostly (`--seed-time=0` is real and documented) | no |
| Risk | Android TLS, lifecycle, 2 ABIs | none technical, all product | exec-from-APK + GPLv2 binary in the APK | n/a |
| Precedent | `ventic/ventic` | LibreTorrent/BiglyBT publish filters; nothing consumes them | `shiwushuifeng/Rayload` | — |

**Intent hand-off cannot be the architecture.** Beyond the product problems, on
API 30+ `queryIntentActivities` returns empty unless the app declares `<queries>`,
so even "is a client installed?" needs a manifest change. Keep it as an explicit
"Open in torrent client" button at most.

**`libtorrent4j` is the wrong escape hatch for the "no upload" requirement:**
`setUploadRateLimit(0)` means *unlimited* in libtorrent's own docs, and DHT has a
separate 8 kB/s upload budget (`dht_upload_rate_limit`, default 8000) that a rate
limit does not touch. librqbit's `disable-upload` is an actual code path, not a
throttle.

---

## 6. Android embedding facts

- **Foreground service**: `android:foregroundServiceType="dataSync"`,
  `FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_DATA_SYNC` (+ `POST_NOTIFICATIONS`,
  `WAKE_LOCK`), `startForeground(..., FOREGROUND_SERVICE_TYPE_DATA_SYNC)`.
- **The Android 15 six-hour `dataSync` cap is not binding for us.** 1 GB is ~8.5 min
  at 2 MiB/s, ~1.4 h at 200 KiB/s. Still implement `Service.onTimeout()` → stop, as
  Ventic does, because a stuck torrent can idle for hours.
- **Doze vs the service**: Doze suspends network and ignores wake locks, with no
  written FGS exemption. Ventic keeps a `PARTIAL_WAKE_LOCK` and re-takes it on a
  timer, and ships on Android TV — but this is the thing only a device run settles.
- **Ventic's known Tauri bug**: swiping the task away while a service holds the
  process gives a blank webview on relaunch (tauri-apps/tauri#15671, open).
- **18–24 KB page-size / 16 KB alignment**: `aws-lc-rs` and `nix` both claim Android
  support; the compile side is expected to be fine, runtime unproven here.
- **The SAF copy**: `SafDownloadSink::write_file(name, bytes)` takes the whole file in
  memory. A 900 MB M4B needs a streaming variant before this feature can land on
  Android, with the temp-name → rename pattern the sink already uses.
- **Copy speed must be measured**: a 1 GB write through the FUSE layer to internal
  storage and to an exFAT SD card is minutes, must show its own progress, and must
  not run on the JavaBridge thread.

---

## 7. Where this fits the branch as it stands

The seam already exists on `feat/audiobooks` — one report claimed otherwise because
it read `master` (`eb223fc`), where `core/src/download/` is only `filename.rs` and
`mod.rs`. On this branch:

- `core/src/download/torrent.rs` holds `TorrentPlan`, `TorrentProgress`,
  `TorrentTransfer` (`progress`/`cancel`/`finished_files`), `TorrentEngine::start`,
  `TorrentOptions` (upload not constructible) and `NoTorrentEngine`.
- `core/src/download/mod.rs` has `DownloadManager::with_torrent_engine` and routes
  `torrent:` keys to `fetch_torrent_and_land`.
- `core` is Tauri-free by rule (`CONTRIBUTING.md`, enforced by
  `scripts/check-structure.mjs`). **librqbit is not a Tauri dependency**, so the
  engine belongs in `core` behind that trait — which keeps it testable on the host
  and keeps the one-way arrow intact. `src-tauri` supplies only paths and the FGS.

So the remaining work is an implementation of `TorrentEngine` using librqbit,
`SessionOptions` as in §3, a streaming SAF sink, and the Kotlin service.

---

## 8. What decides the rest (device tests, not more reading)

1. **Does HTTPS panic in an APK?** Fetch one `.torrent` over HTTPS from the app and
   resolve one magnet whose only trackers are `https://`. If
   `Expect rustls-platform-verifier to be initialized` appears, take 1.3 option 1 or
   2.
2. **Does a 1 GB download survive 45 minutes of screen-off Doze?** Force
   `dumpsys deviceidle force-idle`, sample `dumpsys batterystats` and the engine's
   `download_speed`; repeat on a device with an SD card.
3. **How long is the SAF copy for 1 GB**, internal vs exFAT, and does it hold the
   webview?

---

## 9. Sources

Primary, all read on 2026-11-29:

- `librqbit` 9.1.0 — `crates/librqbit/Cargo.toml`, `src/session.rs`,
  `src/storage/mod.rs`, `src/storage/filesystem/fs.rs` (tag `v9.1.0` of
  `github.com/ikatson/rqbit`).
- `reqwest` 0.13.1 `Cargo.toml` (feature graph: `default-tls → rustls →
  aws-lc-rs + rustls-platform-verifier`).
- `github.com/ikatson/rqbit/pull/722` — Android HTTPS panic and its fix.
- `github.com/Jackett/Jackett` — `Indexers/Definitions/AudioBookBay.cs`, commit
  `149814f8`; `Prowlarr/Prowlarr` commit `4990e53d` (removal).
- `github.com/ventic/ventic` — `src-tauri/Cargo.toml` (librqbit in-process),
  `gen/android/.../Downloads.kt`, `docs/android-unkillable-process.md`.
- `github.com/shiwushuifeng/Rayload` — aria2 child-process precedent.
- `developer.android.com/about/versions/15/behavior-changes-15` — `dataSync` cap and
  `Service.onTimeout()`.
- `github.com/aldenml/libtorrent4j` — `setUploadRateLimit` semantics, ABIs.
- `audiobookbay.lu` — the live probes in §4.2 (search, detail page, guest
  `/downld0`, RSS).
- `github.com/lwhiteley/magnet-to-torrent`, `Flexget/Flexget`
  (`torrent_cache.py`), `iccfish/BtResourceGrabber` — cache chains and their
  `Content-Type`/Referer requirements.
