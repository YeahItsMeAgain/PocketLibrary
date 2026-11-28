# Source discovery and full SLUM catalogue feasibility

Status: implemented and measured, 2026-11-28. Branch `feat/source-discovery`.
Scope: make Libgen domains discoverable from SLUM, and test every domain SLUM
lists as a possible ebook source.

Measurement window: 2026-11-28 ~17:25–18:10 UTC, one Linux host, sequential
requests with 0.8–2 s between them. No challenge was solved or bypassed. Tools:
plain Python `requests` with a descriptive User-Agent, `curl`, and a plain
headless Chromium (Playwright, no stealth plugins) only where the site is a
JavaScript shell. No curl-impersonate, no `agentcloak`/`CloakBrowser`/
`httpcloak`, no proxies, no CAPTCHA solving.

---

## 1. What SLUM actually exposes

### 1.1 The machine-readable feed

`GET https://open-slum.org/status.json` is a real JSON snapshot, not HTML:

- `200 application/json`, **25,490 bytes** on 2026-11-28.
- `etag: "5a838736…"`, `last-modified`, `cache-control: max-age=10`.
- Top level: `generated_at`, `instance_label`, `sites[]`.
- Each site: `id` (`annas`, `libgen`, `zlibrary`, `scihub`, `Randombook`,
  `other`), `name`, `health`, `domains[]`.
- Each domain: `url`, `status`, `display_status`, `role`, `collecting`,
  `last_check { timestamp, http_status, latency_ms, body_contains_pass,
  protection_type }`, plus lifetime `coverage`.

`generated_at` was 17:25:44 when fetched at 17:26:33, i.e. ~49 s old. SLUM checks
each domain once a minute and rebuilds the snapshot every ~3 minutes. The
`status` value is a 5-minute bucket (`UP` = 0 failures, `DEGRADED` = 1,
`DOWN` = 2+), not the last raw check. Treat it as a hint that is 1–4 minutes
stale.

It is also **beta**. SLUM is a FlatMonitor deployment; that project's README
warns that output formats may change without notice, and `status.json` has no
schema version. The parser must tolerate unknown fields and fall back to the
compiled list on any shape change.

`https://open-slum.org/robots.txt` is `User-agent: * / Allow: /`. Conditional
GET plus a 6-hour TTL is well inside normal use; we do not poll.

### 1.2 The HTML pages

Index: `https://open-slum.org/` (95 KB). It links exactly six per-site pages:

| page | domains |
|---|---|
| `libgen.html` | 5 |
| `annas.html` | 6 |
| `zlibrary.html` | 7 |
| `scihub.html` | 6 |
| `Randombook.html` | 4 |
| `other.html` | 4 |
| **total** | **32** |

Each site page is server-rendered from the same data. Every domain is a
`<div class="card" id="<domain-id>">` containing:

- `<a class="card-title" href="https://…">` — the only external mirror URL;
- `<span class="status-badge up|protected|down">UP|PROTECTED|DOWN</span>`;
- expected vs actual check details (`Status`, `Latency`, `Content verified`,
  `Coverage`, certificate expiry);
- a 24-point timeline with `data-status`, `data-http-status`, `data-latency`;
- a log link `data-log-path="logs/<group>/<name>.log"` and an
  `data-archive-links` JSON array of monthly archives (2026-07 … 2026-11).

There are **no additional mirrors** hidden in the detail pages beyond the 32
listed domains; the only extra machine-readable artefacts are the per-domain
CSV logs and their monthly archives. The HTML adds timelines, not domains.

**Conclusion:** use `status.json` for runtime discovery. The HTML is a human
view of the same data and would add parser fragility for no new information.
Fixtures retain one real snapshot from each shape (with and without a `DOWN`
domain) plus a deliberately changed-markup file.

### 1.3 Current catalogue and statuses (2026-11-28 17:25 UTC)

