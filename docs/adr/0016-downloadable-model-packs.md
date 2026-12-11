# Spine and alignment models ship as downloadable packs

The 0.3.0 release APK was 148.3 MB, roughly three quarters of it the two
ONNX model bundles (spine art generation and narration alignment) plus a
duplicated copy of the ONNX Runtime library, and a fresh install's footprint
was 232 MB before any model cache was counted. Every user paid for those
bytes on every install and upgrade, whether or not they ever generate a
spine or pair a narration. Neither bundle ships in the APK any more. Each
is a downloadable **pack**: a content-addressed, hash-pinned archive hosted
by this project on GitHub Releases, fetched once on first use, verified,
and cached in app-private storage where it survives APK upgrades. Removing
the duplicate runtime asset and shipping `libc++_shared.so` stripped took
the APK to 132.6 MB; the align pack took it to 71.7 MB and the spine pack
to a 35.3 MB base. The pack wire sizes are 60,952,420 bytes for align
(about 61 MB) and 36,161,135 bytes for spine (about 36 MB), against
41,229,063 installed bytes for the spine bundle and a 95 MB decompressed
align model. Bundle ids (`spine-v1`,
`align-wav2vec2-base960h-int8-en-v1`) and pinned bytes did not change in
this move: a pack decompresses to exactly the models the APK used to carry.
Ticket 11 (2026-12-11) later moved the dictionary out of the APK the same
way — a third, raw-SQLite pack of 26,046,464 bytes (~26 MB), byte-identical
to the DB the APK used to bundle — and moved all pack hosting to one
stable release tag (below). The full first-launch total is now 123,160,019
bytes (~123.2 MB). How to build, pin and publish packs is in
[`docs/asset-packs.md`](../asset-packs.md).

**Hosting is self-hosted, immutable, and content-addressed — never a
third-party upstream URL.** On 2026-11-30 the upstream publisher of the
align model republished it and every install's pinned hash stopped
matching; that Hugging Face incident is what forced the bundle to be
vendored into the APK. A pack therefore lives only as a project release
asset, named `<bundle-id>-<sha256[:16]>.zst` (the dictionary pack is the
raw DB: `.sqlite`, no zstd frame). **Amendment (ticket 11, 2026-12-11):**
packs attach to one stable release tag, **`assets-v1`**, not to the app
release tag that introduces their pins — the content-addressed name
already carries the pin, so one stable tag serves every build with
unchanged pins, and a pin change simply adds a new file under a new name
(old files stay forever for older builds). `assets-v1` must **never**
become GitHub's Latest release: the app release owns Latest so
`/releases/latest/download/latest.json` resolves, and release tooling
patches `make_latest=false` on `assets-v1` after creating it and again
after uploads (creating it once displaced the app release as Latest and
broke the updater endpoint — see `docs/asset-packs.md`). Release
tooling never clobbers one: an existing asset under the same name and size
is left untouched, the same name at a different size is a hard refusal,
and pack uploads never pass `--clobber`. URLs are derived in code from the
bundle id plus the compiled-in packed SHA-256, and the hashes stay
compiled into the app (ADR 0005), so there is no manifest to move the
goalposts and no upstream republish can silently change what an install
accepts. A signed packs manifest remains optional later work, not a
requirement now.

**Packs install in app-private storage and survive upgrades.** An
installed bundles live under the app-data directory beside the library
database — `<app data>/spine/models/<bundle-id>/`,
`<app data>/align/models/<bundle-id>/` or
`<app data>/dictionary/<bundle-id>/`, with a `verified.json` — never in
the cache directory, which the OS purges. When the bundle id is unchanged
across an APK upgrade, the existing verified install passes with zero
network; that is the point of fetched-once storage. Uninstall or clearing
app storage wipes packs, which is accepted, and clearing the cache does
not touch them. Installation is atomic: the download is verified in a
content-hash staging directory (staging and `.part` names include the
pack hash, so a resumed offset only ever matches identical bytes), then
`verified.json` is written and the staging tree renamed into place, and
the old install is replaced only on success — a failed or interrupted
update never takes out a working bundle. Garbage collection follows the
same caution: never delete the running app's pinned bundle, delete a
superseded bundle only after its replacement is verified, keep the active
bundle-and-hash `.part` across upgrades and restarts, scope collection to
the pack roots only (never traversing the spine-art cache or model dirs),
and let deletions inside a pack tree happen only within the install
itself. A startup sweep recovers half-renamed `.<tag>.old-<pid>` backups
left by process death mid-rename. One shared packs module owns the
Range-resume fetcher, content-hash staging, the atomic install, GC and
the recovery sweep, with one download at a time per pack root; Range
resume against GitHub Release assets was verified in the Phase 0 spike
(HTTP 206, `accept-ranges: bytes`), and the fetcher still tolerates a
Range-ignoring server by restarting. A download that cannot fit —
pack plus working space — is refused up front with a clear message,
before it fills the disk.

