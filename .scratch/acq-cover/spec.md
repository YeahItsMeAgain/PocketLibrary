# Acquisition cover previews

Branch `feat/acq-cover-preview` in `PocketLibrary-acq-cover`, based on `f49a6b6`.
No release, no push, no version bump.

## Verdict

**GO, and the source is cheaper than the original plan assumed.** LG+ already
names a cover in the search response once the request carries `covers=on`: the
table gains a leading cover cell with the mirror's own `<img>` reference.
Measured on the audit's 498-row / 20-search sample: **472/498 = 94.8%** of rows
have a cover, at a cost of **~4.8 KB of markup per 25-row page** and no extra
round trip. The inline thumbnail is decoration; the full jacket is one small GET
away when a row is selected.

The implementation follows that source: search with `covers=on`, tolerate both
the 9- and 10-cell row shapes, render the mirror's thumbnail reference in the
list, and fetch the full jacket on selection in Rust with a `Referer`, a decode,
a completeness check and an md5 cache.

## What changed versus the original plan

| Original plan | Now |
|---|---|
| Derive every cover URL from the row's topic badge + md5 | **Primary:** read the mirror's inline cover cell (`covers=on`). **Fallback:** badge-derived path when the cell is empty. |
| Parser keeps reading `cells[0]` as title | Parser detects 9 vs 10 cells and offsets the nine fields. A 10-cell page without the offset would return **zero results**, so both shapes have fixtures and tests. |
| Hit-rate estimate from a 20-row derived-URL probe | Audit's **498 rows**: 94.8% inline covers; 96/100 full covers fetched in the deep sample; 95/96 decode; 95/96 pass the manual gate. |
| Cache 200 entries / 32 MB | **1,000 entries / 50 MB / 7-day TTL**, matching the origin's `max-age=604800`; 2 MB/image. |
| Validate the full cover like an automatic enrichment cover | **Manual gate** for the full jacket (≥200×300); thumbnails only need ≥40×40. The automatic ≥300×450 gate rejects real 292×500 jackets. |
| Treat a non-empty 200 as a valid image | Reject truncated bodies by their trailer (JPEG EOI, PNG IEND, WebP RIFF length) and retry/fail over. |
| Open Library as a possible fallback | Measured at **+2 pp** (ISBN only). Not built: it adds an ISBN parse and a rate-limited (100/5 min/IP) third-party request for a marginal gain. If it is ever added, it must be on demand, never per search. |

My first probe missed `covers=on`: I tried `covers=1` and a cookie value of `1`
and looked at a page without the flag. The audit's controlled A/B found the
correct switch. The badge-derived URL I originally implemented is kept as a
fallback and the audit confirmed the formula **98/98** against `ads.php`.

## What the mirrors expose

### The search response with `covers=on`

`GET /index.php?req=…&columns[]=t&columns[]=a&topics[]=l&topics[]=f&topics[]=r&res=25&covers=on`

Each row gains a **leading** `<td>`:

```html
<td><a href="edition.php?id=…"><img src="/covers/2584000/ebdc52b1….jpg_small.jpg" …></a></td>
```

The parser reads that `<img src>`, makes it absolute and normalises
`<md5>_small.jpg` to `<md5>.jpg`, so `cover_url` names the jacket and the
preview command chooses `_small` or full itself.

Without the flag, the table has 9 cells and no cover reference: 0/498 rows in
the audit. With the flag, 94.8%. The audit's per-slice numbers:

| slice | rows with a cover | rate |
|---|---:|---:|
| all rows | 472 / 498 | **94.8 %** |
| fiction (`f`, `r`) | 241 / 252 | 95.6 % |
| non-fiction (`l`) | 231 / 246 | 93.9 % |

Per-search coverage is uneven (64%–100%, median 96%). The same query returns the
same covers on every mirror: this is database coverage, not mirror rendering.

The 26 rows without an inline cover genuinely have none; `ads.php` for a sample
of 8 of them also had no `<img>`. The UI treats that as a quiet `none`.

### The 10-cell trap

`covers=on` adds a tenth `<td>` to rows. The old parser read `cells[0]` as the
title, so adding the flag without an offset would have made **every search
return zero results**. `parse_search_page` now computes
`offset = usize::from(cells.len() >= 10)` and indexes the nine fields from
there. A 9-cell page (the flag ignored, an old mirror, a fixture) still parses
unchanged.

Fixtures:

- `core/tests/fixtures/libgen-rock-paper-scissors.html` — the existing 9-cell
  page, still 18 EPUB/PDF results.
- `core/tests/fixtures/libgen-cover-column.html` — a 10-cell page with an inline
  cover, an empty cover cell + badge, and neither. Test:
  `a_covers_on_page_keeps_every_column_aligned`.

### Badge fallback

When the cover cell is empty but the title cell carries a topic badge
(`<span class="badge badge-secondary"">f 3913395</span>`), the back-up path is:

```
/<covers|fictioncovers|fictionruscovers>/<floor(id/1000)*1000>/<md5>.jpg
```

`l`→`covers`, `f`→`fictioncovers`, `r`→`fictionruscovers`, `m`→`magzcovers`,
`c`→`comiccovers`. The audit checked this against `ads.php` for 98 rows: **98/98
exact**. It is only a fallback because the inline reference cannot drift.

### Required request shape and bad responses

- A browser UA is required for `index.php`; plain `curl` gets an nginx page with
  `200`.
- Cover images require `Referer`. Without it the origin mirrors answer
  **`200` with 0 bytes**. `libgen.gl` is the exception (it ignored the rule in
  one sample); `libgen.la` returned 0 bytes even with a Referer in that sample.
- **Truncation is real:** one `.la` asset was cut at exactly 20 480 bytes on
  4/10 fetches after a ~25 s stall; another returned 0 bytes on 3/6. A truncated
  JPEG still exposes header dimensions, so the implementation checks the trailer
  (JPEG `FF D9`, PNG `IEND`, WebP RIFF length) and treats a bad trailer as
  `unavailable` so failover/retry can run.
- Content-Type is not reliable: a PNG arrived as `image/jpeg`. The code sniffs
  magic bytes and builds the data URL mime from them.
- All five mirrors serve the same bytes. In the audit, `libgen.li` and `.bz`
  were fastest for search; Cloudflare (`.la`, `.gl`) was not reliably faster for
  images.

### Measured latency (audit, seconds)

| operation | p50 | p90 | p95 | max |
|---|---:|---:|---:|---:|
| search without the flag | 1.19 | 4.36 | 6.29 | 30.33 |
| search with `covers=on` | 1.60 | 8.58 | 33.57 | 35.23 |
| full cover | 4.70 | 13.97 | 34.05 | 83.46 |
| thumbnail fetched separately | 0.64 | 3.03 | 3.50 | 27.79 |
| `ads.php` | 0.89 | 3.08 | 5.68 | 31.33 |

The flag itself only adds markup; the `covers=on` outliers are mirror noise.
The implementation therefore keeps the thumbnail request short (8 s), gives the
full image a 12 s request / 24 s total budget, and shows the cached thumbnail or
skeleton while the full image lands.

### Blocking and robots

The audit made paced, back-to-back and 6-way concurrent requests: no 429, 403,
challenge or ban; failures were read timeouts (roughly 1 in 12) and service
recovered immediately. No rate-limit headers exist.

**`robots.txt` on all five mirrors is `User-agent: * / Disallow: /`.** The app
already ignores it for search and downloads; cover previews have the same
posture. This is stated here rather than hidden.

### Open Library fallback numbers

On the audit's 100-row deep sample, applied only where LibGen had nothing:

| step | cumulative |
|---|---:|
| LibGen full cover (manual gate) | 94 % |
| + Open Library by ISBN | 96 % |
| + Open Library by title+author | 97 % |
| + generated plate | 100 % |

OL returned a cover for 47/74 ISBN-bearing rows (63%), but its API is capped at
**100 ISBN lookups / 5 minutes / IP** (403 after), and 1 req/s for `search.json`.
One 25-row page of ISBN lookups would burn a quarter of the budget. Perceptual
agreement with the LibGen cover was only 18/45 pairs, i.e. usually a different
printing. Not built; the sheet's `none` is honest and cheap.

## Contract

`core/src/acquisition/parse.rs`:

```rust
pub struct LibgenResult {
    // ...
    #[serde(default)]
    pub cover_url: Option<String>, // "coverUrl" on the wire
}
```

`src/platform/types.ts` mirrors it as `coverUrl: string | null`.

`core/src/acquisition/cover.rs` adds:

```rust
pub enum ResultCover {
    Found { data_url, source, width, height }, // {"state":"found",...}
    None,                                       // {"state":"none"}
    Unavailable { message },                    // {"state":"unavailable",...}
}
```