| group | n | UP | PROTECTED | DOWN |
|---|---:|---:|---:|---:|
| Library Genesis | 5 | 2 (`bz`, `vg`) | 2 (`gl`, `la`) | 1 (`li`) |
| Anna's Archive | 6 | 2 (download hosts `yqrii5.org`, `wbsg8v.xyz`) | 4 | 0 |
| Z-Library | 7 | 0 | 7 | 0 |
| Sci-Hub | 6 | 0 | 6 | 0 |
| Randombook | 4 | 0 | 4 | 0 |
| Other | 4 | 2 (`liber3`, `motw`) | 2 (`welib`, `fmhy`) | 0 |
| **total** | **32** | **6** | **25** | **1** |

The status is a homepage/content check from one US-East vantage. It is not a
capability check, and the probes below show several false labels in both
directions.

---

## 2. Discovery module

Files:

- `core/src/acquisition/discovery.rs` — snapshot parser, validation, cache,
  status view.
- `core/src/acquisition/mirror.rs` — compiled fallback, health registry,
  ordering; SLUM-specific code removed.
- `core/src/acquisition/mod.rs` — fetch, merge, background refresh, diagnostics.
- `core/src/acquisition/cover.rs` — covers now use the merged candidate list,
  so a discovered mirror can serve a jacket too.

### 2.1 Rules

1. **Additive only.** `BOOTSTRAP_MIRRORS` (`.li`, `.bz`, `.vg`, `.la`, `.gl`) is
   always in the candidate list. A snapshot can append Libgen domains; it can
   never remove a compiled one.
2. **Only usable states are adopted.** A discovered domain must be:
   - group `libgen`;
   - `UP` or `DEGRADED`;
   - `body_contains_pass == true`;
   - no `protection_type` (a challenge cannot be automated honestly);
   - `https://`;
   - a valid ASCII DNS hostname (labels 1–63 chars, no leading/trailing hyphen,
     alphabetic TLD, no IP/localhost);
   - not `collecting`.
3. **Dedupe and cap.** Dedupe by lowercase host, so `https://libgen.bz/` and
   `https://LIBGEN.BZ` are one host. At most 8 discovered Libgen hosts per
   snapshot; at most 128 domains parsed in total.
4. **Ordering.** Status tier: `UP` with verified body and no protection = 0,
   `UP`/`PROTECTED` = 1, `DEGRADED` = 2, `DOWN` = 3. Per-device success/failure
   still outranks the snapshot. `DOWN` and `PROTECTED` compiled mirrors remain
   as last resorts; they are never promoted above a working host.
5. **Cache.** 6-hour TTL. Persisted as `source-discovery.json` beside
   `library.db` (schema 1, atomic temp+rename). A 304 extends the TTL without
   rewriting the domains. A corrupt or older-schema file is ignored.
6. **Never block.** `search()` reads the current list and spawns one background
   refresh when stale. The first search after a cold start uses the compiled
   list; it never waits for SLUM. `refresh_sources()` is only called explicitly
   from Settings or a test.
7. **Never crash or wipe.** HTTP failure, non-2xx, unreadable body, or a changed
   JSON shape is recorded as `last_error`, logged as a warning, and leaves the
   last good snapshot active. With no snapshot, the compiled list is used.
8. **Diagnostics.** One info line per accepted snapshot:
   `SLUM <generated_at>: N libgen domains, M adopted (K new), P protected, D down`.
   Failures log one warning. The same state is exposed read-only through
   `source_status` / `refresh_sources` and rendered in **Settings → Sources**
   with active hosts, state, latency, last refresh, stale flag, and last error.

### 2.2 What the user sees

Settings → Sources lists the discovered Libgen hosts that are actually in the
candidate list, plus a one-line count of the other SLUM groups. It says plainly
that a domain is a candidate, not a promise: the download path still probes the
per-file CDN shard. A stale snapshot and the last error are shown instead of
hiding them.

### 2.3 Limits (deliberate)

- SLUM checks homepages, not search or download. It cannot tell that all
  mirrors mint the same sick CDN shard. The shard health probe from the
  download research remains the runtime truth.
- A homepage challenge may be labelled `PROTECTED` even when the search path is
  open, and vice versa. Discovery is conservative: a false `PROTECTED` only
  costs a candidate, never a failed request.