**Delivery is mandatory and game-style at first launch.** On first launch
with a ready library, and whenever a pinned pack is missing, a dedicated
Assets page explains each missing pack in plain language with its exact
size under one overall loading bar, and it stays until every pack is
ready — there is no skip. Missing-ness is re-derived from status, not
persisted flags. On an unmetered connection the downloads auto-start
(queued one at a time by the supervisor); on a metered connection the
sized tap starts them, and the metered override button shows the exact
megabytes. Settings and the pairing-time alignment status drive the same
pack commands. Connectivity is bridged from the platform network callback
into the pack supervisor: a metered or lost connection pauses a started
download to a "Waiting for Wi-Fi" state and resumes it on an unmetered
network. (The original design was optional/tap-first with a "Continue
without downloading" escape; the owner replaced it with this mandatory
form on 2026-12-11 before first release of the packs.)
Started downloads continue in a foreground service (`dataSync`, not
stopped with the task, modelled on the existing download service) with a
progress notification carrying Pause and Cancel derived from pack state;
the service is a view of that state and outlives the activity, downloads
only ever start while the Assets page is the visible foreground surface
which the platform's foreground-service rules require, and the service
still runs if notification permission is denied — the Assets page remains
the progress surface. Until the packs land the library sits behind that
page; the spine queue waits (persisted across relaunch) and fires automatically
only once every pack has arrived, without a relaunch, because pack
completion
invalidates cached model-load successes, re-checks a missing-model error
against the filesystem, kicks the queue and re-queries spine status —
and spine status itself is now read-only, installing nothing as a side
effect. Follow narration alignment simply stays off with its existing
honest copy until the align pack arrives; alignment initialises the
ONNX Runtime location independently of any spine status call.

**One thing deliberately does not become a pack.** ONNX Runtime stays in
the base APK's native-libs slot permanently: the platform forbids
`dlopen`-ing a shared library from app-private storage (Android 10+ W^X
rules), so `jniLibs`/`nativeLibraryDir` is the only supported home for
`libonnxruntime.so` — there is no runtime pack and no split APK. The
pinned runtime is staged into `jniLibs` byte-identical to its AAR pin,
the duplicate asset copy and its fallback extraction are gone, and an
absent native runtime is a hard, intelligible diagnostics error.

**Amendment (ticket 11, 2026-12-11): the dictionary is now a pack too.**
As written above, the dictionary originally stayed bundled per ADR 0015,
undisturbed: its hard offline requirement was not traded for a download.
The owner reversed that bundled rule: offline-*after-install* is the
requirement that matters (the mandatory gate downloads the dictionary
pack with the models before the library opens, and lookups then work
fully offline), so the dictionary became the third pack — the raw,
byte-identical DB hosted on `assets-v1`, verified at install, and
deliberately still **writable** afterwards (never re-hashed; the online
cache writes into it), unlike the immutable model packs. This supersedes
ADR 0015's bundled-delivery passage only; its dataset choices and the
online-fallback semantics are untouched. Packs only, for now — no full
bundled APK alongside the small base (that hybrid decision is deferred
until after the spine-pack device pass) and no manual pack import;
sideload-only distribution stays.

This supersedes the delivery and vendoring passages of ADR 0009
(on-device alignment itself, its scheduling and its failure verdict are
untouched) and updates the delivery note in ADR 0005. What it costs:
first launch is now a ~123.2 MB download of the three packs (36 MB spine,
61 MB align, 26 MB dictionary), on Wi-Fi unless the person overrides on a
metered connection; release tooling must build and publish all three
packs to `assets-v1` with every release and refuse to overwrite them; and
the compiled-in hashes are the trust anchor, so a pin change is a
deliberate bundle change, not a silent asset swap. Rejected, and
why: hosting on a third-party upstream (the Hugging Face incident is the
proof it breaks pinned installs), fetching file-by-file from upstream,
storing packs in the cache directory (the OS purges it, taking upgrade
survival with it), and packing the runtime (the platform will not load
it from app-private storage). The remaining proof is the device pass
(ticket 09): background completion and Pause, metered waiting and
override, kill-and-resume, spine generation without relaunch, alignment
with the spine pack absent, and an upgrade over a pack-installed build
offering no Assets page and no network.
