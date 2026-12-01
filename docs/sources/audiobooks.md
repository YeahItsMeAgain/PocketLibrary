# Audiobooks

A cross-source survey rather than a per-site doc: **none of the seven sites
open-slum tracks carries audiobooks at all.** The audio supply sits one hop
outside that set — Internet Archive hosts the files, AudioAZ indexes them with
chapters and durations, a WordPress network mirrors modern bestsellers as loose
MP3s — and the catalogue people actually want (AudiobookBay, single-file M4B at
128 kbps) is the one that cannot be integrated.

Verdict: audiobooks are reachable over plain HTTP today, but they are a **new
file shape**, not another book provider.

## Shape

| Form | What a download is | Who serves it |
|---|---|---|
| Single-file **M4B**, chapters in-container | one file, one queue row | AudiobookBay (torrent only); some LibriVox uploads on IA |
| **M4A/M4B per book**, no chapters | one file | IA `truyenaudioarchive` (41.5k items), AudioAZ |
| **N MP3 chapters** per book | 10–200 files per book | IA (the normal LibriVox shape), the ipaudio network |

PocketLibrary is one file → one book (`core/src/source.rs:98-110`; `BookFormat`
is `Epub | Pdf`). Every HTTP source below is one file or a folder of files, so
the scanner grows either way.

## What the tracked sources carry

Each row is a search for the word "audiobook" against the source; none returned
an audio file type.

| Source | Probe (2026-11-29) | Result |
|---|---|---|
| Libgen `.bz` | `?req=audiobook&topics[]=l` | 25 rows: `zip 9, rar 8, pdf 5, epub 1` |
| Randombook | `by-params?query=audiobook` | 100 rows: `epub 39, rar 18, zip 14, pdf 12, mobi 6, …` |
| Memory of the World | `/search/all/audiobook` | 5 hits, all `pdf`/`epub`/`mobi` — titles only |
| Anna's Archive | `.gd` homepage | "Books, papers, magazines, comics, library records, metadata" |
| Z-Library | eAPI contract | book formats only; unverifiable behind the challenge |
| WeLib / Liber3 | Anna's stack / IPFS | same book corpora |
| Sci-Hub | DOI → PDF | papers only |

"Add audiobooks through open-slum" is therefore not a thing; the audio has to
come from a host open-slum does not monitor.

## Domains

Tracked hosts are books-and-papers: in the `2026-11-29T06:59:46Z` snapshot
every Anna's front door and every Z-Library domain is `PROTECTED` — Anna's only
`UP` domains are its two fast-download servers, `yqrii5.org` and `wbsg8v.xyz` —
Libgen is `.bz` `UP`, `.li`/`.vg` `DEGRADED`, `.gl`/`.la` `PROTECTED`, and only
`liber3.eth.limo` and `library.memoryoftheworld.org` are `UP`. None of the audio
hosts below is tracked, so **there is no independent health data** for them —
each line is one cold probe from 2026-11-29:

```
archive.org                200  no protection
api.audioaz.com            200  Cloudflare, JSON, no auth
ipaudio.club               206  Cloudflare, file bytes served, no challenge
goldenaudiobooks.com       200  WordPress (same for fulllength…, hot…)
audiobookbay.lu            200  nginx, no challenge
forum.mobilism.org         403  Cloudflare "Just a moment…"
nepu.io                    403  Cloudflare "Just a moment…"
```

## Search

### Internet Archive

Two documented, unauthenticated JSON endpoints — no HTML parsing:

```
GET https://archive.org/advancedsearch.php
      ?q=mediatype:audio AND (title:(<terms>) OR creator:(<terms>))
      &fl[]=identifier&fl[]=title&fl[]=creator&fl[]=runtime
      &fl[]=downloads&fl[]=item_size&fl[]=collection
      &sort[]=downloads desc&rows=25&page=1&output=json
→ {"response": {"numFound": 21982, "docs": [{"identifier": "art_of_war_librivox",
      "title": "The Art of War", "creator": "Sun Tzu", "runtime": "1:12:14"}]}}
```

`runtime`, `downloads`, `sort[]` and `page` all work. On the day:
`collection:librivoxaudio` → **21,982**, `collection:audio_bookspoetry` →
**77,149**, of which `truyenaudioarchive` is **41,552** single-file `.m4a`
items. `mediatype:audio` also reaches `opensource_audio`, which is user uploads,
not a curated collection.

### AudioAZ

An audiobook-shaped JSON API over (mostly) IA items; both calls unauthenticated:

```
GET https://api.audioaz.com/v1/search?q=<text>&locale=en&page=<n>&limit=<n>
GET https://api.audioaz.com/v1/audiobooks/<slug>?locale=en
```