- The parser is total but not future-proof: a renamed top-level key is a clean
  fallback, not an attempt to guess the new schema.

---

## 3. Feasibility: every SLUM domain

### 3.1 Method and probe set

Every domain received one ordinary homepage request. Domains that looked
usable then received a search and, where possible, a real download. The book
probe set was five titles:

1. *Dune* — Frank Herbert (in copyright)
2. *Atomic Habits* — James Clear (in copyright)
3. *The Pragmatic Programmer* — Hunt/Thomas (in copyright)
4. *Meditations* — Marcus Aurelius (public domain)
5. *Pride and Prejudice* — Jane Austen (public domain)

Downloads were capped by file choice (smallest suitable edition), not by
truncating bodies. Every body was magic-checked (`PK\x03\x04` for EPUB,
`%PDF-` for PDF). One request at a time; no retry storms.

### 3.2 Per-domain observations

`SLUM` is the 17:25 status. `Observed` is what a plain client saw.

| Group | Domain | SLUM | Observed (homepage) | Search / API | Download | Verdict |
|---|---|---|---|---|---|---|
| Libgen | `libgen.bz` | UP | 200, 28 KB, nginx, 0.82 s | 25 rows, 1.95 s | 4/4 file starts; 0.04–1.57 MB/s | usable |
| Libgen | `libgen.vg` | UP | 200, 28 KB, 2.98 s | 25 rows, 2.59 s | same backend as `.bz` | usable |
| Libgen | `libgen.gl` | PROTECTED | 200, 29 KB, Cloudflare front, 3.42 s | 25 rows, 3.65 s | same backend | usable; SLUM label pessimistic |
| Libgen | `libgen.la` | PROTECTED | 200, 29 KB, Cloudflare front, 0.51 s | 25 rows, 0.58 s | same backend | usable; SLUM label pessimistic |
| Libgen | `libgen.li` | DOWN | homepage read timed out at 16.5 s; later 200 | 25 rows, 1.37 s | same backend | intermittent |
| Anna's | `annas-archive.gl` | PROTECTED | 200, 179 KB, DDoS-Guard cookies, 3.92 s | `/search` → 302 `?check=1` | no | **protected, not automatable** (DDoS-Guard) |
| Anna's | `annas-archive.pk` | PROTECTED | 200, 179 KB, DDoS-Guard, 0.58 s | `/search` → 302 `?check=1` | no | **protected** (DDoS-Guard) |
| Anna's | `annas-archive.gd` | PROTECTED | 200, 179 KB, DDoS-Guard, 0.58 s | `/search` → 302 `?check=1` | no | **protected** (DDoS-Guard) |
| Anna's | `software.annas-archive.gl` | PROTECTED | 200 GitLab, 38 KB, DDoS-Guard cookie | source-code GitLab, not a book index | no | not a content source |
| Anna's | `yqrii5.org` | UP | 403, 129 B: “Link expired or invalid” | n/a | needs token from protected Anna's page | **not automatable** |
| Anna's | `wbsg8v.xyz` | UP | 403, 129 B: same | n/a | same | **not automatable** |
| Z-Library | `z-library.sk` | PROTECTED | connection reset | no | no | **protected** (DiamWall per SLUM) |
| Z-Library | `z-lib.sk` | PROTECTED | 503, 9.6 KB, `server: DiamWall`, “Checking your browser…” | no | no | **protected** (DiamWall) |
| Z-Library | `1lib.sk` | PROTECTED | 503, 9.6 KB, DiamWall | no | no | **protected** (DiamWall) |
| Z-Library | `z-lib.gl` | PROTECTED | 503, 9.6 KB, “Checking your browser…” | no | no | **protected** (Cloudflare-style interstitial) |
| Z-Library | `z-lib.gd` | PROTECTED | 503, 9.6 KB, same | no | no | **protected** |
| Z-Library | `go-to-library.sk` | PROTECTED | connection reset | no | no | **protected** |
| Z-Library | `library-access.sk` | PROTECTED | 503, 9.6 KB, same | no | no | **protected** |
| Sci-Hub | `sci-hub.ru` | PROTECTED | 200, 172 KB, DDoS-Guard front | DOI → “проверка на робота”, altcha | no | **protected, not automatable** (altcha) |
| Sci-Hub | `sci-hub.su` | PROTECTED | 200, 165 KB | DOI → altcha robot check | no | **protected** (altcha) |
| Sci-Hub | `sci-hub.st` | PROTECTED | 200, 160 KB | DOI intermittently proxied to Sci-Net or altcha | one attempt served PDF page | unreliable; use Sci-Net |
| Sci-Hub | `sci-hub.box` | PROTECTED | 200, 169 KB | DOI → 403 DDoS-Guard | no | **protected** (DDoS-Guard) |
| Sci-Hub | `sci-net.xyz` | PROTECTED | 200, 12.5 KB | DOI page embeds direct PDF | **5.55 MB in 0.57 s (9.7 MB/s)** | usable for **papers only** |
| Sci-Hub | `sci-hub.red` | PROTECTED | 200, 173 KB | DOI → altcha | no | **protected** (altcha) |
| Randombook | `libgen.pw` | PROTECTED | 200, 2.5 KB Nuxt shell | `/api/search/by-params` → 100 rows | 2/3 files, 0.13–0.46 MB/s | usable; SLUM label wrong |
| Randombook | `libgen.me` | PROTECTED | 200, 2.5 KB Nuxt shell | same API, one 502 on `scimag` | same backend | usable with 502 caveat |
| Randombook | `libgen.xyz` | PROTECTED | 200, 2.5 KB Nuxt shell | same API | same backend | usable |
| Randombook | `Randombook.org` | PROTECTED | 200, 2.5 KB Nuxt shell | same API | same backend | usable |
| Other | `welib.org` | PROTECTED | 301 → `welib.gl`, 200, 437 KB | `/search` and `/md5` → 302 `/verify_captcha` | no | **protected, not automatable** (captcha) |
| Other | `fmhy.net` | PROTECTED | 200, 55 KB Cloudflare front, accessible wiki | link directory, no catalogue | no | not a source |
| Other | `liber3.eth.limo` | UP | 200, 24 KB JS shell | UI POSTs `lgate.glitternode.ru/v1/searchV2`; host does not resolve | no; page says “books … being prepared” | frontend only; backend dead today |
| Other | `library.memoryoftheworld.org` | UP | 200, 987 B shell | open REST API, 180,328 books | **3/3 files, 0.85–2.05 s, 0.88–4.22 MB/s** | **usable** |

