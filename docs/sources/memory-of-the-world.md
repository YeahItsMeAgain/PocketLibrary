# Memory of the World

A set of curated Calibre libraries with an unauthenticated JSON API and direct
file URLs. Small catalogue, almost no integration cost.

## Shape

`library.memoryoftheworld.org` fronts several librarian-run Calibre libraries
(each book records a `librarian` and a `library_uuid`). It is not a shadow
mirror of Libgen: the catalogue is curated, ~180k books at the time of probing,
heavy on scanned and tailored PDFs, with EPUB where a librarian produced one.

SLUM marks the domain `UP`; no protection was observed on either the API or the
file path.

## Domains

```
https://library.memoryoftheworld.org    UP
```

Caddy in front, HTTP/2 and HTTP/3. The old `memoryoftheworld.org` site is
separate; the API lives on the `library.` host.

## Search

```
GET /search/<field>/<term>?offset=<n>&limit=<n>
```

`<field>` is one of:

```
title   author   tag   abstract   description   all
```

Any other value returns `400` with the list in the body — a self-documenting
error worth relying on:

```
unknown search field "books"
(valid: title, author, tag, abstract, description, all)
```

Response:

```json
{
  "_items": [
    {
      "_id": "ab62adbf-747f-5a91-8e51-806ff002b56e",
      "title": "Teresita",
      "authors": ["William Curry Holden"],
      "tags": ["Biography & Autobiography", "General", "…"],
      "publisher": "Stemmer House Publishers",
      "series": "",
      "pubdate": "1978-11-15T06:00:00Z",
      "languages": ["en"],
      "librarian": "PoisonOak",
      "library_uuid": "cbfaa9a1-…",
      "baseurl": "/files/poisonoak",
      "library_url": "/files/poisonoak/",
      "cover_url": "William Curry Holden/Teresita (849)/cover.jpg",
      "identifiers": { … },
      "abstract": "<div>…</div>",
      "formats": [
        {
          "format": "pdf",
          "dir_path": "William Curry Holden/Teresita (849)/",
          "file_name": "Teresita - William Curry Holden.pdf",
          "size": 13004217
        }
      ]
    }
  ],
  "_meta": { "total": 45, "page": 1, "max_results": 48 },
  "_links": {
    "self": { "href": "/search/titles/orwell" },
    "last": { "href": "/search/titles/orwell?offset=0&limit=48" }
  }
}
```

Pagination is `offset` + `limit`, not `page`:

- `offset=12&limit=12` → `_meta.page: 2`, 12 items.
- `offset` past `total` → `_items: []`, which is a normal end of list.

Also useful:

```
GET /books?limit=<n>&offset=<n>   the whole catalogue, paged
GET /librarians?limit=<n>         librarian names + uuids
```

There is no separate record endpoint (`/api/book/<uuid>` and `/book/<uuid>` are
404/403); the search item is the record.

## Record and download

A file is addressed by the combination the item prints:

```
{library_url}{dir_path}{file_name}
```

for example

```
/files/poisonoak/William Curry Holden/Teresita (849)/Teresita - William Curry Holden.pdf
```

Percent-encode each path segment (spaces, parentheses). The `cover_url` is
relative to `{library_url}{dir_path}`.

**User agent matters.** The same URL returns:

| Request | Result |
|---|---|
| `User-Agent: Mozilla/5.0` | `403 forbidden` (10 bytes) |
| `Mozilla/5.0` + `Accept: application/pdf` | `403 forbidden` |
| `Mozilla/5.0` + `Referer` | `403 forbidden` |
| Full Chrome 136 UA + `Accept: application/pdf` | `200 application/pdf`, 13,004,217 bytes |

So the server checks the UA shape, not just for a non-empty UA. PocketLibrary's
`wreq` Chrome 136 emulation should pass as-is, but a plain `reqwest` client with
a short UA will not.

There is no Range evidence either way; the site's own instructions push bulk
downloads through `wget -c` / `aria2c`, which implies ranges are supported.

## Protection and limits

- No auth, no cookies, no API key.
- ~180k books, far smaller than Libgen; the value is curated scans and PDFs that
  Libgen lacks.
- Downloaded files are large scans (13 MB for one 1978 book); the queue's size
  display and disk checks matter.
- The web UI offers bulk lists of up to 1000 books for `wget`/`aria2c`. A
  provider could expose the same list, but batch downloading is out of scope for
  the app's two-at-a-time queue.

## Fit

**Cheap supplement.** One JSON search route, one JSON list route, direct file
URLs, no auth, no challenge. The adapter cost is mostly mapping fields:

| App field | Source |
|---|---|
| `md5` | synthetic: `motw:<uuid>` (the queue only needs a stable key) |
| `title`, `authors`, `publisher`, `year`, `language` | item fields |
| `size_bytes` | `formats[].size` |
| `extension` | `formats[].format` |
| `cover_url` | `{library_url}{dir_path}{cover_url}` |
| download URL | `{library_url}{dir_path}{file_name}` |
| `source` | `library.memoryoftheworld.org` |

Because the download URL is a direct file, the queue needs a resolver branch
that recognises it as a stream (no `ads.php`/`get.php` walk). The existing
`fetch_to_part` can consume it unchanged.

## Probes (2026-11-28)

```
GET /books?limit=2
→ 200 application/json, _meta.total 180328

GET /search/titles/orwell
→ 200, 154,458 bytes, _meta.total 45, first "Orwell on Truth"

GET /search/books/x
→ 400 "unknown search field "books" (valid: title, author, tag, abstract, description, all)"

GET /search/titles/orwell?offset=12&limit=12
→ 200, _meta.page 2, 12 items

GET /files/poisonoak/…/Teresita - William Curry Holden.pdf
   Chrome 136 UA + Accept: application/pdf
→ 200 application/pdf, 13,004,217 bytes
```