Search returns `total`, `page`, `has_more` and per item `title`, `slug`,
`author_display`, `duration_seconds`, `image_url`, `ai_narrated`. Detail adds
`tracks[]` and `total_duration`:

```json
{"data": {"title": "Animal Farm", "total_duration": 11280,
  "tracks": [{"title": "Animal Farm Full", "audio_url":
    "https://archive.org/download/openforall_af/full.m4a",
    "size": 92186312, "duration": 11280,
    "metadata": {"formats": {"m4a": {"bitrate": 63999}}}}]}}
```

That is the best metadata contract here: per-track URL, size, duration and
bitrate, plus real chapter titles on split items (the Harry Potter record is 199
tracks, `HP1 · CH01 …`). Every track sampled pointed at `archive.org`, so
AudioAZ is an index over IA, not its own file host.

### ipaudio network

Three WordPress sites — `goldenaudiobooks.com` (2,111 posts),
`fulllengthaudiobooks.com` (5,897), `hotaudiobooks.com` (953) — share one
database: the same post id returns the same URLs on all three.

```
GET /wp-json/wp/v2/search?search=<text>&per_page=25&page=<n>   → [{id,title,url}]
GET /wp-json/wp/v2/posts/<id>?_fields=content                 → HTML, <audio> tags
```

`X-WP-Total` gives the count. Use the search route, not `wp/v2/posts?search=`:
the latter returned *Trading in the Zone* for "ready player one".

### AudiobookBay

Search and detail render for a cold curl (`?s=orwell` → 200). The detail page is
the record — `Format: M4B`, `Bitrate: 128 Kbps`, `Size: 265.94 MB`, `Info Hash`
— but there is no file behind it (see Download).

## Download

**Internet Archive — direct HTTP.** `/download/<identifier>/<name>` answers `302`
to `dn711002.ca.archive.org`, then `206`. Observed: a 64 kbps chapter MP3 as
`Content-Range: bytes 0-1023/3130325`, `audio/mpeg`; an uploaded `*.m4b` as
`bytes 0-1023/171943309`, `file` says `ALAC/AAC-LC (.M4A)`. No auth, cookie or
referer, and `Range` is real, so `fetch_to_part` resume works unchanged.

**AudioAZ — direct HTTP via IA.** `tracks[].audio_url` is the download URL; no
token or referer was observed. Check `visibility` and `note` first: the
`animal-farm` record is marked removed for copyright while its track still
resolves. `f.audioaz.com` served covers in every record sampled.

**ipaudio — direct HTTP.** `https://ipaudio.club/wp-content/uploads/GOLN/<Title>/<NN>.mp3`
answered `206`, `Content-Range: bytes 0-2047/36000436`, with curl's default user
agent (no Chrome UA, no referer). Cloudflare is in front but does not challenge a
file fetch. The bytes are 80 kbps 44.1 kHz MP3, ~36 MB per hour, 10–20 parts per
book, no chapter names.

**AudiobookBay — torrent, and the torrent needs a login.** The download row
`/downld0?downfs=…` returns 88 bytes:
`<meta http-equiv='Refresh' content='0; url=/member/login.php?r=…'>`. No
`magnet:` appears anywhere on the page, and "Direct Download" / "Secured
Download" are affiliate gateways (`302 → cyberpour.com`), not files. **This is
the decisive blocker**: best catalogue, zero usable HTTP path.

**Mobilism / MyAnonaMouse / NEPU.** Interactive Cloudflare before the forum is
visible; invite-only tracker; streaming sites behind the same interstitial.

## Protection and limits

- **IA**: nothing observed — no challenge, key or rate-limit response across
  about ten requests, and a documented API that changes less often than any
  scraper here.
- **AudioAZ**: Cloudflare, but a bare `curl` user agent still got
  `200 application/json`, so `wreq` with `Emulation::Chrome136` passes. Part of
  v1 is authenticated (`/v1/books/*`, `/v1/items/*`,
  `/v1/audiobooks/<id>/chapters` → `401`); search and `audiobooks/<slug>` are
  not.
- **ipaudio**: no challenge on files, no auth. The limits are structural — loose
  MP3s, 80 kbps, no chapter titles, no byte size in the search or post payload.
- **Legal**: LibriVox is public domain. IA's `opensource_audio` and
  `truyenaudioarchive` are user uploads and include in-copyright audiobooks —
  `atomic-habits-chuong-123` is a full *Atomic Habits* as VBR MP3. AudioAZ and
  ipaudio sit on the same footing as Libgen: user-initiated, opt-in, no bundled
  catalogue ([extending-acquisition.md](extending-acquisition.md) §7).