### 3.3 Availability on the five-title probe set

`yes` = a matching edition was found and the flow reached a file; `search` =
results but no file attempt; `no` = absent or no matching edition; `—` =
protected/not a book source.

| Source | Dune | Atomic Habits | Pragmatic Programmer | Meditations | Pride & Prejudice | Mechanism |
|---|---|---|---|---|---|---|
| Libgen (`.bz` control) | yes (EPUB, 1.67 MB) | yes (EPUB, 0.67 MB) | yes (EPUB, 3.24 MB) | search | yes (EPUB, 0.53 MB) | HTML search → `ads.php` → `get.php` → `cdnN.booksdl.lc` |
| Memory of the World | no (only “Dunes”) | no | no (only *Programming Ruby*) | yes (EPUB, 1.80 MB) | yes (EPUB, 0.93 MB) | REST `/search/title/<q>` → `/files/<librarian>/…` |
| Randombook | search (Dune saga) | search (analysis edition) | search | yes (EPUB, 0.79 MB) | search | JSON API → `/api/download/links-by-id` → `libgen.fyi`/`libgen.stream`/`libgen.download` |
| Sci-Net (Sci-Hub family) | — | — | — | — | — | DOI → `/storage/...pdf`; **papers only** |
| Anna's Archive | — | — | — | — | — | DDoS-Guard on search |
| Z-Library | — | — | — | — | — | DiamWall/Cloudflare |
| WeLib | — | — | — | — | — | captcha |
| Liber3 | — | — | — | — | — | search backend unreachable |
| FMHY | — | — | — | — | — | link index, not a source |

