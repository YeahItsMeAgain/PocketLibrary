# Audiobooks may arrive by BitTorrent, and the app uploads nothing

**Status: draft, not ratified.** This record was written on `feat/audiobooks` by
an agent and revised by another; the project owner has not approved it. The
branch's spec already blocks a PR until their local manual pass, and nothing
here should be cited as their decision.

The prior survey rejected AudiobookBay because its download button hides behind a
member login. That was a verdict about the button, not about the swarm: the
post page prints the infohash and its trackers, and `itorrents.net` serves a
valid `.torrent` for that hash with no account. Verified 2026-11-29 on *Ready
Player One* — hash `7db06eca…`, a 48 KB `application/x-bittorrent` file, no
challenge. For the six titles probed from the shelf, AudiobookBay carried all
six, at 128 kbps M4B for three of them, which no plain-HTTP source matched.

So acquisition gains a third route: a result that carries an infohash, or a hash
the person pastes, becomes a `.torrent`; an in-process Rust client (`librqbit`
9.1.0, Apache-2.0, pinned exactly because open upstream pull requests change
peer-map and TLS behaviour) downloads only the torrent's audio files into
app-private staging; the finished files land in the library folder through the
same landing sink as an HTTP download, so scan, pairing and the shelf do not know
the difference. **The app never seeds.**

**"Never seeds" is configuration, not a compile-time impossibility, and the ADR
says so on purpose.** `librqbit`'s `disable-upload` cargo feature is empty: it
only unlocks a runtime field. The posture is the conjunction of three things —
the feature compiled in, `SessionOptions::disable_upload = true`, and
`listen: None`, so there is no inbound TCP or uTP listener and no UPnP port
forward. With those, the engine refuses piece requests, advertises no bitfield or
HAVE, and stops asking for peers once complete. On our side `TorrentOptions` has
no constructor that enables upload at all, and `assert_no_upload` runs before a
plan is started, so a future engine swap cannot quietly begin uploading.

**The first Android slice compiles the engine without a TLS stack.** Upstream
reqwest 0.13 made `default-tls` mean rustls, and both of `librqbit`'s TLS
features pull `aws-lc-rs` and `rustls-platform-verifier`; that verifier *panics*
on Android (`Expect rustls-platform-verifier to be initialized`) unless the
embedding app ran its JNI initialisation and bundled its Kotlin component
(`ikatson/rqbit#722`, open). The app does not need the engine to speak HTTPS:
the `.torrent` bytes come from the app's own HTTP layer, which already carries
rustls with the bundled web root certificates, and are handed over as
`AddTorrent::TorrentFileBytes`. Peer discovery then rests on DHT and the torrent's
`udp://`/`http://` trackers. That is a deliberate loss of HTTPS-only swarms in
exchange for no native certificate plumbing; the trigger to revisit is the first
real title whose peers only come from an HTTPS tracker, and the fix is either
initialising `rustls-platform-verifier` from the shell before the first session
or carrying #722's bundled-roots patch.

**One dependency detail is load-bearing, and the first implementation found it.**
`disable-upload` alone does not compile: `librqbit`'s SHA-1 support is gated on a
backend feature and `librqbit-sha1-wrapper` refuses to build without one, so the
hash backend is enabled directly on `librqbit-core` with `sha1-ring` rather than
through either TLS feature. That brings `aws-lc-rs` in for hashing — and still no
TLS stack: the resolved tree carries no `rustls` crate and no
`rustls-platform-verifier`, and no OpenSSL from `librqbit` at all. The obvious
alternative, `sha1-crypto-hash`, links the system OpenSSL on any target that is
not Windows, macOS or iOS, which is nothing an APK can rely on. A reader checking
"does this still not speak HTTPS" should read `core/Cargo.toml` and `cargo tree`,
not just the feature list.

**Pieces are written to app-private storage, and the copy out is a separate,
resumable step.** `librqbit`'s default filesystem storage does positioned
vectored writes, which is what makes it work and also what rules out writing
straight into the library's SAF tree: a `content://` provider gives no seekable
or `pwritev`-capable descriptor, and a custom storage factory is incompatible
with session persistence, so choosing it would cost fastresume. The engine
therefore writes into app-private storage with fastresume and an explicit
persistence path (the crate's default config directory is unavailable on
Android), and on completion each finished audio file is streamed into the picked
tree through the existing temp-name → rename path. Two consequences the queue
must carry: the sink's `write_file` currently takes a whole file in memory and
needs a streaming variant before a 900 MB narration can land, and only the
selected audio indices are copied — the engine still creates files it is not
downloading.

**A download of this size needs a foreground service.** A 15-hour, 900 MB pull
will not survive Doze with the screen off, so the shell hosts a `dataSync`
foreground service with progress in the shade, in the shape `ventic/ventic`
already ships for the same engine on Android TV. Android 15's six-hour daily
`dataSync` cap is not the binding constraint at these sizes, but the service
still stops itself in `onTimeout` and the queue resumes. Whether sockets survive
a long screen-off run on a given phone is the one thing only a device pass
settles; it is the reason this route is a slice behind the HTTP sources.

What this does not do: it never creates an account, stores a cookie or automates
a login anywhere. A source that requires one is recorded and stops at the login
boundary, as `docs/sources/README.md` already says.

The cost is worth stating where the code will be read. Even with upload disabled,
a BitTorrent client announces the hash to trackers and the DHT and is visible by
IP in the swarm; a one-way HTTP GET is not. That is the price of the only source
that had every probed title at better than 64 kbps, and it is why the route is
opt-in per download rather than the default, why the queue must show a download
as a torrent, and why a magnet is accepted when handed over but never generated.

Rejected, and why. **A disposable account created by the app** puts a fabricated
identity and a credential store inside a local-first reader, and is a different
legal posture from opening a file the person already has. **Magnet-first
onboarding**: the infohash is already public and the `.torrent` is one request
away, so DHT resolution for the metadata would add time for no gain and make the
app's first act a swarm announcement before the person has chosen anything.
**Handing the `.torrent` to an installed client by intent**: it cannot honour
upload-disabled, cannot put the file in this app's library, and reports no
completion — it stays at most a fallback button. **An `aria2` sidecar**: it does
have a real `--seed-time=0`, but it means shipping a second GPLv2 binary and
execing it from the APK, for an engine we already have in-process. **The Android
`libtorrent4j` bindings inside the app**: `setUploadRateLimit(0)` means
*unlimited* in libtorrent's own documentation, so the no-upload requirement would
have to be re-argued on a library whose throttle does not cover DHT's separate
upload budget.

Evidence and probes behind every claim here: `.scratch/audiobooks/sources-probe.md`
(the pages and hashes) and `.scratch/audiobooks/torrent-research.md` (the crate
source, the Android TLS panic, the shipping precedents).
