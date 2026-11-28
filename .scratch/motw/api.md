# Memory of the World — API recon (2026-11-28)

Probes were a handful of ordinary `curl` requests against
`https://library.memoryoftheworld.org`, with the honest header

```
User-Agent: PocketLibrary/0.1.24 (+https://github.com/YeahItsMeAgain/PocketLibrary)
```

No crawling, no bulk enumeration, no challenge solving. The site's
`robots.txt` is `Disallow: /`, so this integration is a **user-initiated API**:
one search per user action, one file per user download, responses cached for
minutes, and no background prefetch or catalogue walk.

## Endpoints confirmed

| Purpose | Request | Result |
|---|---|---|
| Search | `GET /search/<field>/<term>?offset=<n>&limit=<n>` | `200 application/json` |
| Whole catalogue (unused) | `GET /books?limit=<n>&offset=<n>` | `200 application/json` |
| Cover | `GET {library_url}{dir_path}cover.jpg` | `200 image/jpeg`, 147,438 bytes for the probe |
| Book file | `GET {library_url}{dir_path}{file_name}` | `200`/`206`, `application/epub+zip` or `application/pdf` |

`<field>` is one of `title`, `author`, `tag`, `abstract`, `description`, `all`.
`title`/`author` are also accepted in singular form (both returned the same
page in the probe). `identifier`, `isbn` and `books` are rejected with `400`
and a self-documenting body:

```
unknown search field "identifier" (valid: title, author, tag, abstract, description, all)
```

`limit` is not validated upward (`limit=1000` returned the full 45-row query);
the provider asks for 25 rows to match Libgen's page size.

### Search response

```json
{
  "_items": [
    {
      "_id": "7874cd8b-de8b-5995-a622-7c3970bd4d2c",
      "title": "Orwell on Truth",
      "authors": ["George Orwell"],
      "publisher": "Houghton Mifflin Harcourt",
      "series": "",
      "pubdate": "2018-04-03T05:00:00Z",
      "languages": ["eng"],
      "librarian": "Calamitous Annunciation",
      "library_uuid": "3693fec5-…",
      "baseurl": "/files/calamitousannunciation",
      "library_url": "/files/calamitousannunciation/",
      "cover_url": "George Orwell/Orwell on Truth (3571)/cover.jpg",
      "identifiers": [{ "scheme": "isbn", "code": "9781328508713" }],
      "formats": [
        {
          "format": "epub",
          "dir_path": "George Orwell/Orwell on Truth (3571)/",
          "file_name": "Orwell on Truth - George Orwell.epub",
          "size": 4931799
        }
      ]
    }
  ],
  "_meta": { "total": 45, "page": 1, "max_results": 25 },
  "_links": {
    "self": { "href": "/search/title/orwell" },
    "next": { "href": "/search/title/orwell?offset=25&limit=25" }
  }
}
```

Observed shape notes:

- **Zero results are `_items: null`, not `[]`** (e.g.
  `/search/titles/zzzzqqqxx`). The parser accepts both.
- `identifiers` is sometimes a list, sometimes `null`, never (in the probe) the
  object shape the older source note showed. It is not used by the provider.
- `publisher` and `series` can be absent or `""`; `formats` can contain
  `pdf`, `epub` and `azw3`. The app maps **EPUB and PDF only**; other formats are
  counted as unsupported and skipped, since the reader cannot open them.
- `pubdate` is ISO-8601 with a time; the provider takes the four-digit year.
- `languages` are ISO 639-2/B codes (`eng`). The provider maps the common ones
  to display names so the existing language filter matches.
- A book may carry several formats; each supported format becomes its own
  result row (`motw:<uuid>:<format>`), so the queue key stays unique.
- `_meta.total` is the source's exact count for the query; pagination is
  `offset`/`limit`, and an offset past the end is a normal empty page.

## Direct files and covers

The file URL is `{library_url}{dir_path}{file_name}`, each path segment
percent-encoded. The cover URL is `{library_url}{dir_path}{cover_url}` (the
`cover_url` field is already relative to the book's directory).

`Range: bytes=0-0` returned `206` with `content-range: bytes 0-0/4931799`, so
the queue's existing resume path works on these files.

A cover was `image/jpeg`, 147,438 bytes; the source note's 31–110 KB range is
plausible for the thumbnails the UI actually asks for, but this probe got a
full jacket. The cover gate therefore screens dimensions as usual.

## User-Agent

The earlier source note said a short UA is refused. That is still true for the
literal shape it tested, and it is narrower than "only Chrome":

| UA | File result |
|---|---|
| `Mozilla/5.0` | `403 forbidden` (10 bytes) |
| `curl/8.5.0` | `206` |
| `PocketLibrary/0.1.24 (+https://…)` | `206` |
| full Chrome 136 UA | `206` |

So the provider sends its honest UA and does not impersonate. The existing
download queue's file client (a plain `wreq` UA) is not the blocked shape, and
the resolver's page client (Chrome emulation) is not needed for MOTW.

## What is not available

- No identifier/ISBN/OCLC/LCCN lookup route: `all` matches text fields only,
  and `search/all/<isbn>` returned zero for an ISBN present in the record.
  The provider therefore skips MOTW for ISBN- and MD5-only searches.
- No separate record endpoint (the search item is the record).
- No JSON error body: `400`/`5xx` are `text/plain` or HTML.

## Policy used by the provider

- Off by default; the user enables it in Settings → Sources.
- One request per user search page, 25 rows, no prefetch.
- Sequential requests with a 250 ms gap and a single-flight gate.
- Successful pages cached for 5 minutes; a failure cools the source down for
  30 seconds instead of retrying on every keystroke.
- Failures are typed and never fail a Libgen search; the merged page carries a
  per-source report.
- Covers are fetched only on demand for the row the user opens.