Libgen search returned rows for all five titles; the four files attempted all
started in this pass. That is a sample, not a reversal of the earlier 31 %
shard-start figure: the shard is still the health unit.

### 3.4 Metadata, covers, limits

| Source | Metadata | Covers | Rate limit / etiquette | Risk |
|---|---|---|---|---|
| Libgen | title, author, year, publisher, language, ISBN on edition page | usually absent; app uses Open Library | per-IP shaping, 503/524, 0.04–1.57 MB/s observed; robots `Disallow: /` | legal + shard reliability |
| Memory of the World | best of the set: title, authors, year, publisher, languages, ISBN/OCLC/LCCN, series, tags, abstract, formats+sizes | direct JPEG, 31–110 KB, 0.33–0.77 s | no published limit; sequential requests fine; **robots `Disallow: /`** | legal + robots; use as a user-initiated API, cache aggressively, never crawl |
| Randombook | title, author(s), year, language, format, size, description (HTML) | none returned in probes | no published limit; one 502 on `scimag`; tokenised provider links | ads/monetisation redirects, one provider had a self-signed cert, 502s, legal |
| Sci-Net | paper title, DOI; authors often empty | none | no published limit; 9.7 MB/s for a 5.5 MB PDF | papers only; legal |
| Anna's | n/a | n/a | partner API key; scraping prohibited | dead end without a challenge bypass |
| Z-Library | n/a | n/a | n/a | protected |
| WeLib | n/a | n/a | n/a | protected |
| Liber3 | n/a today | n/a | n/a | backend absent |
| FMHY | n/a | n/a | Cloudflare front but readable | link directory |

### 3.5 Search latency (median of the passes above)

| Source | search / resolution | notes |
|---|---|---|
| Libgen | 0.45–0.92 s for a 25-row page; 1.95–3.65 s on a repeat | body sometimes dribbles |
| Memory of the World | 0.09–0.63 s | 10–100 rows per request |
| Randombook | 0.45–1.62 s | 100 rows; includes 1.2 s backend |
| Sci-Net | 0.34–0.57 s to a DOI page, then 0.57 s for the PDF | 5.55 MB PDF |
| Anna's / Z-Lib / WeLib | <1 s to a redirect/challenge | no usable result |
| Liber3 | n/a | backend DNS failure |

---

## 4. Recommendation

### 4.1 Add next: Memory of the World

It is the only unprotected SLUM source with a real catalogue, direct files,
good metadata, and covers:

- 180,328 books, open JSON (`/search/title/<q>`, `/search/author/<q>`,
  `/books?limit=…`, `/librarians/on`; no key, no login).
- Direct EPUB/PDF/MOBI URLs under `/files/<librarian>/…`; three files measured
  at 0.85–2.05 s and 0.88–4.22 MB/s.
- Covers are ordinary JPEGs; metadata includes ISBN/OCLC/LCCN and abstracts.
- It is a Calibre-style library, so it fits the app's existing book model better
  than a scrape.

Caveat: its `robots.txt` is `Disallow: /`. Integrate it as a **user-initiated
provider**, not a crawler: one search per user action, cache results, no
background enumeration, and a visible attribution. `/opds` returns 404, so a
small JSON provider is the route, not an OPDS client.

### 4.2 Optional: Randombook as a Libgen fallback

It is a genuine JSON API with direct files and no challenge, and it carries the
same catalogue as Libgen. The costs are real: tokenised ad-funded providers, one
self-signed provider certificate, one 502 in three downloads, no covers, and
download rates below Libgen's healthy shard. It is worth a second look only as a
search fallback when Libgen's HTML search is down, not as a primary source.

### 4.3 Out of scope or dead ends

- **Anna's Archive** — DDoS-Guard on every search; the two “UP” download hosts
  only accept a token minted by the protected pages and return
  `403 Link expired or invalid` otherwise. Partner API needs a key. Do not
  attempt a challenge bypass.
- **Z-Library** — all seven domains are DiamWall/Cloudflare interstitials or
  reset the connection. Not automatable.