The command is `result_cover(md5, coverUrl, size)` (`src-tauri/src/lib.rs` ->
`Api::result_cover`); `size` is `thumb` or `full`. The WebView receives a data
URL and never makes a cross-origin request. `ResultCover` has a serde test that
pins the `state` tag and camelCase fields.

### URL trust boundary

The WebView supplies `coverUrl`, so the backend validates it before fetching:

- scheme `http`/`https`;
- authority is one of the provider's configured mirrors (five LG+ hosts in
  production, injected fake servers in tests);
- path is
  `<covers|fictioncovers|fictionruscovers|magzcovers|comiccovers>/<digits>/<md5>.jpg`
  or the `_small` variant, where `<md5>` is the command's md5.

Anything else answers `none` with no request. The md5 parameter pins the file;
the URL pins the folder and topic.

## Cache, TTL and validation

- Directory: `<database parent>/acquisition-covers/` (app data, beside
  `covers/`).
- One file per `(md5, size)`: `<md5>-thumb.cover` / `<md5>-full.cover`, with a
  header carrying source host, dimensions and the fetch timestamp, then the image
  bytes.
- **1,000 entries / 50 MB / 7-day TTL** (`Cache-Control: max-age=604800`).
  Eviction is LRU by mtime; `get` touches the file. TTL is measured from the
  fetch timestamp, not from last use.
