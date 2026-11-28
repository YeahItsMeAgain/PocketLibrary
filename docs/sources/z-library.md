# Z-Library

The largest book catalogue of the set, reachable only through an unofficial
"eAPI" that now demands an account. Every host is behind a challenge.

## Shape

Z-Library runs its own catalogue (not Libgen's) with a large Russian- and
English-language collection, EPUB/PDF/MOBI, and a book-detail page per item.
Clients talk to an internal JSON API called **eAPI**; there is no public API
contract and no API key — auth is a logged-in session cookie.

This is the least attractive source for a native client: it needs stored
credentials, a session, a daily quota, and it still sits behind bot protection.

## Domains

```
https://z-lib.sk           core, PROTECTED (DiamWall)
https://z-library.sk       PROTECTED (DiamWall)
https://1lib.sk            PROTECTED
https://z-lib.gl           PROTECTED (Cloudflare)
https://z-lib.gd           PROTECTED (Cloudflare)
https://go-to-library.sk   PROTECTED
https://library-access.sk  PROTECTED
```

SLUM marks all of them `PROTECTED`. In addition, Z-Library issues **personal
domains** to logged-in users; those may be less challenged than the public front
doors, which is why some clients ask for the domain as part of login.

## Search

Community-documented eAPI (not verified end to end here; see Probes for what was
verified):

```
POST https://<host>/eapi/book/search
Content-Type: application/x-www-form-urlencoded

message=<text>&limit=<1-50>&page=<n>
&yearFrom=<yyyy>&yearTo=<yyyy>
&languages[]=english&extensions[]=epub
```

Response shape used by clients:

```json
{
  "success": 1,
  "books": [
    {
      "id": "1234567",
      "title": "…",
      "author": "…",
      "year": "2013",
      "language": "english",
      "extension": "epub",
      "filesize": 888664,
      "hash": "<download hash>",
      "cover": "…"
    }
  ],
  "pagination": { "total": 42, "limit": 50, "page": 1 }
}
```

`hash` plus `id` is the download key. There is no md5; dedup would rely on the
landing-time content hash.

## Auth

```
POST https://<host>/eapi/user/login
Content-Type: application/x-www-form-urlencoded

email=<email>&password=<password>
```

A successful login returns the user object and sets two cookies that every later
call needs:

```
remix_userid=<id>
remix_userkey=<key>
```

The eAPI also exposes `/eapi/user/profile`, `/eapi/user/downloads` and the
download-quota info; clients read the limit from the profile before queueing.
There is no OAuth and no token refresh: when the cookies expire, the user logs
in again.

## Download

Community-documented:

```
GET /eapi/book/<id>/<hash>/file      → the bytes (session cookies required)
GET /dl/<id>/<hash>                  → HTML page / redirect to the file
```

Quota is enforced per account per day (free accounts are limited; donations raise
it). A quota-exhausted response is a normal, expected state, not a mirror
failure, and must not put the host into cooldown.

## Protection and limits

Verified on 2026-11-28:

```
GET https://z-library.sk/eapi/book/search
→ 307, 167 bytes, "307 Temporary Redirect" + DiamWall

GET https://z-lib.gd/                     → 503 "Checking your browser …"
GET https://z-lib.gd/eapi/info/domain     → 404 JSON {"success":0,"error":"Requested page not found"}
GET https://z-lib.gd/eapi/book/search     → 400 JSON {"success":0,"error":"Access denied"}
```

The JSON router exists on `.gd` (a JSON 404, not an HTML challenge), but
unauthenticated search is refused. `.sk` is DiamWall at the edge.

Also:

- Interactive Cloudflare challenge on `.gl`/`.gd` HTML.
- Daily download quota.
- Credentials must be stored; PocketLibrary currently stores none and has no
  account model.
- The API is unofficial and changes without notice; clients break regularly.

## Fit

**High effort; not recommended as an early step.** It is the only way to reach
Z-Library's catalogue, but it forces three things the app deliberately avoids:
an account, stored secrets, and a quota state machine.

If it is pursued, the clean shape is:

- A settings screen that logs in once and stores `remix_userid` /
  `remix_userkey` in the platform keystore (never in the SQLite database or the
  repo).
- A provider that maps eAPI rows to the shared result type with `md5` empty and
  a provider id `zlibrary:<id>:<hash>`.
- A resolver branch for `/eapi/book/<id>/<hash>/file` with cookies and a
  quota-aware error variant (`QuotaExhausted`, retry after reset) distinct from
  `AllMirrorsFailed`.

Until then, Randombook and Memory of the World cover the "more books" need with
no account.

## Probes (2026-11-28)

```
GET  https://z-library.sk/eapi/book/search   → 307 DiamWall
GET  https://z-lib.gd/                       → 503 "Checking your browser …"
GET  https://z-lib.gd/eapi/info/domain       → 404 JSON (router alive)
POST https://z-lib.gd/eapi/book/search       → 400 {"success":0,"error":"Access denied"}
GET  https://1lib.sk/                        → no response (DNS/connection)
```

The login and download routes are from community clients, not verified here;
treat them as a starting point to re-check against a real session before
building on them.