- **WeLib** — homepage is readable, but search and every `/md5` page redirect
  to `/verify_captcha`. Not automatable.
- **Sci-Hub** — papers, not books; altcha on `.ru/.su/.red`, DDoS-Guard on
  `.box`. `sci-net.xyz` is reachable and serves PDFs, but it is a paper source;
  do not add it to an ebook shelf.
- **Liber3** — the IPFS frontend loads, but its search backend
  (`lgate.glitternode.ru`) did not resolve from this host; no index, no files.
  Re-check later, but do not integrate the shell.
- **FMHY** — a link directory, not a catalogue or file host.
- **Anna's `software.`** — a GitLab instance, not a content source.
- **Do not add** the “UP” Anna's download hosts as mirrors; they are token
  endpoints, not searchable sources.

### 4.4 The honest discovery verdict

SLUM has a stable-enough **JSON** feed, not just HTML, so automatic discovery is
worth shipping. It is still a homepage health hint from one vantage, and its
labels are wrong in both directions (Libgen `.gl/.la` work while marked
protected; Randombook and Sci-Net work while marked protected; Anna's download
hosts are “UP” but reject every untokened request). The right design is exactly
what is implemented: SLUM proposes candidates, the compiled list remains the
fallback, and the per-file shard probe remains the truth.

If `status.json` ever disappears or changes shape, the shipped list is already
the fallback and the Settings view says the refresh failed. A release-time
refresh of `BOOTSTRAP_MIRRORS` is the next fallback, not another scraper.

---

## 5. Fixtures and tests

Fixtures (`core/tests/fixtures/`):

| file | purpose |
|---|---|
| `slum-status.json` | real 2026-11-25 snapshot; all six groups; UP + PROTECTED, `libgen.li` UP |
| `slum-status-2026-11-28.json` | real current snapshot; includes `libgen.li` DOWN |
| `slum-status-changed.json` | deliberately renamed keys (`monitors`/`nodes`); must be a clean fallback |

Unit tests (`cargo test --lib acquisition::`): **41 passed**. Coverage:

- real snapshot parses all six groups; UP/PROTECTED/DOWN variants;
- only UP/DEGRADED, body-verified, unprotected, HTTPS, valid-host Libgen
  domains are adopted; core role sorts first;
- dedupe by host, including scheme/case/trailing-slash variants, keeping the
  better state;
- malformed, collecting, unverified, non-HTTPS, IP, and bad-label domains are
  rejected from adoption;
- changed markup / HTML / `{}` / empty `sites` is a typed error, not a panic;
- a failed parse keeps the last good snapshot and records `last_error`;
- a good snapshot persists and reloads; corrupt cache is ignored;
- 304 extends the TTL without changing domains;
- status groups mark only Libgen as adopted;
- tier ordering; health cooldown; discovered domains append once and never
  displace a compiled mirror.

Integration tests (`cargo test --test acquisition`): **18 passed, 2 ignored
(live)**. Added:

- SLUM 503 never fails a search; status is stale with `last_error`;
- changed SLUM markup falls back silently while diagnostics keeps the parse
  error; search still returns the fixture page.

Full core suite: **all tests passed** (`cargo test` in `core/`). TypeScript:
`tsc --noEmit` passed. The Tauri crate could not be checked on this host because
`glib-2.0` development files are absent; the core and command signatures are
covered by `cargo check -p pocketlibrary_core`.

---

## 6. Reproduction

Probe data and scripts are under `/tmp/opencode/slum-probe/` (not committed):

- `home.json` — every domain's homepage status/headers/body markers.
- `libgen_search.json`, `libgen_downloads.json` — Libgen control.
- `motw_books.json`, `motw_downloads.json` — Memory of the World.
- `randombook_downloads.json` — Randombook API and files.
- `pw_liber3.py`, `pw_randombook.py` — plain headless-browser checks.
- `slum-crawl/` — the index and six detail pages captured once.

Re-run politely: one request at a time, 1–2 s apart, no retries on a 403/503
that identifies a challenge, and stop at the first CAPTCHA/DDoS-Guard/altcha
page.
