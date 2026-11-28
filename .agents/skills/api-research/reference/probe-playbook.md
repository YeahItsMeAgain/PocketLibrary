# Probe playbook

Reference for [../SKILL.md](../SKILL.md). Consult when a bundle needs mining, a
response needs classifying, or the probe log needs a shape.

## Where endpoints hide

| Stack tell | Look here |
|---|---|
| `/_nuxt/…` | `entry.*.js`, `main-es-*.js`; constants like `GATEWAY="…"` |
| `__NEXT_DATA__` | `buildId`, `runtimeConfig`, `pageProps` on the HTML page |
| `/_next/static/chunks/…` | page chunk named after the route |
| `window.__RESTAPI__` | the API base is literally in the HTML |
| `data-*` on `<html>`/`<body>` | environment, base URL, version |
| Service worker | `sw.js` → API paths it caches |
| Sourcemaps | `bundle.js.map` → `sourcesContent` with the original code |
| Mobile app | `strings app.apk \| grep -E 'https?://\|/api/'` |
| GraphQL | `/graphql`, `__typename`, `operationName` in the bundle |

Search order inside a bundle: constants, then call sites, then field names.
Field names (`ipfs_cid`, `filesize`, `book_id`) reveal the response shape even
when the serializer is minified.

## Browser header set

Use this once the bare probe is understood; do not add headers one at a time
beyond the ladder.

```
User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0 Safari/537.36
Accept: application/json, text/plain, */*
Accept-Language: en-US,en;q=0.9
Origin: https://<host>
Referer: https://<host>/
```

For a document/page probe, use
`Accept: text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8`.
For a file probe, `Accept: application/pdf,*/*` or `*/*`.

A TLS-impersonating client (PocketLibrary's `wreq` with `Emulation::Chrome136`)
goes further than curl: it matches the TLS/JA3 fingerprint and HTTP/2 settings.
Treat a curl challenge as a lower bound, but never assume impersonation beats a
JavaScript challenge.

## Challenge fingerprints

| Marker | Product | Nature | Passes without JS? |
|---|---|---|---|
| `<title>DDoS-Guard</title>`, `/.well-known/ddos-guard/` | DDoS-Guard | JS challenge | Sometimes, with a good TLS/header fingerprint |
| `<title>Just a moment…</title>`, `cf-chl`, `cf_clearance` | Cloudflare | JS challenge | No |
| `Verify you are human`, `turnstile` | Cloudflare Turnstile | interactive | No |
| `Checking your browser …` | Cloudflare/edge | JS challenge | No |
| `307` + `<center>DiamWall</center>` | DiamWall | edge redirect | No |
| `Вы робот?` / `robot` / `captcha` in a small page | custom | JS check | No |
| `403` + 10–20 byte text (`forbidden`) | app-level gate | header/UA check | Yes, with the right UA |

A `200` can be a challenge. Check the title and body size before trusting it.

## Status matrix

| Status | Content-Type | Read as |
|---|---|---|
| 200 | `application/json` | success; parse |
| 200 | `text/html`, tiny, same title on every path | SPA shell; the route is client-side |
| 200 | `text/html`, challenge marker | anti-bot; classify |
| 200 | `text/css` with JSON body | success; the server lies about type |
| 204 | — | success with no body (common for "nothing changed") |
| 401 | JSON with prose | read it: often the API contract |
| 401/403 | JSON one-liner | auth or key required |
| 403 | HTML challenge | anti-bot |
| 403 | short plain text | UA/header gate |
| 404 | JSON | the router is alive; the path is wrong |
| 404 | HTML | wrong host or app |
| 405 | `Allow: GET` | the route exists; switch method |
| 429 | JSON/HTML | rate limit; read `Retry-After` |
| 5xx | HTML | server-side failure, not your request |

## Download verification

```bash
curl -sS -A "$UA" -H "Referer: $REF" \
     -H "Range: bytes=0-1023" \
     -D headers.txt -o part.bin "$URL"
cat headers.txt
ls -l part.bin
file part.bin
```

Record:

- `200` vs `206`; a `200` to a Range request means ranges are ignored.
- `Content-Length` present? Chunked (`Transfer-Encoding: chunked`) breaks clients
  that require a declared total.
- `Content-Disposition` filename; it is often the only place the real extension
  appears.
- `file` output: does it match the advertised format?
- Retry once without `Referer`/cookies to see which are load-bearing.

## Probe-log template

```markdown
## Probes (YYYY-MM-DD)

```
GET https://host/path?q=…
→ 200 application/json, 59,423 bytes, first 100 rows, total 6922

GET https://host/other
→ 403, 902 bytes, <title>DDoS-Guard</title>
```
```

Keep the command on one line, the arrow line to one fact per comma-separated
item. A reader should be able to paste the command and compare.

## Pitfalls

- **A `200` is not proof.** Challenge pages and SPA shells both return `200`.
- **A `404` JSON is a good sign.** It means the API router answered; the path is
  wrong, not the host.
- **`HEAD` lies.** Many routes answer `405`, `200` with no length, or a different
  status than `GET`. Use it only for liveness.
- **Content-Type lies.** JSON served as `text/css` is common.
- **DNS failures are findings, but local.** A gateway that does not resolve on
  one network may be fine on another; say which network was probed.
- **Geo-blocks look like timeouts.** Record the failure mode, not a guess.
- **One missing parameter can look like a ban.** A `403 "banned"` that disappears
  when a required query parameter is added is a bot heuristic, not a ban.
- **Search APIs often cap silently.** `limit`/`page` accepted and ignored is a
  real result; compare the first id across calls to prove it.
