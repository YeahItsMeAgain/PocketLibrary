# Randombook

A Libgen front-end with a clean, unauthenticated JSON API and its own file host.
Technically the cheapest second acquisition source for PocketLibrary.

## Shape

Randombook (`Randombook.org`, also served as `libgen.pw`, `libgen.me`,
`libgen.xyz`) is a Nuxt single-page app over the Libgen catalogue. It indexes
the same md5-keyed files as the Libgen mirrors and adds its own download
servers, so it can both *find* and *serve* items.

Two independent facts make it useful:

1. Its search API returns JSON — no HTML parsing.
2. Its download API can serve a file for an md5 that a classic Libgen mirror
   failed to mint a `get.php` key for. `libgen-mcp` uses it exactly this way: as
   a download fallback, not as a search provider.

## Domains

```
https://Randombook.org     PROTECTED
https://libgen.pw          PROTECTED
https://libgen.me          PROTECTED
https://libgen.xyz         PROTECTED
```

All four are `PROTECTED` in SLUM (DiamWall/Cloudflare in front of the SPA), but
the API under `/api/` answered normally from a plain curl with a Chrome UA. The
protection is on the HTML pages, not the JSON.

## Search

```
GET https://randombook.org/api/search/by-params
      ?query=<text>
      &collection=libgen
```

Response:

```json
{
  "result": {
    "books": [
      {
        "id": "99364982",
        "title": "Orwell oggi Orwell",
        "author": ["Beatrice Battaglia"],
        "year": 2013,
        "language": "ita",
        "fileExtension": "pdf",
        "fileSize": 5797988,
        "description": "…"
      }
    ],
    "total": 6922
  },
  "isError": false
}
```

Observed behaviour:

- **100 rows per response, fixed.** `limit`, `page` and `offset` are accepted and
  ignored; every request returned the same first 100 ids. There is no working
  pagination, so a UI cannot page past the first 100 matches.
- `collection=libgen` is required. Without it the same request returns
  `403 You got banned permanently from this server.` — an aggressive bot
  heuristic aimed at scrapers, not a real ban (a following request with the
  parameter succeeded).
- The record carries **no md5**. That is the one structural mismatch with
  PocketLibrary's model.

Other routes seen in the bundle:

```
GET /api/search/by-id?id=<md5|numeric id>       one record
GET /api/download/links-by-id?id=<numeric id>   fresh mirror list + token URLs
GET /api/download?id=<numeric id>               the file
GET /api/statistics/topic-statistics            counts by topic
```

## Record

Randombook keys an item by a **numeric id**, not md5. But the lookup is
bidirectional in one direction only:

```
GET /api/search/by-id?id=<md5>   → { "result": { "id": "93403864", "title": … } }
GET /api/search/by-id?id=<id>    → the same record, still without md5
```

So md5 → id works, id → md5 does not. A search-first adapter has to carry the
Randombook id alongside the result; a resolver-first adapter is simpler because
it starts from an md5 it already has.

## Download

The API host and the file host are different:

```
GET https://randombook.org/api/download?id=<id>
→ 200 text/html, the Nuxt shell (1,675 bytes) — not the file

GET https://libgen.fyi/api/download?id=<id>
→ 302 Location: https://libgen.download/api/download?id=<id>

GET https://libgen.download/api/download?id=<id>
→ 200 application/octet-stream
   Content-Disposition: attachment; filename="Orwell oggi Orwell.pdf"
   (range request answered 200 with the whole 5.8 MB file, not 206)
```

Notes:

- `HEAD` on the file host returns `405 Allow: GET`; use it only as a liveness
  probe, as `libgen-mcp` does.
- The file host ignores `Range`, so resume cannot rely on it. The queue would
  have to restart or accept a full re-fetch for this source.
- `links-by-id` returns both a `list` of hosts and a `links` array of opaque
  `?l=<token>` URLs. The token route returns `400` even from a browser session
  (verified by `libgen-mcp` on 2026-07-24), so ignore `links` and use the id
  route.
- A file downloaded through this route matched the record's md5 in
  `libgen-mcp`'s testing; the bytes are the same catalogue file.

## Protection and limits

- No auth, no cookies.
- 100-result ceiling per query, no pagination.
- Undocumented 403 heuristic when `collection` is missing; keep the parameter
  and a browser UA.
- Download host does not support range requests.
- The HTML SPA is behind Cloudflare/DiamWall, so a browser-based flow needs a
  challenge solver; the JSON API does not.

## Fit

**Recommended first addition**, in two independent steps:

1. **Resolver** (small): in the download path, when every Libgen mirror fails to
   mint a `get.php`, call `by-id?id=<md5>` → `links-by-id` → `libgen.download`
   and stream from there. No search-model change, no UI change, no new result
   type.
2. **Search provider** (medium): map `by-params` results into the shared result
   model with `md5` empty and a provider id of `randombook:<id>`; carry the id in
   a provider-specific field so the resolver can use it. Dedup still works at
   landing time because the queue's real duplicate check is the content hash.

The 100-result ceiling and missing md5 are the reasons to do (1) before (2).

## Probes (2026-11-28)

```
GET /api/search/by-params?query=orwell&collection=libgen
→ 200, 59,423 bytes, 100 books, total 6922

GET /api/search/by-params?query=orwell
→ 403 "You got banned permanently from this server."

GET /api/search/by-id?id=4bce038054660a9e3ed188e7fc3ae0d0
→ 200, {"result":{"id":"93403864","title":"Orwell's revenge…"}}

GET /api/download/links-by-id?id=99364982
→ 200, list: [freescienceengineering.org, libgen.fyi, libgen.stream, annas-archive.gl]

GET https://libgen.download/api/download?id=99364982  (Range: bytes=0-1023)
→ 200, application/octet-stream, 5,797,988 bytes, PDF 1.6, 15 pages
```
