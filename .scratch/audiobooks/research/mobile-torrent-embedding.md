# Embedding a BitTorrent download in a Tauri v2 Android audiobook app

Research note for PocketLibrary. Scope: Android (aarch64) + Linux, ~1 GB audiobook,
screen off, app-private storage, no uploading, then copy into a user-chosen SAF tree.

Evidence markers: **[read]** = I fetched the file/page and the claim is in the text or
code shown. **[inference]** = my conclusion from what was read, not stated by the source.
**[unverified]** = no primary source found.

As of 2026-11-29. Current Android API levels in play: 34 (14), 35 (15), 36 (16),
37 (17) — Ventic's own logs show a Pixel 8 Pro on Android 17 build `CP2A.260805.005`
**[read]** (https://github.com/ventic/ventic/blob/main/docs/android-unkillable-process.md).
PocketLibrary targets `compileSdk = 36`, `targetSdk = 36`, `minSdk = 24` **[read]**
(`src-tauri/gen/android/app/build.gradle.kts`), so every Android 15/16 behaviour
change below applies to it today, and Android 17's apply if the target moves to 37.

---

## 1. Decision table: the four architectures

| | (a) In-process Rust engine (librqbit) | (b) Delegate to an installed client via intent | (c) Sidecar daemon (aria2) | (d) Download on desktop, sync |
|---|---|---|---|---|
| **What ships** | `librqbit` in the Tauri Rust process + one Kotlin FGS | ~30 lines of Rust/Kotlin, zero engine | `aria2c` as `libaria2.so` in `jniLibs`, spawned as a child, driven over JSON-RPC on 127.0.0.1 | nothing in the app |
| **Effort** | High: engine wiring, no-upload semantics, FGS, lifecycle, SAF copy, 2 ABIs | Very low | Medium: binary build for `aarch64-linux-android`, exec + `PDEATHSIG`, RPC client, process lifecycle | Low, but a different product |
| **Risk** | TLS on Android (rustls verifier), tokio multi-thread runtime, FGS-vs-activity lifecycle bugs, 16 KB pages | None technically; the risk is product — you cannot guarantee any of the requirements | Exec-from-APK (needs `jniLibs` + `useLegacyPackaging`), an extra ~10 MB binary, process death, GPLv2 binary in your APK | n/a |
| **UX** | One tap, background, progress notification. What users expect. | User leaves the app, may never come back; the file lands in *their* client's folder, not your library; you cannot know when it finished | One tap, works, but the app now ships a second-party daemon and must marshal it | Bad on the phone |
| **Upload posture** | `librqbit`'s `disable-upload` feature genuinely refuses piece requests (see §3) | **Unknown and uncontrollable** — the user's client seeds | `--seed-time=0` is documented and effective (§7c) | Good (desktop configurable) |
| **Comparable apps** | Ventic (Tauri v2, Android TV, librqbit in-process) **[read]** | BiglyBT and LibreTorrent *publish* the filters but no comparable app *consumes* them | Rayload (Tauri v2, Android, aria2 child process) **[read]** | — |

Verdict up front: **(a) is the only architecture that satisfies all four stated
requirements** (unattended, app-private, no upload, then SAF), and it is not
hypothetical — Ventic ships exactly this shape on Android TV with the same engine
family. **(c) is a credible fallback** with a real shipping precedent in the same
framework. **(b) cannot meet the requirements** and should exist only as a
zero-cost "open in my torrent client" escape hatch. See §8.

---

## 2. Android's own BitTorrent libraries

### libtorrent4j

| | |
|---|---|
| Repo | https://github.com/aldenml/libtorrent4j **[read]** |
| Latest release | `v2.1.0-39`, published 2026-02-07 **[read]** (GitHub releases API) |
| Previous | `v2.1.0-38` 2025-09-14, `-37` 2025-08-11, `-35` 2024-11-18 **[read]** — roughly 2–6 releases/year |
| Licence | MIT, "Copyright (c) 2018-2025 Alden Torres" **[read]** (`LICENSE.md`) |
| Underlying | libtorrent `master` branch, SWIG Java bindings **[read]** (README: "This library tracks libtorrent `master`") |
| Android ABIs | armeabi-v7a, arm64-v8a, x86, x86_64, published as separate artifacts `libtorrent4j-android-<arch>` **[read]** |
| Android CI | Yes — an `Android` workflow badge in the README **[read]** |

Note the naming history, which matters if you search for docs: the old name
"jlibtorrent" still resolves to https://github.com/frostwire/frostwire-jlibtorrent,
described as "A swig Java interface for libtorrent by the makers of FrostWire" and
**not** marked archived **[read]** — but the releases you would depend on come from
`aldenml/libtorrent4j`. `frostwire/jlibtorrent`, `aldenml/jlibtorrent` and
`aldenml/torrent4j` all return 404 **[read]**, so those names point at nothing
maintained. Its homepage `libtorrent4j.org` is still advertised in the repo metadata
**[read]**.

**Feature support** (README table) **[read]**: magnet links (BEP-9), DHT (BEP-5),
PEX (BEP-11), LSD (BEP-14), uTP (BEP-29), BitTorrent v2 (BEP-52), private torrents
(BEP-27), "Torrent content selection and prioritizing", sequential download,
fast resume. That is everything an audiobook client needs, including picking one
folder out of a multi-file torrent.

**No-upload configuration — the trap.** `SettingsPack.uploadRateLimit(int)` is
documented in its own javadoc as:

> "Sets the session-global limits of upload rate limit, in bytes per second.
> **A value of 0 means unlimited.**"
> — `SettingsPack.java` lines 175–186 **[read]**
> (https://github.com/aldenml/libtorrent4j/blob/master/src/main/java/org/libtorrent4j/SettingsPack.java)

Upstream libtorrent says the same: "`upload_rate_limit` … A value of 0 means
unlimited." **[read]** (https://www.libtorrent.org/reference-Settings.html).
So a naive `setUploadRateLimit(0)` in the belief that it means "zero" produces
**unlimited upload**. This is the single most likely way to get this wrong.

What actually exists in the bindings:

- `SettingsPack.uploadRateLimit(1)` — the practical floor; there is no way to
  express "0 bytes/s" because 0 is taken. **[read]** for the API; **[inference]**
  that 1 B/s is the minimum meaningful value.
- `SettingsPack.seedingOutgoingConnections(false)` — stops *finished* torrents from
  making outgoing connections **[read]** (lines 496–509). Does nothing for an
  in-progress download.
- `TorrentHandle.setUploadLimit(int)` — per-torrent, same 0-means-unlimited
  convention **[read]** (lines 814–821).
- **DHT is a separate upload budget.** `dht_upload_rate_limit` defaults to **8000**
  bytes/s and is *not* covered by `upload_rate_limit` **[read]**
  (libtorrent reference-Settings: "the number of bytes per second (on average) the
  DHT is allowed to send"). A no-upload posture therefore also needs
  `dht_upload_rate_limit` lowered and/or DHT disabled — but disabling DHT means
  magnets with no trackers may never resolve **[inference]**.
- There is no `disable_upload` switch and no "download only" flag. **[read]** — the
  typed setters on `SettingsPack` cover only the two rate limits (plus
  `seedingOutgoingConnections`); everything else must go through the generic
  `setInteger(int name, int value)` / `setBoolean(int name, boolean value)`
  **[read]** (`SettingsPack.java`, e.g. lines 155–190 and the generic setters near the
  class head). That escape hatch means `unchoke_slots_limit = 0` *is* reachable —
  `SettingsPack.setInteger(settings_pack.int_types.unchoke_slots_limit.swigValue(), 0)`
  — but it is untyped, unchecked, and silently does nothing if the enum member is
  renamed upstream. **[inference]**

The consequence, and it is a real one: a client that never unchokes anyone is a
leech. Peers using tit-for-tat will choke it back, and private trackers ban it.
**[inference]** — libtorrent documents `unchoke_slots_limit` ("the max number of
unchoked peers … Setting this limit to -1 means unlimited") but says nothing about
being punished for 0; the behaviour follows from how BitTorrent choking works.
Expect slower downloads, not failure, on public swarms.

**Android 14/15 problems.** Nothing Android-specific lives in the library itself —
it is a `.so` with JNI bindings, so it does not touch Java networking and cannot
raise `NetworkOnMainThreadException` (that exception is raised by Android's own
Java network stack; the engine's sockets are native). **[inference]** The real
friction sits in the host app:

- **Foreground service type.** LibreTorrent, which is libtorrent4j-based, had to
  change its service: `android:foregroundServiceType="dataSync|specialUse"` plus
  `FOREGROUND_SERVICE_SPECIAL_USE` and a `PROPERTY_SPECIAL_USE_FGS_SUBTYPE`
  justification, and at runtime:

  ```java
  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
  } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
  } else {
      startForeground(ID, notification);
  }
  ```
  **[read]** — `TorrentService.java` lines 432–440 and `AndroidManifest.xml`
  (https://github.com/proninyaroslav/libretorrent/blob/master/app/src/main/java/org/proninyaroslav/libretorrent/service/TorrentService.java).
  Their manifest declares `FOREGROUND_SERVICE_DATA_SYNC` with
  `android:maxSdkVersion='33'` **[read]** — i.e. on 34+ they only ever start with
  `specialUse`, which has no time cap (§5). That is the deliberate escape from the
  Android 15 six-hour limit.
- **Scoped storage.** LibreTorrent still requests `MANAGE_EXTERNAL_STORAGE` and
  `requestLegacyExternalStorage="true"` **[read]**. It needs that because it writes
  finished torrents to arbitrary user folders as raw paths. PocketLibrary writes via
  SAF, so this does not apply — a private-directory engine is unaffected by scoped
  storage entirely. **[inference]**
- **16 KB page size.** Any NDK-built `.so` shipped to Android 15+ should be 16 KB
  aligned; Google is moving to make this a blanket requirement for new submissions
  and Tauri documents the fix (`-Wl,-z,max-page-size=16384`, or NDK 28+ which does it
  automatically) **[read]** (https://v2.tauri.app/develop/plugins/develop-mobile/).
  For libtorrent4j this is a property of the prebuilt jars — an artifact you do not
  control. **[inference]** It does not apply to a Rust engine, which you build
  yourself.

### libtorrent (C++) for Android directly

Upstream: https://github.com/arvidn/libtorrent, latest `v2.1.3` released
2026-11-23, BSD-3-Clause **[read]** (releases API + `COPYING`). It is actively
developed (last push 2026-11-29). There is no official Android artifact; the
maintained Android packaging *is* libtorrent4j (its README documents a Docker-based
cross-build in `swig/android-build`, `build-arm.sh`) **[read]**. For a Rust app,
calling libtorrent directly means writing and maintaining your own C++ shim plus a
`cc`-driven cross-build — strictly more work than libtorrent4j and no better result.
**[inference]**

---

## 3. Rust torrent engines on Android

### librqbit / rqbit

| | |
|---|---|
| Repo | https://github.com/ikatson/rqbit — 2027 stars, actively pushed (2026-11-03) **[read]** |
| Crate | `librqbit` **9.1.0** (crates.io, 2026-10-29); 9.0.0 was 2026-08-15 **[read]** |
| Licence | Apache-2.0 per Termux packaging **[read]**; GitHub reports NOASSERTION **[read]** |
| `disable-upload` feature present in | 9.1.0, 9.0.1 and 8.1.1 tags **[read]** — it is not a `main`-only addition |

**Does it work on Android?** Yes, with two caveats, both verified:

1. The maintainer says so, in a thread about exactly this: *"Just disable DHT
   persistence or give it a writable folder. **I ran rqbit on Android fully with no
   major issues.** Didn't try on iOS"* — ikatson, 2025-12-09 **[read]**
   (https://github.com/ikatson/rqbit/issues/518).
2. Termux packages it for `aarch64-linux-android`, currently `9.1.0` **[read]**
   (https://github.com/termux/termux-packages/blob/master/packages/rqbit/build.sh).
   But look at what the recipe has to do — it `sed`s `rustls-platform-verifier`
   to *rename Android out of the way*:

   ```
   -e 's|"android"|"disabling_this_because_it_is_for_building_an_apk"|g'
   -e 's|ANDROID|DISABLING_THIS_BECAUSE_IT_IS_FOR_BUILDING_AN_APK|g'
   ```
   **[read]**, same file. And it declares `TERMUX_PKG_DEPENDS="openssl"` — the
   default TLS path needs OpenSSL.

**The TLS problem is the real Android problem**, and it is open upstream right now:

> PR #722 (open, 2026-10-31): "With the `rust-tls` feature reqwest 0.13 verifies
> certificates through `rustls-platform-verifier`. **On Android that verifier panics
> (`Expect rustls-platform-verifier to be initialized`) unless the embedding app ran
> the JNI init and bundled the verifier's Kotlin component**, which a library can't
> guarantee. Every `https://` tracker announce, `.torrent` URL fetch or blocklist
> download then panics inside the task polling it; for a magnet it is the
> `add_torrent` future itself, so metadata resolution dies together with DHT
> discovery." **[read]**
> https://github.com/ikatson/rqbit/pull/722

And the default feature set makes it worse: `default = ["default-tls", …]`, where
`default-tls = ["reqwest/default-tls", …]` **[read]**
(https://github.com/ikatson/rqbit/blob/main/crates/librqbit/Cargo.toml). On Android
`reqwest/default-tls` means `native-tls` → OpenSSL, which does not cross-compile to
`aarch64-linux-android` without a sysroot. Ventic states this explicitly in its own
`Cargo.toml`:

> "rustls, not the default native-tls: **openssl-sys can't cross-compile to
> aarch64-linux-android without a sysroot**, and it comes in twice — via reqwest and
> via the crypto-hash SHA-1 backend. `rust-tls` swaps both out." **[read]**
> https://github.com/ventic/ventic/blob/main/src-tauri/Cargo.toml

So the working configuration on Android is `default-features = false, features =
["rust-tls", …]` plus either letting Tauri/tokio initialise
`rustls-platform-verifier`, or pinning `webpki-root-certs` (what PR #722 proposes).
**[inference]**

**Does it require a multi-thread tokio runtime? Yes — hard requirement.**

- `crates/librqbit/Cargo.toml` pulls `tokio` with `features = ["macros",
  "rt-multi-thread", "fs", "io-util"]` **[read]**.
- `session.rs` calls `.block_in_place(|| minfo.storage_factory.create_and_init(...))`
  at line 1392 **[read]**
  (https://github.com/ikatson/rqbit/blob/main/crates/librqbit/src/session.rs).
  tokio's own docs: *"Note that this function **cannot be used within a
  current_thread runtime** because in this case there are no other worker threads to
  hand off tasks to"* **[read]**
  (https://docs.rs/tokio/latest/tokio/task/fn.block_in_place.html). So librqbit
  needs a multi-thread runtime, not merely prefers one. (Same page: calling it
  *outside* a runtime is fine — it just runs the closure.)
- `SessionOptions.runtime_worker_threads` exists specifically to "limit blocking
  work to that number [of] blocking threads … to avoid starving the runtime"
  (lines 459–461) **[read]**.

**Is that a problem on Android?** No. It is just threads, and Tauri v2's
`async_runtime` is a multi-thread tokio runtime; Ventic simply declares
`tokio = { version = "1", features = ["rt-multi-thread"] }` and runs the engine
"on this app's own tokio runtime, *inside this process*" **[read]**
(https://github.com/ventic/ventic/blob/main/src-tauri/gen/android/app/src/main/java/com/ventic/app/Downloads.kt).
The cost is memory: each worker thread reserves stack, and one torrent does not need
many — `runtime_worker_threads` and `concurrent_init_limit` are the knobs.
**[inference]**

**No-upload: librqbit does this better than libtorrent.** It has a real
`disable-upload` cargo feature (non-default, `disable-upload = []` **[read]**), and
unlike libtorrent's rate-limit knobs it is actually enforced in the peer state
machine:

- `torrent_state/live/mod.rs:1482` — `if disable_upload() { bail!("upload disabled,
  but peer requested a piece") }` **[read]**
- `:1224` — `should_send_bitfield()` returns `false`, so peers are never told what
  we have **[read]**
- `:1232` — `should_transmit_have()` returns `false` **[read]**
- `:615` — peers are ignored entirely once the torrent is finished **[read]**
- `torrent_state/mod.rs:126` — `disable_upload()` is `const false` when the feature
  is off **[read]**

(https://github.com/ikatson/rqbit/blob/main/crates/librqbit/src/torrent_state/live/mod.rs — line
numbers as of `main` on 2026-11-29; the same enforcement is present in the `v9.1.0` tag)

Two honest caveats. First, `Session::new_with_opts` only emits
`warn!("uploading disabled")` (session.rs:585–588) — the *real* enforcement is the
peer-state code above, so the feature works but the log line is all you get at
startup **[read]**. Second, suppressing bitfield/have is visible to peers and
anti-leech tooling; the code comment at `:1232` shows the maintainer is aware
("anti-leech tools (e.g. PeerBanHelper's ProgressCheatBlocker) take [a client that
omits HAVEs] as a cheating client and ban") **[read]**. Expect the same
consequences as libtorrent's unchoke trick, but with a genuinely zero byte/s floor.

Also useful: `LimitsConfig { upload_bps: Option<NonZeroU32> }` **[read]**
(`crates/librqbit/src/limits.rs`) — the type system makes "0 = unlimited" impossible
here, unlike libtorrent's int. And `ManagedTorrentOptions.only_files` /
`only_files_regex` give selective download **[read]** (session.rs:256–259).

### Other Rust torrent crates with Android CI

None found. There is no Rust torrent crate with an Android CI job that I could
locate; the evidence trail for Rust-on-Android BitTorrent is rqbit's Termux package,
the maintainer's statement, and Ventic. **[unverified]** for the general claim, and
**[read]** for each of those three data points.

### Tauri v2 apps that embed a torrent client (GitHub search results)

| Repo | Engine | Android? | Notes |
|---|---|---|---|
| `ventic/ventic` ★186, MIT | **librqbit 9.0.0-rc.0 in-process**, vendored + patched | Yes, Android TV | Closest analogue. See §5. **[read]** |
| `shiwushuifeng/Rayload` ★15, GPL-3.0 | **aria2 (a fork, "Aria2 Next") as a child process** | Yes, arm64-v8a | See §6/§7c. **[read]** |
| `torrentplayer/torrentplayer` ★985, Apache-2.0 | own `torrentplayer-torrent` crate | Desktop only ("TorrentPlayer desktop app shell") **[read]** | |
| `risenxxx/frame-player` ★82 | torrent streaming, Tauri 2 + libmpv | Windows/macOS **[read]** | |
| `ArshPunisher/fuselane`, `Hactor00/Flux` | torrent support | unclear from metadata **[unverified]** | |

Two out of two Android+Tauri+BitTorrent apps I could inspect use an *engine they do
not own* — librqbit or aria2 — and neither wrote one.

---

## 4. How real Android torrent apps are built, and what intents they publish

| App | Engine | Source available | FGS approach |
|---|---|---|---|
| **LibreTorrent** | libtorrent4j **[read]** (F-Droid: "Based on libtorrent4j") | Yes, GPLv3+ **[read]** | `dataSync|specialUse`; `specialUse` at runtime on 34+ **[read]** |
| **BiglyBT** | Azureus core (Java, in-process) — "based on the Azureus open source project" **[read]** | Yes, GPL-2.0 **[read]** | main manifest declares no foreground service *type*; one `<service … android:stopWithTask="false"/>` **[read]** |
| **Flud** | **[unverified]** — closed source, no primary source for the engine | No | — |
| **tTorrent** | **[unverified]** — closed source | No | — |

I could not find a primary source (repo, licence file, or vendor docs) stating which
engine Flud or tTorrent use. Their Play listings are marketing copy. Treat any claim
about them as folklore until someone reads the `.so` names in an APK.

### Intent filters — exactly what is published

**LibreTorrent** (`app/src/main/AndroidManifest.xml`) **[read]**:

```xml
<intent-filter>
    <action android:name="android.intent.action.VIEW" />
    <category android:name="android.intent.category.DEFAULT" />
    <category android:name="android.intent.category.BROWSABLE" />
    <data android:scheme="magnet" />
</intent-filter>
```

plus a `VIEW` filter on `http|https|file|content` with
`mimeType="application/x-bittorrent"`, and a `SEND` filter for
`text/plain`/`application/x-bittorrent` and for `pathPattern=".*\\.torrent"`.

**BiglyBT** (`BiglySoftware/BiglyBT-Android`, `app/src/main/AndroidManifest.xml`)
**[read]**:

```xml
<intent-filter android:label="BiglyBT Magnet URI Opener">
    <action android:name="android.intent.action.VIEW" />
    <category android:name="android.intent.category.BROWSABLE" />
    <category android:name="android.intent.category.DEFAULT" />
    <data android:scheme="magnet" />
</intent-filter>
```

BiglyBT also enumerates `pathPattern` variants for `.torrent` URLs from one dot up to
**fourteen** dots, with the comment *"^ matches http up to
This.path.has.four.teen.dots.instead.of.spaces.which.is.sadly.very.common.torrent"*
**[read]**. That is the clearest available evidence that `pathPattern` matching for
`.torrent` URLs is a misery, and that the sane path for a *file* is a MIME type or an
explicit `content://` URI, not a URL pattern.

### What PocketLibrary would have to send

```kotlin
// magnet
val intent = Intent(Intent.ACTION_VIEW, Uri.parse(magnetUri))
    .addCategory(Intent.CATEGORY_BROWSABLE)     // matches both apps above
startActivity(intent)

// a local .torrent already in app-private storage
val uri = FileProvider.getUriForFile(ctx, "$packageName.provider", torrentFile)
val intent = Intent(Intent.ACTION_VIEW, uri)
    .setType("application/x-bittorrent")
    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)  // required, the other app has no access
startActivity(intent)
```

`FLAG_GRANT_READ_URI_PERMISSION`: "If set, the recipient of this Intent will be
granted permission to perform read operations on the URI in the Intent's data"
**[read]** (https://developer.android.com/reference/android/content/Intent).

**If no client is installed**, `startActivity` throws
`ActivityNotFoundException`, documented as "thrown when a call to Context.startActivity
or one of its variants fails because an Activity can not be found to execute the given
Intent" **[read]**
(https://developer.android.com/reference/android/content/ActivityNotFoundException).
So the check must be explicit:

```kotlin
val handlers = pm.queryIntentActivities(intent, PackageManager.MATCH_DEFAULT_ONLY)
if (handlers.isEmpty()) { /* show: no torrent app installed */ }
```

**And on API 30+ that query returns an empty list unless you declare a `<queries>`
element.** "When an app targets Android 11 (API level 30) or higher and queries for
information about the other apps that are installed on a device, the system filters
this information by default … Limited app visibility affects the results returned by
methods that give information about other apps, such as `queryIntentActivities()`"
**[read]** (https://developer.android.com/training/package-visibility). Concretely:

```xml
<queries>
    <intent>
        <action android:name="android.intent.action.VIEW" />
        <data android:scheme="magnet" />
    </intent>
</queries>
```

Without that, "no client installed" is what you will always report, on every device.
**[inference]** from the documented filtering behaviour.

### Why (b) does not meet the requirements anyway

Even with a perfect intent, none of these hold: the user may pick any client with any
settings; you cannot force "no upload"; you cannot force app-private storage (most
clients write to their own folder); you cannot observe completion, so the "copy into
the SAF library when finished" step has nothing to trigger it. LibreTorrent's own
manifest proves the model: it takes ownership of the download and keeps the file.
**[inference]**

---

## 5. Background limits (2026)

### The foreground service type

`dataSync` — manifest `android:foregroundServiceType="dataSync"`, permission
`FOREGROUND_SERVICE_DATA_SYNC`, runtime constant
`FOREGROUND_SERVICE_TYPE_DATA_SYNC`, "Runtime prerequisites: None". Description:
"Data transfer operations, such as … Data upload or download … Transfer data between
a device and the cloud over a network". **[read]**
(https://developer.android.com/develop/background-work/services/fgs/service-types)

**Android 14 (API 34)** made declaring a type mandatory: "If an app that targets
Android 14 doesn't define types for a given service in the manifest, then the system
will raise `MissingForegroundServiceTypeException` upon calling `startForeground()`
… If you call `startForeground()` without declaring the appropriate foreground
service type permission, the system throws a `SecurityException`." **[read]**
(https://developer.android.com/about/versions/14/changes/fgs-types-required)

### The Android 15 six-hour cap

> "Android 15 introduces a new timeout behavior to `dataSync` for apps targeting
> Android 15 (API level 35) or higher … The system permits an app's `dataSync`
> services to run for a total of **6 hours in a 24-hour period**, after which the
> system calls the running service's `Service.onTimeout(int, int)` method … the
> service has **a few seconds** to call `Service.stopSelf()` … If the service does
> not call `Service.stopSelf()`, the system throws an internal exception …
> `android.app.RemoteServiceException: "A foreground service of type dataSync did not
> stop within its timeout"` … If your app's `dataSync` foreground services have run
> for 6 hours in the last 24, you cannot start another `dataSync` foreground service
> unless the user has brought your app to the foreground … the system throws
> `ForegroundServiceStartNotAllowedException`."
> **[read]** — https://developer.android.com/about/versions/15/behavior-changes-15

Because PocketLibrary targets 36, this is live today. Two responses, both used in
practice:

- **Accept the cap** — Ventic's `Downloads.kt`: *"Android 15 and up cap a `dataSync`
  service at six hours a day and call this when the budget is gone; not standing down
  here is a crash. Six hours covers any download this app starts … Only a genuinely
  multi-day download needs more, and the type that has no cap (`specialUse`) has to
  be justified to Play instead."* with `override fun onTimeout(startId: Int, fgsType:
  Int) { idle() }` **[read]**
- **Use `specialUse` instead** — LibreTorrent's choice, with a Play-review
  justification string in the manifest **[read]**. `specialUse` is documented as
  "Covers any valid foreground service use cases that aren't covered by the other
  foreground service types … These values and corresponding use cases are **reviewed
  when you submit your app in the Google Play Console**" **[read]**
  (service-types page).

**Sizing the problem honestly.** A 1 GB audiobook at 2 MiB/s is ~8.5 minutes; at
200 KiB/s it is ~1.4 hours; at 50 KiB/s (a badly-seeded swarm) it is ~5.8 hours.
**[inference]** So the 6-hour cap is *not* the binding constraint for one audiobook —
it only bites with a queue, retries across days, or a hopeless swarm. `dataSync` +
`onTimeout` is sufficient. Claiming `specialUse` for a 1 GB audiobook would be
defensible but is a Play-review cost you do not need yet.

**On API levels.** `Service.onTimeout(int startId, int fgsType)` — "Callback called when
a particular foreground service type has timed out" — sits beside the older
`onTimeout(int)` for `shortService` **[read]**
(https://developer.android.com/reference/android/app/Service). PocketLibrary's
`minSdk = 24` compiles it fine (it is an ordinary method override that the framework
simply never calls below 35) **[inference]**; the guard you actually need is that the
code inside it must not assume any API-35 facility.

### Doze and App Standby

> "In Doze mode, the system … prevents apps from accessing the network and defers
> their jobs, syncs, and standard alarms … Doze restrictions: **Suspends network
> access.** Ignores wake locks. Defers standard `AlarmManager` alarms … Doesn't let
> `JobScheduler` run. WorkManager uses JobScheduler internally, so WorkManager tasks
> don't run."
> **[read]** — https://developer.android.com/training/monitoring-device-state/doze-standby

There is **no explicit statement** on that page that a running foreground service is
exempt from Doze's network suspension. What the page *does* say, under App Standby,
is that an app is not idle when "The app has a process currently in the foreground,
either as an activity **or foreground service**" **[read]**. So the documented
mechanism is: FGS ⇒ not idle ⇒ App Standby does not apply; the practical Doze
behaviour (that device-idle Doze still suspends network irrespective of FGS) is
**[inference]** and is exactly what needs a device test (§8).

What practitioners add on top, because an FGS is not a wake lock:

- A `PARTIAL_WAKE_LOCK`. LibreTorrent: `pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,
  TAG)` acquired when the service starts **[read]** (`TorrentService.java:250–264`).
- Ventic's comment is the clearest statement of the whole problem: *"A foreground
  service is not a wake lock — with the screen off the CPU still suspends, and the
  download with it. Re-taken every tick, with a timeout, so a poller that dies cannot
  leave it held."* **[read]**
- No `WifiLock` in either service (`TorrentService.java`, `Downloads.kt`) **[read]** —
  worth noting, since Wi-Fi power save can cost throughput on some devices, and a
  `WIFI_MODE_FULL_HIGH_PERF` lock is the usual answer if a device test shows stalls.
  **[inference]**

### Why WorkManager and DownloadManager cannot do a torrent

**DownloadManager** is "a system service that handles long-running **HTTP**
downloads" **[read]** (https://developer.android.com/reference/android/app/DownloadManager).
It takes a URI and a destination, performs the transfer with its own HTTP stack, and
retries across connectivity changes and reboots. It has no concept of pieces, peers,
trackers, or random-access writes into a preallocated file; the BitTorrent protocol
is not HTTP. There is no hook to feed it a `.torrent` and no API to read partial
progress per piece. It is not a candidate at any effort level. **[inference]** from
the documented surface.

**WorkManager** is a scheduler over JobScheduler. It can hold a process alive via
`setForegroundAsync()`/`setForeground()` — "Under the hood, WorkManager manages and
runs a foreground service on your behalf" — but that foreground service needs the
same `dataSync` type and permission, so you inherit every constraint above and gain
a scheduling layer you do not want. And the newer constraint is explicit: "**Starting
with Android 16, long running workers (which use foreground services) can exhaust
your app's job quota.**" **[read]**
(https://developer.android.com/develop/background-work/background-tasks/persistent/how-to/long-running)

More fundamentally, neither can host a torrent engine: what you need is a *process
that stays alive with sockets open for an arbitrary wall-clock duration*, not a
*deferrable unit of work that the OS may schedule at its convenience*. JobScheduler's
contract is the latter — it can defer start, stop on constraints, and count against
quota. **[inference]**

### Android 17 (API 37) — two things that touch this app

- **Background audio hardening:** "Beginning with Android 17, the audio framework
  enforces restrictions on background audio interactions … If one of these apps
  interacts with audio while it is in the background, **it must have a foreground
  service running** … The foreground service must have while-in-use (WIU)
  capabilities." **[read]**
  (https://developer.android.com/about/versions/17/behavior-changes-17)
  A `dataSync` service does **not** have WIU capabilities. So an audiobook *player*
  targeting 37 needs a `mediaPlayback` FGS (or a service declaring both types) — a
  separate concern from downloading, but it lands in the same manifest and the same
  service class if you are not careful. **[inference]**
- No `dataSync` changes in 16 or 17 that I could find **[read]** — I grepped both
  behaviour-change pages.

### Executing a bundled binary (relevant to architecture c)

> "**Removed execute permission for app home directory.** Execution of files from the
> writable app home directory is a W^X violation … Untrusted apps that target Android
> 10 cannot invoke `execve()` directly on files within the app's home directory."
> **[read]** — https://developer.android.com/about/versions/10/behavior-changes-10

This is what kills the naive sidecar: unpack `aria2c` into `filesDir` and `exec` it,
and it fails on API 29+. The workaround is real and shipping: put the binary in
`jniLibs/arm64-v8a/` renamed to `lib*.so`, so it lands in the read-only
`nativeLibraryDir` inside the APK (§7c).

---

## 6. Tauri v2 specifics

### The plugin pattern, as documented

A Tauri Android plugin is "a Kotlin class that extends `app.tauri.plugin.Plugin` and is
annotated with `app.tauri.annotation.TauriPlugin`. Each method annotated with
`app.tauri.annotation.Command` can be called by Rust or JavaScript." **[read]**
(https://v2.tauri.app/develop/plugins/develop-mobile/)

Two-way traffic has two shapes, and both matter here:

- **Kotlin → Rust** is plain JNI, and the docs are explicit about the background case:
  *"While Tauri doesn't directly provide a mechanism to call Rust from your plugin
  code, using JNI on Android and FFI on iOS allows plugins to call shared code, **even
  when the application WebView is suspended**."* The recipe is
  `System.loadLibrary("app_lib")` in the Kotlin class, `external fun …`, and a
  `#[no_mangle] pub extern "system" fn Java_<package>_<Class>_<method>` on the Rust
  side **[read]** (same page).
- **Kotlin → JS** is `trigger("event", payload)` plus `addPluginListener(...)`, and it
  is gated by the capability system (**[read]**, same page). The same page's
  `onNewIntent` example is literally the magnet-link case:
  `if (intent.action == Intent.ACTION_VIEW) { … trigger("newIntent", event) }` **[read]**.

So the FGS→Rust→UI path that PocketLibrary needs — service keeps the process, engine
reports progress, UI updates when the user comes back — is a documented pattern, not
a hack. **[inference]**

### Real example plugins and apps

| Thing | What it is | Status |
|---|---|---|
| `mattyg/tauri-plugin-holochain-foreground-service` | "Tauri plugin to run Holochain conductor as a foreground service on Android" | ★0, last push 2024-08-20 **[read]** — a reference, not a dependency |
| `NeoHuncho/tauri-plugin-android-battery-optimization` | "request unrestricted background usage on Android" | ★2, MIT, 2026-01-20 **[read]** |
| `ventic/ventic` → `DownloadService` | `dataSync` FGS + `onTimeout` + wake lock, in the app's own `gen/android` tree | ★186, shipping **[read]** |
| `shiwushuifeng/Rayload` → `EngineForegroundService` | `dataSync` FGS holding an aria2 daemon up, in `gen/android`, injected by a Gradle/manifest patch script | ★15, shipping **[read]** |

Note *where* the service lives in both shipping apps: **not in a Tauri plugin crate**,
but as a Kotlin file under `src-tauri/gen/android/app/src/main/java/<pkg>/`, with the
`<uses-permission>` and `<service>` entries added to the app manifest by a script
(Rayload's `scripts/configure-android.mjs` does exactly this, and also injects the
`magnet` intent filter) **[read]**. A plugin AAR *can* contribute manifest entries
through manifest merging, so a plugin is possible; both teams chose app-local code,
presumably because the notification text, the permissions and the service type are
app-level policy. **[inference]** For PocketLibrary, the in-app file next to
`UpdatesPlugin.kt` is the lower-risk choice — it is also the precedent the repo
already has.

### Does Rust keep running when the app is backgrounded or killed?

- **Backgrounded, with a foreground service holding the process: yes.** Tauri issue
  #15671 (open, 2026-07-07, reproduced on Android 14 and 15 with tauri 2.11.5)
  describes exactly this scenario — "a foreground service keeps the app process alive
  and the user swipes the app away from recents" — and states: *"**The Rust side keeps
  running fine the whole time.**"* **[read]**
  (https://github.com/tauri-apps/tauri/issues/15671)
- **Backgrounded without one: no.** Same issue: *"Without countermeasures the process
  does not even survive: destroying the last activity closes the webview window and
  Tauri's default exit-on-last-window-close makes tao's Android `EventLoop::run` call
  `std::process::exit(0)`, **killing the FGS with it**. An app can prevent that with
  `RunEvent::ExitRequested` + `api.prevent_exit()`"* **[read]**. So `prevent_exit` is
  mandatory for architecture (a), and it is two lines:
  ```rust
  .run(|_app, event| {
      if let tauri::RunEvent::ExitRequested { api, .. } = &event { api.prevent_exit(); }
  })
  ```
- **And then a known Tauri bug bites:** swiping the task away with a service holding
  the process, then relaunching, gives a **blank webview** — "no webview is created, JS
  never executes … A second relaunch does not recover, only killing the process does",
  with a root-cause writeup about `WindowId`/`ActivityId` mismatch **[read]**
  (#15671, still open). The predecessor (#11609, closed) was a leaked `MainActivity`
  and `__TAURI_INVOKE_KEY__` mismatch **[read]**
  (https://github.com/tauri-apps/tauri/issues/11609).
  This does not break the download — Rust keeps going — but it is a **user-visible
  failure mode you must test for**, not discover in a bug report. Mitigation: the
  service owns the truth and the UI rehydrates from it on resume, so a blank first
  paint recovers on the next launch. **[inference]**
- **Killed (low memory, force-stop, reboot): gone.** No exemption. The engine must
  treat process death as normal: `.torrent`/magnet + resume data on disk, resume on
  next start. **[inference]** None of the four architectures avoids this.

### Writing to a SAF tree today

`tauri-plugin-android-fs` (aiueo13) is the maintained answer, and PocketLibrary
already uses it: `tauri-plugin-android-fs = "=30.2.0"` **[read]**
(`src-tauri/Cargo.toml`), while upstream is at **31.0.1** **[read]**
(`Cargo.toml` in the repo) — a one-major-version drift worth knowing about before
adding features.

What it gives you **[read]** (https://github.com/aiueo13/tauri-plugin-android-fs):
`AndroidFs` (metadata/read/write), `Picker` (file/dir pickers + persisted grants),
`Opener`, `PublicStorage`, `MediaStore`, `PrivateStorage`, `AppStorage`, and
`CustomFileProvider`. It is Android-only by declaration
(`android = { level = "full" }`, everything else `none`). Files are addressed by
`FsUri { uri, document_top_tree_uri }`, i.e. real SAF document URIs.

The relevant primitives, from the Kotlin side
(`android/src/main/java/DocumentFileController.kt`) **[read]**:
`getMetadata`, `readDir`, `createNewFile`, `createDirAll`, `deleteFile`,
`rename(uri, newName)` — implemented with `DocumentsContract` and `ContentResolver`,
not with `java.io.File`.

**Is temp → copy → rename the established pattern?** Partly. What is established:

- PocketLibrary already does exactly that for ebooks: `write_file` creates
  `.pocketlibrary-<stamp>.part`, writes, then `fs.rename(&temp, name)`, deleting the
  temp on any failure **[read]** (`src-tauri/src/saf.rs:220–258`). So the pattern is
  already the repo's convention, not a new idea.
- `rename` on SAF is `DocumentsContract.renameDocument`, which the plugin wraps
  **[read]** — it is the closest thing a `DocumentsProvider` offers to an atomic
  publish, and it is provider-defined, not POSIX `rename(2)`. **[inference]**

What is *not* established, and needs the device test: whether streaming 1 GB into a
`content://` FD is fast enough and whether the provider tolerates a long-lived
`openOutputStream`. The reason to download to a private path and copy once at the end
is not atomicity — it is that torrent piece writes are **random-access** and only a
real file descriptor from a real filesystem guarantees a seekable FD. **[inference]**
Cloud/virtual `DocumentsProvider`s (Google Drive, MTP) do not. A user picking such a
folder must get a clear failure, not a corrupt file.

---

## 7. Alternative architectures, with costs

### (a) In-process Rust engine

Evidence is Ventic, and its comments are worth quoting because they are the same
conversation PocketLibrary is about to have:

> "The engine is librqbit on this app's own tokio runtime, **inside this process** —
> so 'the user opened another app' and 'the download stopped' are one event: Android
> caches a process with nothing visible in it and then freezes it, and a frozen
> process has no threads left to talk to peers with. There is no setting or flag for
> that; **a foreground service is the documented exemption**, and a foreground
> service is by definition one with a notification."
> **[read]** — Downloads.kt

Costs, concretely: one new crate dependency with `default-features = false`, a
multi-thread tokio runtime, TLS that works on Android, a `disable-upload` build
feature, and ~250 lines of Kotlin service (Ventic's `Downloads.kt` is 9.6 KB and does
notification, polling, wake lock, `onTimeout`). Plus the SAF copy step you already
have.

The engine's own no-upload feature is the reason to prefer librqbit over libtorrent
here: it is *enforced*, not approximated (§3).

### (b) Delegate to an installed client

Covered in §4. Effort ~30 lines; fails four of four requirements. Keep it as a
button, not an architecture.

### (c) Sidecar daemon

**Is it possible without root?** Yes — and there is a shipping Tauri v2 Android app
doing it. Rayload:

1. Ships `binaries/aria2-next-aarch64-linux-android` into
   `app/src/main/jniLibs/arm64-v8a/`, renamed `libaria2.so`, via
   `tasks.register<Copy>("prepareAria2Engine")` hooked to `preBuild`, **and** sets
   `packaging { jniLibs { useLegacyPackaging = true } }` **[read]**
   (https://github.com/shiwushuifeng/Rayload/blob/main/scripts/configure-android.mjs).
   `useLegacyPackaging` is what makes the `.so` a real file on disk rather than
   something mapped out of the APK — without it there is nothing to `exec`.
   **[inference]**
2. `spawn_child` with `command.pre_exec(...)` calling
   `libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM)`, plus a "the parent may have
   died between fork and prctl" re-check **[read]**
   (`src-tauri/aria2-service/src/lib.rs:390–396`) — so the daemon dies with the app.
   That is the single most important correctness detail in this architecture.
3. Drives it over aria2's JSON-RPC on `127.0.0.1`, waiting for the port with a 15 s
   `READY_TIMEOUT` **[read]**, and refuses to start if the port is in use.
4. Keeps it alive with a `dataSync` foreground service (`EngineForegroundService.kt`)
   whose only job is the notification **[read]**.

aria2 can genuinely do "no upload": `--seed-time=0` — "Specifying `--seed-time=0`
disables seeding after download completed" **[read]**
(https://aria2.github.io/manual/en/html/aria2c.html). It also has
`--bt-stop-timeout=<SEC>` ("Stop BitTorrent download if download speed is 0 in
consecutive SEC seconds") and full magnet/DHT support.

Honest costs of (c):

- **Licence.** aria2 is GPLv2 **[read]** (`aria2/aria2` `COPYING`); PocketLibrary is
  MIT **[read]** (`LICENSE`). Shipping a GPLv2 binary as a child process in an MIT
  app is the usual "separate process, separate work" argument — defensible under
  GPLv2's aggregation wording, but it is a licensing decision, not a technical one,
  and it is the reason (c) needs a conversation rather than a sprint. **[inference]**
  Rayload is itself GPL-3.0 **[read]**, which sidesteps the question entirely.
- **A second runtime to manage**: readiness, RPC auth (aria2 needs a `--rpc-secret`),
  restart-on-crash, and a localhost port that any other app on the device can also
  reach unless the secret is good. **[inference]**
- **APK size**: an aria2 binary plus its OpenSSL/GMP deps is ~5–10 MB per ABI.
  **[inference]** For an app that already ships a WebView-based UI this is not
  decisive, but it is not nothing.
- **It is a black box** in your crash reports, and it does not share the Rust
  `TorrentEngine` trait's error model.
- `transmission-daemon` and `qbittorrent-nox` are worse fits: qBittorrent-nox links
  Qt Core/Network (tens of MB of shared libs to cross-build), and both are designed
  around a config directory and a long-lived user, not an app sandbox. Neither has a
  documented Android build. **[inference]**, **[unverified]** for "no documented
  Android build".

### (d) Download on a desktop, sync

Outside the app; the only architecture with zero mobile risk and the only one that
cannot work for a user who has no desktop. Not evaluated further.

---

## 8. What this means for PocketLibrary

### First, a correction to the brief

There is no `TorrentEngine` seam in this tree, and no `core/src/download/torrent.rs`:

```
$ ls core/src/download
filename.rs  mod.rs
$ grep -rn "TorrentEngine\|torrent" --include=*.rs core/src src src-tauri/src
(no matches)
```

at `eb223fc` ("docs: point the README at 0.1.30", 2026-11-29) **[read]**. What exists
is `DownloadSink` (`core/src/download/mod.rs:59`) with an SAF implementation in
`src-tauri/src/saf.rs`, which already does the temp-file → `rename` dance for small
ebooks (`write_file`, lines 220–258) **[read]**. So the seam has to be introduced,
and the good news is that `DownloadSink` is already the right axis: an engine should
write bytes and hand them to a sink, and the sink already knows how to make a file
appear atomically.

### Smallest viable step

**One vertical slice, one torrent, one device: librqbit in-process behind a
`TorrentEngine` trait, downloading into an app-private directory, with a `dataSync`
foreground service, then the existing SAF copy.**

Concretely, in dependency order:

1. **Define the seam** in `core/src/download/`: a `TorrentEngine` trait with
   `add(magnet_or_file, dest_dir) -> Handle`, `progress(Handle)`, `cancel(Handle)`,
   and an error type that distinguishes "metadata not yet resolved" from "failed".
   No engine code, no new dependency — this is testable against a fake, which is the
   pattern `DownloadSink` already uses ("implemented by SAF on Android and by an
   in-memory fake", `mod.rs:7`) **[read]**.
2. **Wire librqbit in `src-tauri/`** (not in `core/`, which stays headless per
   `AGENTS.md`), with `librqbit = { version = "9", default-features = false,
   features = ["rust-tls", "disable-upload"] }`. `disable-upload` is the
   requirement, and it is a real implementation (§3). Run it on
   `tauri::async_runtime` (already multi-thread) and set `runtime_worker_threads` to
   2–4.
3. **Copy Ventic's `Downloads.kt` shape** into the shell as a second Kotlin class
   beside `UpdatesPlugin.kt`: `dataSync` type,
   `FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_DATA_SYNC` + `POST_NOTIFICATIONS` +
   `WAKE_LOCK`, `startForeground(..., FOREGROUND_SERVICE_TYPE_DATA_SYNC)` on Q+,
   `onTimeout` → stop, and a `PARTIAL_WAKE_LOCK` re-taken on a timer. It is ~200
   lines and there is a working reference.
4. **Copy into SAF at the end**, not during. Download into
   `context.getExternalFilesDir(null)` or `filesDir` (real filesystem: seekable,
   preallocatable, and the engine can write pieces out of order), then stream each
   finished file into the picked tree using the existing temp → `rename` path. Writing
   torrent pieces directly into a SAF `content://` FD is the wrong move: piece writes
   are random-access and a `DocumentsProvider` gives you no guarantee of a seekable
   FD. **[inference]** Note the existing `write_file` buffers the whole file in a
   `&[u8]` — a 1 GB file needs a streaming variant.
5. **Keep the intent fallback** as a separate, explicit button ("Open in torrent
   client"), behind the `<queries>` declaration, with the
   `queryIntentActivities`-empty branch. It costs ~30 lines and is the only thing
   that works if the engine is ever removed.

Deliberately *not* in the slice: `specialUse`, `mediaPlayback`, multiple torrents,
sequential/streaming download, resume across process death.

### The two biggest unknowns that need a device test

**Unknown 1 — does a 1 GB download actually survive 30–60 minutes of screen-off Doze
in a Tauri process, and at what throughput?**
Everything above is documented behaviour plus other people's code; none of it proves
the socket survives on a *specific* phone with *this* app's process. Concretely:
start a real magnet, turn the screen off, and for 45 minutes sample
`adb shell dumpsys batterystats` / `dumpsys deviceidle` and the engine's own
`download_speed`, forcing Doze with `adb shell dumpsys deviceidle force-idle`. The
Doze documentation says network is suspended and wake locks are ignored, and offers
no FGS exemption in writing **[read]**; the FGS-as-exemption belief is inference.
Ventic's own notes show how much of this is device- and even filesystem-specific —
their "app freezes after a while" bug turned out to be `setLength(4 GiB)` on an exFAT
SD card, invisible on internal f2fs **[read]**. Budget two devices, one with an SD
card.

**Unknown 2 — TLS on Android from inside a Tauri APK.**
`librqbit`'s `rust-tls` path panics on Android unless `rustls-platform-verifier` is
initialised, and the fix is an open PR **[read]** (§3). Tauri does its own TLS via
`wry`/`wreq` and may or may not initialise that verifier for *your* process.
The test is concrete and cheap: from the app, resolve one magnet whose only trackers
are `https://` and fetch one `.torrent` over HTTPS, and see whether it panics
(`Expect rustls-platform-verifier to be initialized`) or works. The fallback is PR
#722's approach — pin `webpki-root-certs` on Android and skip the platform verifier
entirely — which is a two-line feature gate, not a redesign.

A third thing worth measuring while you are there, because it decides the shape of
step 4: **how fast is a 1 GB write into the SAF tree?** On internal storage via the
FUSE layer, and on an exFAT SD card. If it is minutes, the copy needs its own
progress UI and must not run on the JavaBridge thread (every `@JavascriptInterface`
call is synchronous and blocks the renderer — Ventic's `docs/android-unkillable-process.md`
documents exactly that failure) **[read]**.

### One-line summary

Nothing here requires writing a torrent engine, and the cheapest architecture that
actually satisfies "unattended, app-private, never uploads, then SAF" is librqbit
in-process with its `disable-upload` feature behind a `dataSync` foreground service —
a shape that already ships, in Tauri v2, on Android, in a 186-star app with the code
in public.
