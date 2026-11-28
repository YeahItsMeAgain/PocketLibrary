# WeLib

An Anna's-Archive-stack aggregator with a very large advertised catalogue (43M
books, 98M papers) and an interactive Cloudflare challenge on the paths that
matter. Defer.

## Shape

WeLib reuses the Anna's Archive software: the same `/md5/<hash>` record shape,
the same `/auto_download/<hash>/<path_index>/<domain_index>` fast-download route,
and the same aggregated catalogue. It is effectively a second front-end over the
same data, not a new corpus.

The site advertises a one-time 30-second browser check per session, lifted for
donors. That check is the whole integration problem.

## Domains

```
https://welib.org      PROTECTED (Cloudflare)
```

SLUM shows `PROTECTED`; the homepage itself renders, so the status reflects the
protected inner paths.

## Search

```
GET /search?q=<text>
→ 403, 5,598 bytes, <title>Just a moment…</title>
```

An interactive Cloudflare interstitial, not a header check. `wreq` TLS
impersonation does not pass it; only a JavaScript-capable client that solves the
challenge does.

## Record

```
GET /md5/<hash>
→ 200, 127,786 bytes
   <title>Verify you are human by completing the action below. - WeLib</title>
```

A 200 with an interactive challenge page rather than a 403 — status-code-only
health checks would misread this as healthy content. Any scraper must detect the
challenge by title/marker, as PocketLibrary already does for Libgen
(`challenge_markers`).

## Download

Anna's-stack routes (documented by the Anna's Archive codebase, not verified past
the challenge here):

```
GET /auto_download/<hash>/<path_index>/<domain_index>
GET /fast_download/<hash>/<path_index>/<domain_index>
```

`/dyn/api/fast_download.json` on WeLib is **not** the Anna's member API: it
returned a 500 HTML error page, so the JSON shortcut that works on Anna's does
not work here.

## Protection and limits

- Interactive Cloudflare challenge on search and record pages.
- No JSON API reachable without passing the challenge.
- Same catalogue as Anna's Archive, so there is no unique content to justify the
  effort.
- The 30-second check is per session; a browser-based client could pay it once,
  but the app has no browser engine for acquisition and adding one is a large
  change.

## Fit

**Not now.** There is nothing here that Anna's Archive does not provide with a
member key, and Anna's at least exposes JSON routes that bypass the HTML
challenge. Revisit only if the app gains a WebView-based challenge solver, and
even then Anna's is the better first target.

## Probes (2026-11-28)

```
GET https://welib.org/
→ 200, 436,658 bytes, "WeLib - 43 million books, 98 million papers…"

GET https://welib.org/search?q=orwell
→ 403, 5,598 bytes, Cloudflare "Just a moment…"

GET https://welib.org/md5/0123456789abcdef0123456789abcdef
→ 200, 127,786 bytes, "Verify you are human…" challenge

GET https://welib.org/dyn/api/fast_download.json?md5=…&key=x
→ 500, HTML error page
```
