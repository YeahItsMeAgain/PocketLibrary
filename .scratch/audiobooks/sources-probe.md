# Title-level audiobook sources, and whether a torrent client is feasible

Probe date **2026-11-29 (UTC)**. Extends [`docs/sources/audiobooks.md`](../../docs/sources/audiobooks.md),
which answered "what exists"; this answers "for *these six books*, where is a real
audiobook and by what path". Metadata and HTTP only: `HEAD`, `Range: bytes=0-1023`,
page reads, WP REST JSON, `.torrent` files (a few KB of bencode). No audio file
was fetched in full, nothing was downloaded to the library, no account or cookie
was created or stored.

Tooling matched the method in [`docs/sources/README.md`](../../docs/sources/README.md):
`curl` and Python `urllib` with a Chrome 136 desktop UA, desktop and Android UAs
both tried on AudiobookBay, one variable changed per probe. Each claim below names
the request that produced it.

**Network caveat, stated once.** `audiobookbay.lu` answered from this host all
afternoon (search pages and detail pages, `200`, 30–50 KB each), and
`audiobookbay.is` answered over plain `http://` only (its TLS certificate has
expired; `https://` is a `301` to `http`). `audiobookbay.fi`, `.se` and `.nl`
resolved by DNS but returned no connection here (`curl` exit 000). A sibling
agent on a different host saw `.is` and `.nl` fail outright. So AudiobookBay is
**reachable-but-flaky, not dead** — treat availability as per-network, not a
property of the site.

---

## 1. Per-title results

| # | Title (edition matched) | AudiobookBay | ipaudio network | AudioAZ v1 | Internet Archive | Obtainable? |
|---|---|---|---|---|---|---|
| 1 | **Ready Player One** — Cline, Wil Wheaton | 6 editions; best M4B 128 kbps single file (898 MiB), or 64 kbps in a 2-book bundle | **yes**, 16 MP3 parts, 80 kbps stereo, 564 MB | **yes**, 1 track → archive.org, 1.40 GB | **yes**, in-copyright user upload, 1 MP3, 1.40 GB | **yes, three ways**; IA is the easiest |
| 2 | **The Whisper Man** — Alex North, Christopher Eccleston | 3 editions: M4B 128 kbps (536 MiB), MP3 64 kbps ×2 | no | no | no (only Alex North the film composer) | **torrent only** |
| 3 | **The Shadow Friend** — Alex North | no hit for the UK title; **US title `The Shadows`** is there, MP3 128 kbps (539 MiB) | no | no | no | **torrent only, under `The Shadows`** |
| 4 | **Needful Things** — Stephen King | MP3 64 kbps, 19 files (665 MiB) | **yes**, 22 MP3 parts, ~80 kbps mono, 585 MB | only the **1993 film** audio (2 h 3 m) — not the book | no (245 hits, all podcasts) | yes: ipaudio direct or torrent |
| 5 | **I Am Pilgrim** — Terry Hayes | 2 editions: M4B 64 kbps (631 MiB), MP3 64 kbps | **yes**, 23 parts, 32 kbps mono, 327 MB | no | no | yes: ipaudio direct or torrent |
| 6 | **Everyone in My Family Has Killed Someone** — Benjamin Stevenson | MP3 128 kbps, 56 files (552 MB) | no | no | no (0 hits) | **torrent only** |