## Shortlist

1. **Internet Archive.** Least new code of anything surveyed: one JSON search,
   one JSON record, direct HTTP with real `Range`, no auth, no challenge, and
   both the single-file and multi-file shapes to model against. It is also the
   file host behind AudioAZ, so building it first turns AudioAZ into a metadata
   upgrade instead of a second integration. The catch is catalogue fit:
   LibriVox classics plus user uploads, not "the book the user just searched
   for".
2. **AudioAZ `v1`.** The audiobook-shaped front end: relevance-ranked search,
   durations, covers, and per-track chapter titles with sizes and bitrates in one
   record. Unauthenticated and Cloudflare-passable, and its download path is
   already proven by (1). Worth adding *after* the IA provider; alone it bets on
   a single-operator site with an editorial takedown habit.

Deferred and rejected:

- **ipaudio network** — the only plain-HTTP source of modern bestsellers, and
  cheap (two WP REST calls per book). Deferred because 80 kbps loose MP3s with
  no chapter metadata is a poor fit for a reader-grade library. If "modern
  audiobooks" becomes a product goal this is the source, and the most legally
  exposed one.
- **AudiobookBay** — reject: torrent plus a login for the `.torrent`, no magnet,
  and the app has no torrent client and cannot grow one cheaply on Android.
- **Mobilism, MyAnonaMouse, NEPU** — reject: interactive Cloudflare, invite-only
  registration, or both.

## Contract

Top pick, Internet Archive: two calls, no HTML.

```http
GET /advancedsearch.php
    ?q=mediatype:audio AND (title:("<terms>") OR creator:("<terms>"))
    &fl[]=identifier&fl[]=title&fl[]=creator&fl[]=runtime&fl[]=downloads
    &rows=25&page=1&output=json
→ 200 {"response": {"numFound": n, "docs": [{"identifier": "art_of_war…",
                                                 "title": "…", "creator": "…",
                                                 "runtime": "1:12:14"}]}}

GET /metadata/<identifier>
→ 200 {"metadata": {"title", "creator", "mediatype": "audio"},
       "files": [{"name": "chapter_01.mp3", "format": "64Kbps MP3",
                  "size": "3130325", "length": "06:31", "track": "1"},
                 {"name": "book.m4b", "format": "Audiobook",
                  "size": "171943309"}]}

GET /download/<identifier>/<name>     Range: bytes=<n>-
→ 302 https://dnNNN.<dc>.archive.org/0/items/<identifier>/<name>
→ 206 Partial Content, Accept-Ranges: bytes, Content-Length: <remaining>
```

Map each doc to `md5 = "ia:<identifier>"`, `provider_id = <identifier>`; the
extension is unknown until the record is read, so the row shows "audiobook" and
fills the format lazily. Failover is one retry against the `dnNNN` host from the
last 302; the item's `_archive.torrent` exists but is out of scope. The optional
search, when AudioAZ is enabled, replaces call one and already returns the same
kind of `tracks[]` (Search, above).

## Would need

### `core/src/source.rs`

- `BookFormat` is `Epub | Pdf` (`core/src/models.rs:21`) and `format_for`
  recognises only those (`source.rs:99-110`), so audio cannot land at all. Add
  `M4b | M4a | Mp3` with a SQLite round-trip — a schema version bump.
- A **grouping rule** in `collect_books`: a directory of `NN.mp3` plus a cover is
  *one* book, not sixteen. `ScannedBook` carries one `handle`; it needs
  `parts: Vec<SourceEntry>`. Without this a 199-track item becomes 199 shelf
  rows. A single `.m4b` needs nothing beyond `format_for`.

### `core/src/acquisition/`

- One provider per source, shaped like `MotwProvider`
  (`acquisition/motw.rs:65-131`): `new()`/`with_base()`, `search`,
  `is_result_key`, `cover`. `archive.rs` = advancedsearch + metadata;
  `audioaz.rs` = the v1 pair.
- `LibgenResult` (`acquisition/parse.rs:20-47`) is book-shaped (`pages`,
  `size_text`, `mirrors`). Audio rows need `duration_seconds`, `total_bytes`,
  `narrator`, and `parts: Vec<Part { url, bytes, duration, title }>`, added with
  `#[serde(default)]` as §3.2 already does for `provider`.
- `SearchQuery` needs a media filter (`books | audio | both`); `parse.rs:418`
  drops every non-EPUB/PDF row and would report an audio page as all
  `unsupported_rows`. Audio providers fill `sources: Vec<SourceReport>` and
  leave `health` empty.

