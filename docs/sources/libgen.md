# Library Genesis

The catalogue PocketLibrary already talks to. This doc records the surface the
app depends on so a second provider can be compared against it, and so the
mirror assumptions are written down somewhere other than the code.

## Shape

Libgen is a set of mirror hosts serving the same LG+ search application over a
MySQL catalogue of book files (EPUB, PDF, MOBI, DJVU, …) and, separately, a
metadata database. It is the primary source Anna's Archive indexes and the
backend Randombook wraps.

## Domains

Compiled into the app (`core/src/acquisition/mirror.rs`):

```
https://libgen.li
https://libgen.bz
https://libgen.vg
https://libgen.la
https://libgen.gl
```

SLUM status at 2026-11-28: `.li` and `.vg` `UP`, `.bz` `DEGRADED`, `.gl` and
`.la` `PROTECTED` behind Cloudflare. The app treats SLUM as an ordering hint
only and never gates a search on it (`mirror.rs:192-212`).

## Search

```
GET {mirror}/index.php
      ?req=<terms>
      &columns[]=t&columns[]=a&columns[]=p&columns[]=i
      &topics[]=l&topics[]=f&topics[]=r
      &res=25
      &page=<n>          # omitted on page 1
      &covers=on
```

Built by `search_url` (`core/src/acquisition/parse.rs:232-296`). Special cases:

- `md5:<hex>` plus `gmode=1` for a direct md5 lookup.
- A bare ISBN with `columns[]=i`.
- Free text goes into `req` and is matched against title and author columns;
  there is no phrase quoting.

The response is an HTML page whose results sit in `#tablelibgen`. With
`covers=on` each row grows a leading cover cell (10 cells instead of 9), and the
mirror prints its own jacket URL; without it the app would have to guess the
cover path from the topic badge and md5.

Each file row carries:

| Field | Source in the row |
|---|---|
| `md5` | the `ads.php?md5=` link |
| `title`, `authors`, `publisher`, `year`, `language`, `pages` | columns |
| `size_text` / `size_bytes` | printed size, plus a rounded estimate |
| `extension` | file extension |
| `file_id` | numeric mirror id, when printed |
| `cover_url` | the cover cell, or a badge-derived path |
| `source` | the mirror host that answered |
| `mirrors` | `ads.php` links expanded across the compiled mirrors for the same md5 |

Rows whose extension is not EPUB or PDF are counted in `unsupported_rows` and
dropped; this is a normal result, not an error.

### Relevance

LG+ has no relevance order. `req=Dune` returns every row that contains the word
in the database's own sequence, so the first page opens on French and Italian
translations and on unrelated books such as *Phra Ajaan Dune Atulo*. No
`order=` value changes that: `order=title`, `order=year` and `order=f_id` only
choose a column, and the SQL `order` field has no relevance mode.

The app therefore resolves a text search in two steps:

1. `https://openlibrary.org/search.json?title=<title>&author=<author>` (or
   `q=<text>` for the basic box) returns the ranked work and its edition
   `isbn` list. The exact folded title wins over a higher-ranked sequel or
   adaptation.
2. One LG+ request carries up to 50 of those ISBNs as OR terms:
   `index.php?req=<isbn1>|<isbn2>|…&columns[]=i`. LG+ answers with the files of
   those editions, and the rows are then ranked and filtered client-side as
   usual.

Probes on 2026-11-29 found the `|` form works: 50 ISBNs answered in about a
second, 64 still answered, 70 timed out and 100 returned zero, so 50 is the
cap. If Open Library is unreachable or the batch has no files, the desk falls
back to `req=<text>&columns[]=t&columns[]=a`. ISBN, md5 and publisher searches
skip the index because they are already precise.

## Record

There is no JSON record API in the app's path. A row is addressed by its **md5**.
The mirror also accepts `index.php?req=md5:<md5>&gmode=1`, and the record page is
`/ads.php?md5=<md5>`.

Anna's Archive and Randombook both expose md5-keyed lookups that resolve to the
same catalogue, which is what makes md5 a useful cross-source key.

## Download

```
GET {mirror}/ads.php?md5=<md5>      → HTML containing a get.php link, or a 302
GET {mirror}/get.php?md5=<md5>&key=<token>
                                    → 302 to the CDN file
GET {cdn}                           → the bytes, Range supported
```

The app's resolver (`core/src/download.rs:414-494`) walks up to five hops on the
ads page, takes the `get.php` link from the HTML or the `Location` header, then
follows `get.php` for up to three hops. `401/403/404/410/416` on `get.php` is
treated as an expired key (`DownloadExpiredKey`), not a hard failure: the queue
re-mints the key once per mirror and retries.

The file request uses a separate HTTP/1.1 client with `Range` for resume,
`Accept-Encoding: identity`, a 12 s first-byte timeout and a 30 s stall timeout.

## Protection and limits

- Cloudflare in front of `.gl` and `.la`; the app's Chrome 136 TLS emulation
  passes some of these, and the health registry demotes a host that serves a
  challenge page (`ParseOutcome::Challenge`).
- Five mirrors, two passes per download, exponential cooldown after two
  consecutive transient failures (15 s → 300 s).
- 25 results per page, no server-side phrase search, no author-only browse.
- Search results include non-book rows (comics, magazines, standards); the app
  keeps EPUB/PDF only.

## Fit

Already integrated. It is the reference implementation for the provider seam
described in [extending-acquisition.md](extending-acquisition.md): HTML
scraping, md5-keyed identity, `ads.php` → `get.php` download.

## Probes (2026-11-28)

```
GET https://libgen.li/index.php?req=orwell&columns[]=t&columns[]=a
    &topics[]=l&topics[]=f&topics[]=r&res=25&covers=on
→ 200, 106,690 bytes, 24 distinct md5 links in #tablelibgen
```

The `.li` mirror answered normally with a Chrome UA; `.gl` and `.la` are the
ones SLUM marks `PROTECTED`.
