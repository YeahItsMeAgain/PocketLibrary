# Anna's Archive

The aggregator: Libgen book files, Z-Library records, SciDB paper records, and
its own metadata mirror, behind one search. Its HTML is hard-blocked by
DDoS-Guard, but two JSON routes answer normally — one of which is a documented
member API.

## Shape

Anna's Archive indexes several catalogues and re-serves the files through its
own fast-download servers or IPFS. A record is keyed by **md5** for books and by
**DOI** for papers; the same md5 that Libgen uses identifies the same file.

Consequences for PocketLibrary:

- It is a superset of Libgen, so a provider here can replace Libgen search and
  still return md5-keyed rows.
- Its paper side (`/scidb/<doi>`) overlaps Sci-Hub.
- Its download path is not `ads.php`/`get.php`; it is either the member JSON API
  or an IPFS CID scraped from the record page.

## Domains

```
https://annas-archive.gl      core, PROTECTED (DDoS-Guard)
https://annas-archive.pk      PROTECTED
https://annas-archive.gd      PROTECTED (homepage 200, inner pages 403)
https://annas-archive.li      alternate, 27 KB page, no ordinary search UI
https://software.annas-archive.gl  PROTECTED
https://yqrii5.org            UP  — fast download server
https://wbsg8v.xyz            UP  — fast download server
```

The download servers are separate hosts; a `download_url` returned by the API
points at one of them and expires.

## Search

```
GET /search?q=<text>
```

HTML only. With a Chrome UA it returns `403` and a DDoS-Guard JavaScript
challenge (`/.well-known/ddos-guard/js-challenge/view.js`). There is no
documented JSON search endpoint; `/dyn/api/search`, `/dyn/api/search.json` and
`/dyn/api/md5/<md5>` are all `404`.

So a search adapter needs either a browser that executes the challenge, or a
different catalogue (Randombook, Libgen, Memory of the World) with Anna's used
only for downloads.

## Record

```
GET /md5/<md5>            book record        → 403 DDoS-Guard
GET /scidb/<doi>          paper record       → 403 DDoS-Guard
GET /fast_download/<md5>/<path_index>/<domain_index>
```

The record page is where the IPFS CID lives. `libgen-mcp` scans the page for
`bafy…` (CIDv1) and `Qm…` (CIDv0) and fetches from a public gateway
(`dweb.link`, `w3s.link`, `ipfs.io`, `gateway.pinata.cloud`). That path is only
reachable with a browser-grade client today.

Metadata-only counts are available without auth:

```
GET /dyn/md5/inline_info/<md5>
→ 200 text/css (sic)
{"reports_count":0,"comments_count":0,"lists_count":1,
 "downloads_total":15,"great_quality_count":0}
```

## Download

### Member JSON API (documented, stable)

```
GET /dyn/api/fast_download.json
      ?md5=<md5>
      &key=<account secret key>
      &path_index=<n>       optional, default 0
      &domain_index=<n>     optional, default 0
```

The 401 body is the contract:

```
This API is intended as a stable JSON API for getting fast download files as a member.
A successful request will return status code 200 or 204, a `download_url` field and
`account_fast_download_info`.
Bad responses use different status codes, a `download_url` set to `null`, and an
`error` field with string description.
Accepted query parameters:
- `md5` (required): the md5 string of the requested file.
- `key` (required): the secret key for your account (which must have membership).
- `path_index` (optional): Integer, 0 or larger, indicating the collection …
- `domain_index` (optional): Integer, 0 or larger, indicating the download server …
These parameters correspond to the fast download page like this:
/fast_download/{md5}/{path_index}/{domain_index}
```

Observed without a valid key:

```
GET /dyn/api/fast_download.json?md5=<md5>&key=invalid
→ 401, {"download_url": null, "error": "Invalid secret key", …contract…}
```

The route answered from a host whose HTML pages are DDoS-Guarded, so the
challenge is path-scoped. This is the cleanest way into Anna's from a native
client: the user pastes their account key, and the app gets a direct
`download_url` with no HTML parsing.

`account_fast_download_info` carries the daily quota and whether the account may
use the fast servers. Treat a quota-exhausted response as retryable tomorrow, not
as a mirror failure.

### IPFS (no account)

The record page publishes an IPFS CID for most files. Fetch through a public
gateway:

```
https://<gateway>/ipfs/<cid>
```

No auth, but the gateways rate-limit and the CID must be scraped from an
HTML page that is behind DDoS-Guard. Only worth it if a browser-capable client
is already in the app.

## Protection and limits

- DDoS-Guard JavaScript challenge on every HTML path.
- `/dyn/api/*` and `/dyn/md5/inline_info/*` are reachable without a browser.
- Fast downloads require a **paid membership** and its secret key; non-members
  use Anna's slower download routes instead.
- Download URLs are short-lived; re-request rather than persist them.
- Search is not available as JSON, so Anna's is a download backend more than a
  search backend.

## Fit

**Medium effort, high value.** Two viable shapes:

1. **Download-only backend.** Keep Libgen/Randombook for search; when the user
   has configured an Anna's key, resolve an md5 through
   `/dyn/api/fast_download.json` before trying Libgen mirrors. This adds a
   settings field (secret key, stored in the app's secure storage, never in the
   repo) and one resolver branch. It also fixes the common "all mirrors failed"
   case.
2. **Full provider.** Requires a browser-grade search fetch (challenge solver)
   plus the key. Not worth it before (1).

The result model needs nothing new: Anna's book records are md5-keyed, EPUB/PDF,
with the same title/author/year fields. The resolver is the only new code.

## Probes (2026-11-28)

```
GET https://annas-archive.gd/
→ 200, 178,795 bytes (homepage renders)

GET https://annas-archive.gd/search?q=orwell
→ 403, 902 bytes, <title>DDoS-Guard</title>

GET https://annas-archive.gd/md5/0123456789abcdef0123456789abcdef
→ 403 DDoS-Guard

GET https://annas-archive.gd/scidb/10.1038/nature12373
→ 403 DDoS-Guard

GET https://annas-archive.gd/dyn/api/fast_download.json?md5=<md5>&key=invalid
→ 401 text/json, 1,083 bytes, self-describing contract

GET https://annas-archive.gd/dyn/md5/inline_info/<md5>
→ 200 text/css, {"reports_count":0,…,"downloads_total":15}
```