### `core/src/download/`

- `resolve` (`download/mod.rs:422`) returns one URL through `ads.php`/`get.php`.
  A multi-part product needs `Resolved::Parts { urls: Vec<PartUrl> }` — one
  queue row, one progress bar, one disk check — not one job per chapter.
- `fetch_to_part` (`download/mod.rs:504`) already does `Range` resume with
  `Accept-Encoding: identity` and a length check, so an IA part drops in once the
  resolver yields the URL; the 302 to `dnNNN` is followed by redirect policy.
- `expected_bytes` must come from the record (`files[].size`, `tracks[].size`),
  because the 302 hides the total from `HEAD`; free-space checks need the sum
  over parts, and timeouts must be per part, not per book.
- IA needs no mirror registry (one host plus a CDN redirect). ipaudio would need
  one — three domains, identical paths and post ids — another reason to defer it.

### Outside acquisition

There is no audio player or audio UI. Landing a 16-file book needs a folder
concept in the library model and playback in the reader; that is larger than the
provider and deserves its own decision.

## Probes (2026-11-29)

The catalogue probes are in the table above; these are the rest.

```
GET https://open-slum.org/status.json
→ generated_at 2026-11-29T06:59:46Z; 7 sites, no audiobook site tracked

GET https://audiobookbay.lu/?s=orwell               → 200, 36,981 bytes
GET …/abss/george-orwell-life-and-legacy-robert-colls/
→ 200; M4B, 128 Kbps, 265.94 MB, Info Hash printed, no magnet
GET https://forum.mobilism.org/viewforum.php?f=124  → 403 "Just a moment…"
GET https://nepu.io/ebooks                          → 403 "Just a moment…"

GET https://archive.org/advancedsearch.php?q=collection:librivoxaudio&output=json
→ numFound 21982; audio_bookspoetry 77149; truyenaudioarchive 41552
GET …/download/…/PrideAndPrejudiceV301-34_librivox.m4b  Range: bytes=0-1023
→ 206, 0-1023/171943309, ISO Media AAC-LC
GET https://archive.org/metadata/atomic-habits-chuong-123
→ 200, opensource_audio, two VBR MP3s (61 MB, 86 MB)

GET https://api.audioaz.com/v1/search?q=orwell&locale=en
→ 200, 50,405 bytes, total 43, 20 items; page=2 and limit=5 accepted
GET <same URL> with a bare curl UA                  → 200
GET …/v1/audiobooks/animal-farm?locale=en
→ 200, 1 track, archive.org/download/openforall_af/full.m4a, 92,186,312 bytes,
  11,280 s, m4a 63,999 bps / opus 48,632 bps
GET …/v1/audiobooks/archive-harry-potter_20240930  → 200, 199 tracks, archive.org
GET …/v1/books/animal-farm                          → 401 Missing Authorization

GET https://goldenaudiobooks.com/wp-json/wp/v2/search?search=ready%20player%20one
→ 200, post 1947; posts/1947?_fields=content → 16 distinct ipaudio.club MP3s
GET https://ipaudio.club/wp-content/uploads/GOLN/Ready%20Player%20One/01.mp3
    Range: bytes=0-2047
→ 206, audio/mpeg, 0-2047/36000436, 80 kbps 44.1 kHz
GET …/wp/v2/posts?per_page=1 → X-WP-Total 5897 (golden 2111, hot 953)
GET https://hotaudiobooks.com/wp-json/wp/v2/posts/70?_fields=content
→ the same ipaudio.club /GOLN/Ready Player One/ URLs
```

### Re-probe (2026-12-01), the page-one path

The markup is unchanged (plain `div.post` rows, `div.postTitle h2 a`,
`Format:`/`Bitrate:`/`File Size:`, `Info Hash:` and the tracker table), but
nginx now rejects a request target that does not start with `/`:

```
GET https://audiobookbay.lu/?s=dune&tt=1   → 200, 35,834 bytes, 9 posts
GET https://audiobookbay.lu?s=dune&tt=1    → 400 Bad Request, 150 bytes
GET …/abss/dune-frank-herbert-2/           → 200; 1.12 GBs M4B; Info Hash
                                             061850ead3eb6f1c5c6d8420211b4bbf2d4ee3e2;
                                             `Bit Rate: 125 kbps`; 10 trackers; no magnet
```

curl and a browser normalise the missing slash; the app's `wreq` client does
not, which is why the provider reported every base as `did not answer`. The
first page is built as `{base}/?s=<term>&tt=1`, and a unit test pins the path.
The site publishes no seeder or leecher count on either page, so a row still
carries none rather than inventing a zero.