- 2 MB ceiling. Empty/oversized/invalid bodies are refused.
- Full jackets must pass the **manual gate ≥200×300**; thumbnails only need
  ≥40×40 (the mirror's `_small` is ~64×100). This is deliberately not
  `validate_online`, which would reject real 292×500 covers and all thumbnails.
- `none` is remembered in memory for 5 minutes so a no-cover row does not cycle
  mirrors; `unavailable` is never remembered, so Retry reaches the network.

## Failure behaviour

- No badge and no cover cell: `none`, no request.
- 404/410/empty 200/too small/not an image: `none`.
- Timeout, connection failure, 5xx, HTML challenge, **truncated body**:
  `unavailable` with "The mirror did not answer for this jacket. Search still
  works; try the cover again." The UI shows a Retry button, not an error banner.
- Fetch order: the answering mirror, one retry of it, then up to three other
  mirrors.
- **Cover fetches never touch `HealthRegistry`.** A slow image host cannot demote
  a working text mirror. `a_cover_failure_never_cools_the_search_mirror` proves
  it with two fake mirrors: the first fails two cover requests and the second
  absorbs the failover, then the next search still goes to the first.

## UI

- Every row has a 44×66 thumbnail. It is `aria-hidden` with an empty `alt`; the
  adjacent title is the accessible name and the row button is the only target.
- Thumbnails are lazy: `IntersectionObserver` with a 240 px root margin and a
  shared queue of at most four in-flight previews. A 25-row page asks for roughly
  the visible dozen, not all 25 (asserted).
- The detail sheet opens immediately with a shimmer skeleton. It also asks for
  the thumbnail in parallel when the full is still loading, so the mirror's
  0.6-second thumbnail can stand in while the 4.7-second (p50) full jacket
  arrives. Exactly one `<img>` appears in the sheet, with
  `alt="Cover of <title> by <authors>"`.
- **Sheet order is decision-first:** jacket and caption, then the action bar,
  then the visible metadata (year, publisher, language, pages, format, size),
  then diagnostics (source and MD5), then a **closed `<details>` disclosure**
  "Mirrors · N", then the acquisition note. The action bar sits directly under
  the jacket and is `position: sticky` at the top, so Download is visible on
  open at 390 and 320 and stays reachable while scrolling. It holds exactly one
  thing: the Download button, or the live download state with progress/cancel,
  or Retry/Report after a failure - never a second control.
- Why: the request was to see the cover before downloading, and the original
  sheet put MD5 and two raw mirror URLs between the jacket and the button. Those
  are diagnostic, not decisions. Collapsing them also keeps the sheet short
  enough that the action is visible without scrolling at 320x620.
- States: loading skeleton; a quiet hatched plate with a brass fleuron for
  `none`; a red-hatched plate plus a 44 px "Try the cover again" for
  `unavailable`; a failed `<img>` becomes the unavailable plate, so there is
  never a broken-image icon.
- Caption gives the source: "Jacket from libgen.li". Reduced motion disables the
  shimmer.

## Evidence

`.scratch/acq-cover/evidence/` (PNG; 780×1688 = 390×844 at DPR 2, 640×1440 =
320×720 at DPR 2; the scroll check is 640×1240 = 320×620 at DPR 2):

- `results-390.png`, `results-320.png` — rows with jackets and rows without.
- `detail-390.png`, `detail-320.png` — sheet with the jacket, the Download
  action above the metadata, the diagnostics and the collapsed Mirrors row.
- `downloading-390.png` — the sticky action showing Queued/progress/Cancel.
- `failed-390.png` — the same area showing the failure and Retry/Report.
- `scrolled-320.png` — 320×620 at maximum sheet scroll: the action is still in
  view, with the metadata and Mirrors disclosure below it.
- `no-cover-390.png`, `no-cover-320.png` — quiet no-cover state.
- `loading-390.png`, `loading-320.png` — sheet skeleton.
- `unavailable-390.png` — retry state.

The screenshots use the deterministic mock jacket (SVG), not a live mirror. The
live path is covered by the ignored `live_cover_preview_returns_the_flatiron_jacket`
test, which ran on 2026-11-28: `cover url Some("…/fictioncovers/3913000/a142….jpg")`,
full **324×500** / 37,183-byte data URL, thumbnail **65×100** / 4,595-byte data
URL, search+cover+thumb in 2.5–6.9 s across runs.

## Tests run

| Command | Result |
|---|---|
| `cargo fmt --check` (core) | clean |
| `cargo test --lib` (core) | 105 passed |
| `cargo test --test acquisition` (core) | 16 passed, 2 ignored (live search + live cover) |
| `cargo test --test acquisition live_cover -- --ignored --nocapture` | passed (numbers above) |
| `npm run build` | passed |
| `npx playwright test search.spec.ts search-covers.spec.ts search-helpers.spec.ts` | 30 passed (the earlier 27 plus 3 sheet-order tests) |
| `npm run check:structure` | passed (existing advisory length notes only) |
| `npm run check:contract` | fails only on the missing generated `src-tauri/gen/android/app/tauri.properties` (this worktree has no Android generated tree); no field drift reported |
| `cargo check --target aarch64-linux-android --lib` in `src-tauri` | passed (12m49s; compiled the new command) |
| host `cargo check` in `src-tauri` | cannot run here: `gdk-3.0` is not installed. Not caused by this change; the Android target check compiles the same shell code. |

Parser/cache tests include: the 9-cell fixture, the 10-cell fixture (inline
cover, empty cover + badge fallback, neither), URL normalisation, cache
hit/miss/eviction by entries and bytes, TTL expiry, corrupt entries, truncated
JPEG, reference-header and cache-hit integration, no-cover (no request),
unavailable-not-an-error, and the health-invariant test. No test touches the
public internet except the two explicitly ignored live smoke tests.

## Legal and technical caveats

- LibGen is a shadow library. Jacket images are publisher/artist artwork, not
  public domain except old editions. The app already downloads files from these
  mirrors; previewing the same rows' jackets is the same relationship, with no
  new rights claimed.
- Covers are cached only on the user's device, in bounded app data. They are
  never bundled, re-hosted, published or shared. The WebView gets data URLs, so
  the mirror sees the app's Rust client, not a cross-origin `<img>` from a page.
- `robots.txt` is `Disallow: /` on all five mirrors; the audit found no explicit
  terms of service. This is an unauthorized library. The implementation does not
  crawl or prefetch: one search, then a thumbnail per visible row, then one full
  image per opened sheet, with bounded concurrency and a cache.
- The cover path is undocumented LG+ layout. If it changes, rows degrade to
  `none`; search never depends on it.
- The image host is stateful about `Referer`, returns a misleading empty `200`
  without it, and occasionally truncates bodies. The code checks all three.
- `cover_exists` in `json.php` is stale (`0` while a real cover exists) and is
  not used.
- Open Library was not integrated; if it ever is, its 100/5 min ISBN cap and
  "do not crawl" guidance apply, and it must be on demand only.

## Files changed

See `.scratch/acq-cover/ownership.md`. Shared-ish files: `playwright.config.ts`
(ports 1470/1471, no server reuse) and `vite.config.ts` (watch ignores for
`core/target`, `.scratch`, generated output). No `package.json`, lockfile,
`latest.json`, release script or shared docs index was touched.