Three of six are reachable over plain HTTP today (1, 4, 5). All six are reachable
as torrents. Two of the six needed a title/edition correction to be found at all
(3 = `The Shadows`; 4's AudioAZ record is a film).

### 1.1 Ready Player One (probed hardest)

**AudiobookBay — the catalogue is deep, the download is not the page.**

`GET https://audiobookbay.lu/?s=ready+player+one` → `200`, 9 results, six of them
this book. Detail pages carry everything except bytes:

| Edition | Format | Bitrate | Size (page) | Files in torrent | Info hash |
|---|---|---|---|---|---|
| `readny-player-one-two-ernest-cline` | M4B | 64 kbps | 1.15 GB | 6 (RPO 448.5 MiB + RPT 788 MB) | `7db06ecaf8abf2f6090e77e84a0581e83916ff50` |
| `ready-qplayer-one-sfx-enhanced-edtion-rp1sfx-ernest-cline` | M4B | 128 kbps | 898.3 MiB | 1, `01. Ready Player One (RP1SFX - Enhanced).m4b` | `63f6d555030b2ef28849425c50f9923e06cddd8c` |
| `ready-palayer-one-ernest-cline-3` / `ready-rplayer-one-ernest-cline` | MP3 | 64 kbps | 475.75 MiB | 2 (same hash, duplicate posts) | `945f33942d3ddbb7a5b992b9d4083e56e12cc354` |
| `ready-pvlayer-one-ernest-cline-4` | MP3 | ~70 kb/s (post comments) | 475.75 MiB | 2 | `e6014459765197ad3855b3a7489f9945c5af1c48` |
| `readyt-player-one-ernest-cline-2` | MP3 | — | 215.76 MiB | 3 | `8df3776aa88bf6167e1247030c9d7d9680f780d5` |

Sizes on the page are **MiB labelled "MBs"**: the "535.47 MBs" m4b for *The
Whisper Man* is 561.5 MB decimal in the torrent. Budget disk space in decimal
bytes.

The download row is exactly as the survey found, and it is the same on every
mirror:

```http
GET https://audiobookbay.lu/downld0?downfs=98Alex_North___The_Whisper_Man
→ 200 text/html, 88 bytes: <meta http-equiv='Refresh'
   content='0; url=https://audiobookbay.lu/member/login.php?r='>

GET https://audiobookbay.is/downld0?downfs=…          (plain http)
→ 200, the same 88-byte refresh to audiobookbay.lu/member/login.php
GET https://audiobookbay.lu/didl6-no?dow=…
→ 302 https://cyberpour.com/index.php?aid=0325743&n=dn_…   (affiliate)
```

No `magnet:` string appears on any page, and `/torrent/<hash>.torrent`,
`/t/<hash>.torrent`, `/dl/<hash>.torrent` are all `404`. **So the login gate is
real for the `.torrent`.**

**But the page prints the info hash and every tracker**, which is all a magnet
needs:

```
Info Hash: fb282158d46a03cbca83e3fe655f1f3159928f2e
Tracker:       http://tracker.files.fm:6969/announce
               udp://tracker.opentrackr.org:1337/announce  (+9 more)
```

`magnet:?xt=urn:btih:fb28…&dn=Alex+North+-+The+Whisper+Man&tr=…` is derivable
locally, no login, no browser. The survey's "no magnet" is true; "therefore
unusable" was the part that title-level probing overturns.

**And the `.torrent` itself is publicly cached by hash.** `itorrents.net` serves
it with no auth, no challenge, `200 application/x-bittorrent`:

```http
GET https://itorrents.net/torrent/fb282158d46a03cbca83e3fe655f1f3159928f2e.torrent
→ 200 application/x-bittorrent, 26 587 bytes
```

Tested against **every hash in this report — 13/13 hit**, and the bencode
matches the page (file list, piece count, total size). Example contents:

| Hash | Torrent name | Files | Total |
|---|---|---|---|
| `63f6d5…` | `01. Ready Player One (RP1SFX - Enhanced).m4b` | 1 | 941.9 MB |
| `7db06e…` | `Ready Player One Series` | 6 | 1 237.1 MB |
| `fb2821…` | `Alex North - The Whisper Man` (m4b + epub + cue + jpg) | 4 | 563.4 MB |
| `9051030…` | `Benjamin Stevenson - Everyone in My Family…` | 56 | 551.9 MB |

That turns the AudiobookBay path from *needs-account* into
**`hash → cached .torrent → torrent client`**, with no login anywhere. It is
still torrent-only at the byte layer. Coverage of `itorrents.net` is a DHT-index
question, not a promise; 13/13 here, and a fallback magnet built from the printed
hash costs nothing to emit alongside it.

**ipaudio — direct HTTP, 16 parts.**

```http
GET https://goldenaudiobooks.com/wp-json/wp/v2/posts/1947?_fields=content
→ 16 × https://ipaudio.club/wp-content/uploads/GOLN/Ready%20Player%20One/NN.mp3

HEAD https://ipaudio.club/wp-content/uploads/GOLN/Ready%20Player%20One/01.mp3
→ 200 audio/mpeg, content-length 36000436
GET  (same, Range: bytes=0-1023) → 206, bytes 0-1023/36000436
```

16 parts, 564 439 967 B total (avg 35.3 MB, min 24.4, max 36.0). First frame:
**80 kbps, 44.1 kHz, joint-stereo** — the survey's figure, not the "~64 kbps mono"
in the brief. At 80 kbps the 564 MB decodes to ≈ 56 444 s = **15 h 41 m**, which
is this audiobook's runtime: the split is time-based, not chapter-based. Part
names are `01.mp3 … 16.mp3`; the post carries no track titles. So: real book,
arbitrary splits, no chapter metadata.

Both other doors to the same book exist: `fulllengthaudiobooks.com/…/1947` (same
16 URLs) and `hotaudiobooks.com/1947`-equivalent post 70. `hdaudiobooks.com` has
post 79 "Ready Player One Audiobook – Ernest Cline" whose `content` contains
**no player and no file URL** — SEO text only, so that host is a decoy.

**AudioAZ — one good record.**

```http
GET https://api.audioaz.com/v1/search?q=Ready%20Player%20One&locale=en&limit=8
→ total 16; best hit slug `archive-ReadyPlayerOneErnestCline`
GET https://api.audioaz.com/v1/audiobooks/archive-ReadyPlayerOneErnestCline?locale=en
→ 1 track "Ready Player One (Unabridged)", 1 403 420 172 B, 56 458 s,
  audio_url https://archive.org/download/ReadyPlayerOneErnestCline/…
```

The higher-ranked `archive-ReadyPlayerOne` is a 217-second podcast named after
the book — the kind of collision that makes relevance ranking alone unsafe.

**Internet Archive — a full in-copyright upload, direct.**

```http
GET https://archive.org/advancedsearch.php?q=mediatype:audio AND
    (title:("Ready Player One") OR creator:("Ernest Cline")) … &rows=10&output=json
→ numFound 82; doc `ready-player-one_202609`
GET https://archive.org/metadata/ready-player-one_202609
→ collection opensource_audio, description "Ready Player One, Ernest Cline",
  1 file: "Ready Player One.mp3", VBR MP3, 1 403 471 507 B, length 56457.74
GET https://archive.org/download/ready-player-one_202609/Ready%20Player%20One.mp3
    Range: bytes=0-1023
→ 302 → dn711503.ca.archive.org → 206 audio/mpeg, 0-1023/1403471507
```

One file, one queue row, real `Range`, no auth, no challenge. This is the
flagship title's cheapest path by a wide margin — and it exists because IA's
`opensource_audio` is unmoderated user uploads, not because IA licensed it. The
same title is on IA **twice** (two uploads, 1.40 GB each), which is what AudioAZ
is indexing.

### 1.2 The Whisper Man

AudiobookBay `?s=whisper+man` → 9 results, the book at #7 and a duplicate at #9.
`?s=alex+north` finds all three editions plus `The Shadows`.

| Post | Format | Bitrate | Files | Total | Hash |
|---|---|---|---|---|---|
| `them-whisper-man-alex-north-3` | M4B | 128 kbps | 4 (m4b 561.5 MB + epub/cue/jpg) | 563.4 MB | `fb282158d46a03cbca83e3fe655f1f3159928f2e` |
| `thxe-whisper-man-alex-north-2` | MP3 | 64 kbps | 73 | 214.7 MB | `ba923511826f8fd86f3efe61bf99b44767156285` |
| `thed-whisper-man-alex-north` | MP3 | 64 kbps | 74 | 280.3 MB | `e4d2890b24ecd574872066e116602152073d8436` |

The M4B is the pick: single file, chapters in-container, plus the epub. `.torrent`
from `itorrents.net` by hash, as above.

Everywhere else is a miss, and the misses are instructive:

- **IA**: 14 hits for `creator:("Alex North")`, **all Alex North the film
  composer** (*The Children's Hour*, *Unchained Melody*, 78 rpm transfers). The
  author's name is a hard collision — an IA provider must match on
  `title + creator` and reject `mediatype:audio AND creator` alone.
- **AudioAZ**: 57 hits, LibriVox classics whose titles contain "whisper"
  (*The Whispering Man*, *The House of the Whispering Pines*). No record.
- **ipaudio**: `wp/v2/search?search=whisper` on all four hosts, then a title
  filter — nothing; `search=alex+north` returns 0–4 unrelated posts.

### 1.3 The Shadow Friend

The UK title does not exist anywhere. The US title does, on AudiobookBay:

```http
GET https://audiobookbay.lu/abss/thep-shadows-alex-north/
→ Format MP3, Bitrate 128 kbps, Read by Hannah Arterton, John Heffernan,
  blurb "The haunting new thriller from Alex North, author of … The Whisper Man",
  Combined File Size 538.78, Info Hash 4e6990d1439d43e797c1a75d27f11150caf13b5a
GET https://itorrents.net/torrent/4e6990d1439d43e797c1a75d27f11150caf13b5a.torrent
→ 200, 49 files, 565.0 MB, first "The Shadows 01.mp3"
```

That is the same novel (`The Shadow Friend` UK / `The Shadows` US, 2020). A
title-only matcher will report this book as missing on every source, so the
provider needs the UK/US alias pair. ipaudio, AudioAZ and IA: no record under
either title.

### 1.4 Needful Things

| Source | What came back | Path |
|---|---|---|
| AudiobookBay `neezdful-things-stephen-king` | MP3 64 kbps, 19 files, 664.58 MiB, `f6f9c459ceabd97730daefc48bd5927d20851340` | `.torrent` via itorrents (14 469 B, 19 files, 696.9 MB) |
| ipaudio golden 1140 / full 23812 / hot 621 | 22 parts, `/GOLN/Needful Thing/NN.mp3`, 585 363 659 B total | direct HTTP, ~80 kbps 22.05 kHz mono (one clean frame run — weakest measurement here), ≈16 h 16 m |
| AudioAZ `archive-needful-things-1993` | 1 track "Chapter 1", 149 151 021 B, 7 431 s | **the 1993 film's audio**, 2 h 3 m — not the novel |
| IA | 245 hits, every one the *Stephen King Podcast* or an unrelated "things" title | none |

That AudioAZ record is the clearest collision in the set: right title, right
author, wrong work. A duration sanity check (`total_duration` vs a known runtime
band) would have caught it; a title match would not.

### 1.5 I Am Pilgrim

| Source | What came back |
|---|---|
| AudiobookBay `pilgrim-01-i-am-pilgrim-a-thriller-terry-hayes` | **M4B** 64 kbps, 630.03 MiB, 1 file, `a4e198b8ee44528c453d811e81d0db2dbdb82a8e` → `.torrent` 660.6 MB |
| AudiobookBay `i-amq-pilgrim-terry-hayes-2` | MP3 64 kbps, 623.16 MiB, `ac565cc710ec5c3a5f3ab00f70cf62601b41bbc1` |
| ipaudio `fulllengthaudiobooks.com/…/10296` | 23 parts, `https://ipaudio4.com/wp-content/uploads/PLAY/I%20Am%20Pilgrim/NN.mp3`, 327 215 706 B |
| AudioAZ / IA | nothing (IA: `numFound 0` for the exact title) |

Two ipaudio details worth recording because they break assumptions:

- A second file host exists: **`ipaudio4.com`**, not `ipaudio.club`, and the path
  scheme is `/uploads/PLAY/…` rather than `/uploads/GOLN/…`. (`cozyaudiobooks.com`
  serves a third, `ipaudio7.com/audio/TOKYBOOK/…`.) One host allowlist will not
  cover this network.
- The **32 kbps** measurement, and the file is not really MP3: bytes contain
  `TXXX major_brand=aax` — an Audible AAX/MP4 container renamed `.mp3`. It
  decodes, but a format sniffer that trusts the extension will be wrong. 327 MB
  over 23 parts at 32 kbps ≈ 22 h 44 m, which matches the book.

### 1.6 Everyone in My Family Has Killed Someone

AudiobookBay only: `?s=everyone+in+my+family+has+killed+someone` puts the book at
#8 (the author's *other* books rank above it).

```http
GET https://audiobookbay.lu/abss/evesryone-in-my-family-has-killed-someone-benjamin-stevenson/
→ Format MP3, 128 kbps, Size 526.32 MBs,
  Info Hash 90510305001bf9d67516150bd70f7a1db76d9136
GET https://itorrents.net/torrent/90510305001bf9d67516150bd70f7a1db76d9136.torrent
→ 200, 56 files, 551.9 MB, "01 - Everyone in My Family Has Killed Someone.mp3" …
```

ipaudio (4 hosts, `killed`/`stevenson`/`family`), AudioAZ (`total=0`) and IA
(`numFound 0`) have nothing.

---

## 2. Per-source verdicts

Vocabulary from the survey: **direct-http** (bytes over plain HTTP, no auth),
**needs-account**, **needs-browser** (interactive challenge or JS-only),
**torrent-only**, **dead**.

| Source | Carries (of 6) | Verdict | What a client must do |
|---|---|---|---|
| **Internet Archive** | 1 (RPO) + LibriVox classics | **direct-http** | `advancedsearch.php` → `metadata/<id>` → `/download/<id>/<name>` with Range. No auth, no challenge, 206 observed. |
| **ipaudio network** (golden / full / hot / hd) | 3 (RPO, Needful, Pilgrim) | **direct-http** | `wp/v2/search` (weak) or `?s=` → `wp/v2/posts/<id>` → `<audio src>` → `Range` on the ipaudio host. 80 kbps GOLN/stereo, 32 kbps PLAY/AAX, 16–23 parts, no chapter names. Three file hosts, three path schemes. |
| **AudioAZ v1** | 1 (RPO), plus noise | **direct-http** (index over IA) | `v1/search` → `v1/audiobooks/<slug>` → `tracks[].audio_url` (always `archive.org`). Cloudflare passes plain curl. Collision-prone: podcast and film records rank above the book. |
| **AudiobookBay** | **6** (3 under a different edition title) | **torrent-only**, `.torrent` via a public cache | search → detail page (format/bitrate/size/hash/trackers/files) → `itorrents.net/torrent/<hash>.torrent`, or build a magnet from the printed hash. `downld0` itself is login-gated on `.lu` and `.is` alike. |
| **itorrents.net** | 13/13 hashes tested | **direct-http** (metadata only) | `GET /torrent/<40-hex>.torrent` → `application/x-bittorrent`. No auth, no challenge. Not a catalogue: no search of its own worth using, a hash-in/bytes-out service. |
| **Mobilism Audiobooks** | not probed to bytes | **needs-account** | forum ranks + member login; Cloudflare interstitial on the cold probe (`403` in the survey). |
| **MyAnonaMouse** | not probed | **needs-account** (invite) | invite-only private tracker; ratio rules. |
| **NEPU** | not probed | **needs-browser** | `403 "Just a moment…"` (survey); streaming only. |
| **cozyaudiobooks.com** | not verified per title | **direct-http** in principle | WordPress + `<audio src="https://ipaudio7.com/audio/TOKYBOOK/…">` — a fourth ipaudio host. Verified on *Armada* (Cline), not on the six. |
| **bookaudiobooks.com / audiozaic.com / audiobooks4soul.com** | unverified | **needs-browser / unproven** | `?s=` returns a WordPress page with zero `.mp3`, zero `<audio>`, zero `ipaudio` references; players must be JS-injected. Not usable without a browser-grade render. |
| **mapple.fun** | — | **needs-browser** | `403` on a cold GET. |
| **hdaudiobooks.com** | 0 | **dead** (for acquisition) | Search returns RPO and Needful Things posts, but `content` has no `<audio>`, no `.mp3`, no embed — SEO copy only. |
| **Audiobook CSE** | — | not a source | Google CSE over other sites; no API of its own worth building on. |

**Most promising source for modern bestsellers: AudiobookBay**, 6/6 with real
M4B/MP3 and real sizes — *if* the app ships a torrent client. Without one, the
answer is **ipaudio** (3/6, direct HTTP, poor quality) and **IA** (1/6, excellent
path, accidental catalogue).

---

## 3. Is a torrent client feasible in this app?

Short answer: **the client is feasible; the seeding is the problem.** Technically
this is a normal Rust dependency plus a staging directory. Legally it is a
different activity from the Libgen route, not a bigger version of it.

### 3.1 Crate choice

| Crate | Latest | Licence | Maintenance | Verdict |
|---|---|---|---|---|
| **librqbit** | 9.1.0, 2026-10-29 | **Apache-2.0** | active; 226 k downloads; same team as the `rqbit` app | **the only serious candidate** |
| cratetorrent | 0.1.0, **2020-12-22** | MIT OR Apache-2.0 | no release in six years | reject — no magnet-metadata (BEP-9) work, no DHT maintenance |
| `rqbit` | 9.1.0 | Apache-2.0 | the CLI/desktop app, not a library | reference implementation, not a dependency |

> **Corrected later on 2026-11-29, from the crate source rather than its docs.** Two
> claims in §3.1 and §3.5 do not hold: `disable-upload` is an **empty cargo feature**
> that only unlocks `SessionOptions::disable_upload` (it is configuration, not a
> compile-time removal), and `default-tls` resolves to **rustls**, not OpenSSL — as do
> `rust-tls`, so both features carry `aws-lc-rs` and `rustls-platform-verifier`. That
> verifier *panics* on Android (upstream PR `ikatson/rqbit#722`). Details:
> [`torrent-research.md`](torrent-research.md) §1; the decision as it now stands:
> [`docs/adr/0010`](../../docs/adr/0010-torrent-acquisition.md). The verdict — keep
> `librqbit` — survives.

`librqbit` gives what this feature needs, per its own docs:

- `Session::new(path)` then `session.add_torrent(AddTorrent::from_url("magnet:?xt=urn:btih:…"), None)`
  — a magnet is a first-class input, so **no browser and no `.torrent` file are
  strictly required** (`docs.rs/librqbit/latest/librqbit/`).
- modules `dht`, `storage`, `limits`, `api` — DHT is built in, so a hash resolves
  metadata from the swarm (BEP-9) the way any client does.
- `SessionOptions { dht, disable_trackers, disable_local_service_discovery,
  ratelimits, listen, persistence, … }` — trackers can be switched off and DHT
  used alone, and rate limits are first-class.
- build features include **`disable-upload`** and **`rust-tls`**. `rust-tls`
  matters: the default TLS feature can pull OpenSSL, which is painful for
  `aarch64-linux-android`; rustls is pure Rust. `disable-upload` is the only
  honest answer to "must not be seen to redistribute" (see 3.5).
- the `storage` module is a **sync trait** (`StorageFactory`, `TorrentStorage`)
  documented as using **positioned vectored writes (`pwritev`)** into files. That
  single sentence is what makes the SAF question below concrete.

### 3.2 Resolving a magnet without a browser

A magnet carries only the info hash. The client gets metadata by:
1. asking DHT nodes (`get_peers` on the hash, BEP-5),
2. announcing to any `tr=` trackers in the magnet,
3. fetching the `ut_metadata` extension (BEP-9) from a peer that has it.

`librqbit` implements 1–3, so the whole chain is in-process. No login, no page,
no browser. The AudiobookBay case works two ways, both browser-free:

- emit `magnet:?xt=urn:btih:<hash>&dn=<name>&tr=<trackers from the page>`, or
- fetch `itorrents.net/torrent/<hash>.torrent` (proved 13/13) and feed the bytes to
  `AddTorrent::from_bytes`.

The second is better UX (file list and sizes are known before starting, so the
disk-space check and progress bar work from the first second); the first is the
fallback when the cache misses.

### 3.3 Where pieces are written when the library is `content://`

The library folder is a persisted SAF tree URI; today every write goes through
`SafDownloadSink::write_file(name, bytes)` (`src-tauri/src/saf.rs:220`), i.e.
**whole-file, in memory, one shot**, on top of `tauri-plugin-android-fs`. A
torrent cannot use that: it writes 512 KB–4 MB pieces at random offsets,
out of order, while the peer connection is open.

Two options, in order of risk:

**(a) Staging directory, then copy — the one to build.**
Write the torrent into app-private storage (`filesDir/torrents/<hash>/`), where
`librqbit`'s default filesystem storage works unchanged, then on completion walk
the finished tree and push each file through the existing sink into the SAF tree
(exactly what the HTTP downloader does today). Costs: 2× the bytes transiently,
and a copy step that must survive process death (make it resumable: temp name →
rename, as `write_file` already does). This keeps the SAF path untouched and the
torrent code ignorant of Android.

**(b) A SAF-backed `TorrentStorage` — possible, provider-dependent.**
`ContentResolver.openFileDescriptor(uri, "rw")` gives a `ParcelFileDescriptor`;
its `FileDescriptor` can be seeked (`Os.lseek`) or wrapped for positioned writes.
But (i) Android's own guidance is that random access is a property of the
*provider*, and cloud/document providers may stream only; (ii) there is no
`pwritev` over a `content://` FD, so the trait's parallel positioned writes
collapse into `seek + write` under a per-file mutex; (iii) a crash mid-piece
leaves a partially written document, and SAF has no `fsync` contract. Feasible
for the local "Internal storage" provider, fragile for anything else.

A third option — `MediaStore` files with `IS_PENDING` — gives a real seekable FD
for the app's own rows, but the library is a user-chosen tree, not the app's
media collection, so it does not fit.

### 3.4 What a foreground service adds

A 15-hour, 900 MB download will not survive Doze with the screen off. A
`dataSync` foreground service keeps the socket and the process alive and shows
progress in the shade, which is the expected UX for a download of that size.
Costs, from Android's own docs:

- manifest `android:foregroundServiceType="dataSync"` plus
  `FOREGROUND_SERVICE_DATA_SYNC` permission;
- **Android 15+ caps `dataSync` at 6 hours per 24-hour window**, shared by all of
  the app's data-sync services, then calls `Service.onTimeout()` and throws
  `RemoteServiceException` if the app does not stop itself
  (`developer.android.com/about/versions/15/behavior-changes-15`). A slow torrent
  can hit that cap; the service must checkpoint and resume, which the torrent
  engine supports (fastresume) but the queue must model.
- Tauri v2 has no built-in Android service; this is a small Kotlin service in
  `src-tauri/gen/android` plus a channel, i.e. the first real Android-native code
  in the shell.

### 3.5 Seeding, and what "must not be seen to redistribute" costs

BitTorrent is tit-for-tat: a client that never uploads is a leech, and most
clients still upload pieces they already have while downloading. `librqbit`'s
`disable-upload` feature unlocks the engine's upload switch
(`SessionOptions::disable_upload`, see the correction in §3.1) and
`SessionOptions::ratelimits` can throttle it; neither changes the fact that the
client **joins a public swarm**: it announces the info hash to DHT and to the
trackers baked into the `.torrent` (`tracker.opentrackr.org`,
`tracker.files.fm`, `open.stealth.si`, …), and every peer it connects to sees its
IP address. Rights-holder monitoring on these swarms works exactly by joining and
logging the peer list.

So the honest statement is: **you can build a client that does not upload, and
you cannot build one that is not visible.** The difference from the Libgen route
is not volume, it is direction — Libgen is an HTTP `GET` from a file host, with
no inbound connections and no third party learning that this device asked for
this book. Torrent is a two-way conversation with strangers about a specific
work.

### 3.6 Legal exposure relative to Libgen

- Downloading an in-copyright audiobook is infringement either way; the exposure
  that changes is **evidence and secondary liability**.
- Seeding is **distribution**, a separate exclusive right: 17 U.S.C. §106(3), "to
  distribute copies … to the public" (law.cornell.edu/uscode/text/17/106).
  Leech-only avoids the act, not the appearance — the swarm log shows the IP as a
  peer.
- Statutory damages run per work ($750–$30,000, up to $150,000 for wilful), so a
  6-book shelf is 6 works, not 6 files.
- The app's current posture — "user-initiated search and download, no bundled
  catalogue, no background crawling"
  ([`extending-acquisition.md`](../../docs/sources/extending-acquisition.md) §7) —
  survives an HTTP provider. A torrent client weakens it in three ways: it makes
  the app a peer in a public swarm, it needs a persistent background service, and
  it implies a catalogue of magnets that the app must ship or fetch.
- Distribution-channel risk is separate again: Google Play's IP policy treats a
  BitTorrent client used for infringing content as grounds for removal, and the
  APK is side-loaded today, so this is a "how the app is shipped" decision, not
  only a code one.

### 3.7 Verdict

**Feasible: yes. Advisable: maybe — and the deciding blocker is seeding, not the
code.**

- The code is a bounded change: `librqbit` (Apache-2.0, active, rustls,
  `disable-upload`), a staging directory in app-private storage, a resumable
  import through the existing `SafDownloadSink`, and one `dataSync` foreground
  service with a 6-hour budget.
- The blocker is that a torrent client is a *participant*, not a reader. With
  `disable-upload` the app can truthfully say it does not redistribute, but it
  still announces hashes to public trackers and DHT and is visible in the swarm —
  so "torrent-only sources count as a feature" buys the three titles HTTP cannot
  reach (2, 3, 6) at the price of a materially worse legal and store posture than
  the Libgen route.
- If the feature ships, ship it as an explicit, off-by-default "P2P (experimental)"
  source with leech-only on, a plain-language warning that the device's IP joins
  a public swarm, and no magnet catalogue in the binary — resolve from a hash the
  user selected, nothing else.

---

## 4. What this changes for the spec

1. **The six-book shelf is reachable, but not from one source.** Best split:
   IA + ipaudio + AudiobookBay. No single HTTP source covers more than 3 of 6;
   AudiobookBay covers 6 of 6 but needs a torrent client.
2. **AudioAZ's value drops.** It adds exactly one title here (RPO) that IA does
   not already serve directly, and it costs a relevance filter plus a
   duration/film guard. Keep it as an IA metadata upgrade, as the survey said —
   do not treat it as a catalogue.
3. **The ipaudio route is now a spec candidate, not a deferral.** 3/6 titles,
   plain HTTP, no login, 16–23 parts, 80 kbps (GOLN) or 32 kbps AAX-in-`.mp3`
   (PLAY). It needs: a multi-host allowlist (`ipaudio.club`, `ipaudio4.com`,
   `ipaudio7.com`), per-host path schemes, MP3-vs-MP4 sniffing instead of
   extension trust, and no chapter names at all. That is the "modern bestseller"
   fallback if torrents are rejected.
4. **The `.torrent` login is not a blocker.** Adding `itorrents.net` as a
   hash→`.torrent` resolver (and a locally built magnet as fallback) removes the
   account requirement entirely. If a torrent client lands, this is the cheapest
   provider to add: search + detail parsing already exist in the survey, and the
   resolver is one GET.
5. **Edition handling is a first-class requirement, not polish.** Three of the
   six needed it: `The Shadow Friend` = `The Shadows`, `I Am Pilgrim` sits under
   `Pilgrim 01`, and AudioAZ's `Needful Things` is the 1993 film. Add a title
   alias table and a duration band check (a 2-hour "Needful Things" is not a
   16-hour novel).
6. **The file shape gets worse, not better.** ipaudio is 16–23 loose MP3s with
   no chapter metadata; the survey's `parts: Vec<Part>` model is required for
   every ipaudio title, and a grouping rule is required before any of them can
   land as one book. IA and ABB give the single-file M4B that the model wants.
7. **A 6-hour `dataSync` cap and a 2× disk peak belong in the spec** if torrents
   ship: the queue needs a resumable "staged → imported" state, and the free-space
   check must account for the piece store plus the final copy.

---

## 5. Probe log (2026-11-29, UTC)

AudiobookBay:

```
GET https://audiobookbay.lu/?s=ready+player+one                → 200 35,730 B, 9 results
GET https://audiobookbay.lu/?s=whisper+man                     → 200 35,279 B, book at #7
GET https://audiobookbay.lu/?s=alex+north                      → 200, The Shadows + 3 Whisper Man
GET https://audiobookbay.lu/?s=everyone+in+my+family+has+…     → 200, book at #8
GET https://audiobookbay.lu/abss/them-whisper-man-alex-north-3/
→ 200 46,287 B; Format M4B, 128 Kbps, 537.32 MBs, Info Hash fb2821…, 11 trackers, 0 magnets
GET https://audiobookbay.lu/abss/thep-shadows-alex-north/      → 200, MP3 128, 538.78, hash 4e6990…
GET https://audiobookbay.lu/abss/neezdful-things-stephen-king/ → 200, MP3 64, 664.58, hash f6f9c4…
GET https://audiobookbay.lu/abss/pilgrim-01-i-am-pilgrim-a-thriller-terry-hayes/ → 200, M4B 64, 630.03
GET https://audiobookbay.lu/abss/evesryone-in-my-family-has-killed-someone-benjamin-stevenson/ → 200, MP3 128, 526.32
GET https://audiobookbay.lu/downld0?downfs=…                   → 200, 88 B, refresh → /member/login.php?r=
GET https://audiobookbay.is/downld0?downfs=…  (http)           → 200, same 88 B
GET https://audiobookbay.lu/didl6-no?dow=…                     → 302 cyberpour.com (affiliate)
GET https://audiobookbay.lu/torrent/<hash>.torrent             → 404 (also /t/, /dl/)
GET https://audiobookbay.is/?s=whisper+man  (https, -k)        → 200 (expired cert); http works
```

Torrent cache:

```
GET https://itorrents.net/torrent/<hash>.torrent   × 13 hashes
→ all 200 application/x-bittorrent, 14,469–53,824 B; bencode names/files match the pages
GET https://btcache.me/torrent/<hash>              → 200 text/html (not a torrent)
GET https://bt4gprx.com/search?q=<hash>            → 403
GET https://btdig.com/search?q=<hash>              → 200 but empty body on replay
```

ipaudio:

```
GET https://goldenaudiobooks.com/wp-json/wp/v2/search?search=ready+player+one&per_page=25
→ 200, post 1947 "Ernest Cline – Ready Player One Audiobook"
GET …/wp/v2/posts/1947?_fields=content             → 16 × ipaudio.club/…/GOLN/Ready%20Player%20One/NN.mp3
HEAD …/Ready%20Player%20One/01.mp3                 → 200 audio/mpeg, 36,000,436
GET  …/Ready%20Player%20One/01.mp3  Range 0-1023   → 206, 0-1023/36000436
HEAD all 16 parts                                  → 564,439,967 B total (24.4–36.0 MB each)
MPEG frame (offset 45)                             → 80 kbps, 44.1 kHz, joint-stereo
GET https://goldenaudiobooks.com/…/posts/1140      → Needful Things, 22 parts, 585,363,659 B
GET https://fulllengthaudiobooks.com/…/posts/10296 → I Am Pilgrim, 23 parts, ipaudio4.com/…/PLAY/…, 327,215,706 B
MPEG frame (Pilgrim, mid-file)                     → 32 kbps, 22.05 kHz, mono; TXXX major_brand=aax
GET https://hdaudiobooks.com/wp-json/wp/v2/posts/79 → content has no audio element, no mp3
GET https://cozyaudiobooks.com/armada-ernest-cline/ → <audio src="https://ipaudio7.com/audio/TOKYBOOK/…">
Searches for whisper / alex north / pilgrim / killed / needful on 4 hosts → no hit for 2, 3, 6
```

AudioAZ:

```
GET https://api.audioaz.com/v1/search?q=Ready%20Player%20One&locale=en&limit=8
→ 200, total 16; #1 archive-ReadyPlayerOne (podcast, 217 s), #2 archive-ReadyPlayerOneErnestCline
GET https://api.audioaz.com/v1/audiobooks/archive-ReadyPlayerOneErnestCline?locale=en
→ 200, 1 track, 1,403,420,172 B, 56,458 s, archive.org/download/ReadyPlayerOneErnestCline/…
GET …/v1/audiobooks/archive-needful-things-1993?locale=en → 1 track, 149,151,021 B, 7,431 s (film)
GET …/v1/search?q=The%20Whisper%20Man  → total 57, all LibriVox; no record
GET …/v1/search?q=Everyone%20in%20My%20Family%20Has%20Killed%20Someone → total 0
```

Internet Archive:

```
GET https://archive.org/advancedsearch.php?q=mediatype:audio AND (title:("Ready Player One")
    OR creator:("Ernest Cline"))&fl[]=identifier&rows=10&output=json
→ 200, numFound 82; ready-player-one_202609 = "Ready Player One (Audiobook)"
GET https://archive.org/metadata/ready-player-one_202609
→ opensource_audio; 1 VBR MP3, 1,403,471,507 B, length 56457.74
GET https://archive.org/download/ready-player-one_202609/Ready%20Player%20One.mp3  Range 0-1023
→ 302 dn711503.ca.archive.org → 206 audio/mpeg, 0-1023/1403471507
Whisper Man → 14 hits, all Alex North the composer; Shadow Friend → 12, none;
Needful Things → 245, podcasts; I Am Pilgrim → 0; Everyone in My Family → 0
```

Feasibility sources:

```
crates.io/api/v1/crates/librqbit      → 9.1.0, Apache-2.0, 2026-10-29, 226,403 downloads
crates.io/api/v1/crates/cratetorrent  → 0.1.0, MIT OR Apache-2.0, 2020-12-22
docs.rs/librqbit/latest/librqbit/     → Session::new + AddTorrent::from_url("magnet:?…")
docs.rs/librqbit/latest/librqbit/struct.SessionOptions.html → dht, disable_trackers, ratelimits
crates.io features                    → disable-upload, rust-tls, storage_middleware
developer.android.com/about/versions/15/behavior-changes-15 → dataSync 6 h / 24 h + onTimeout()
developer.android.com/…/services/fgs/service-types → dataSync type + FOREGROUND_SERVICE_DATA_SYNC
developer.android.com/…/shared/documents-files → ContentResolver.openFileDescriptor(uri, "rw")
law.cornell.edu/uscode/text/17/106 → §106(3) distribution
```

---

## 6. Live re-probe, evening of 2026-11-29 (this host, mobile UA)

A second pass from the development host, to answer "which of these actually work
right now". Metadata and ranges only for anything in copyright: search pages,
detail pages, `.torrent` bytes (a few KB), and `Range: bytes=0-2047` or `HEAD` on
parts. Full files were fetched only for public-domain LibriVox titles, to prove
the download path end to end. Nothing logged in, no account, no cookie stored.

### 6.1 Verdict per source

| Source | Live? | What proved it | Friction |
|---|---|---|---|
| **Internet Archive** (`ia:`) | **yes** | search → metadata → full MP3 downloads, 325–356 KB/s | none; a 900 MB book is ~45 min at that rate |
| **ipaudio** (`goldenaudiobooks.com`) | **yes** | `wp/v2/search` hit, post content carries the parts, `Range` → `206 … audio/mpeg` | 13/14 and 11/12 parts answered `HEAD`; one part per set did not. No first-book *Dune*, only the sequels |
| **ipaudio** (`hdaudiobooks.com`) | no | — | SEO copy only, as the first pass found |
| **AudiobookBay** (page → hash) | **yes** | `?s=` search, detail page hash + 9–14 trackers, no login | search must be lowercase; 5–6 s pacing |
| **AudiobookBay** (`.torrent` by hash) | **yes** | `itorrents.net/torrent/<HASH>.torrent` → `200`, 35–55 KB, `application/x-bittorrent`, SHA-1 of the info dict **equals the page hash** for all three | `itorrents.org` is Cloudflare-403 from here; only `.net` works |
| **AudioAZ v1** | n/a | — | redirects to archive.org; duplicates what `ia:` already gives |
| **Torrent transfer** | **not yet** | — | no engine linked on this branch (`torrent_engine_unavailable`) |

### 6.2 Three popular titles, by source

| Title | AudiobookBay | ipaudio | Internet Archive |
|---|---|---|---|
| **Project Hail Mary** (Weir) | M4B 128 kbps, 881.82 MiB page / 924.6 MB torrent, 1 audio file, hash `ad5fae5f…` | 14 parts, ~433 MB over 13 parts | **no audiobook** — only podcasts and interviews (14 hits) |
| **The Hobbit** (Tolkien) | MP3 192 kbps, 917.89 MiB page / 0.96 GB torrent, 19 chapter files, hash `24b2327d…` | 12 parts, ~950 MB over 11 parts | **no audiobook** in the top 229 audio hits (reviews, radio shows) |
| **Dune** (Herbert) | M4B 128 kbps, 1.26 GB page / 1.35 GB torrent, 1 audio file, hash `0a573877…` | no first book in search; only *Heretics*/*Chapterhouse*/*God Emperor* | in-copyright user upload `Dune__20240327` ("read by George Guidall") |

All three `.torrent` files were fetched and validated locally (bencode parsed,
file list and sizes read, info-dict SHA-1 recomputed and matched). They are
genuine, complete torrents, not stubs.

### 6.3 Public-domain downloads actually completed

Three LibriVox titles from Internet Archive, one file each, `200 audio/mpeg`,
verified with `file`/`ffprobe`:

| Title | Item | File | Bytes | Duration | Bitrate |
|---|---|---|---|---|---|
| Pride and Prejudice | `pride_and_prejudice_librivox` | `prideandprejudice_01-03_austen_64kb.mp3` | 9 064 064 | 18:53 | 64 kbps |
| The Adventures of Sherlock Holmes | `adventures_holmes` | `adventureholmes_01_doyle_64kb.mp3` | 31 254 215 | 65:06 | 64 kbps |
| Alice in Wonderland (drama) | `aliceinwonderland_drama_1310_librivox` | `aliceinwonderland_00_gerstenberg_128kb.mp3` | 2 005 457 | 2:05 | 128 kbps |

Stored under `/tmp/opencode/booktest/` (disposable). These are the sizes the queue
must expect and the throughput the copy-out step will see on this network.
