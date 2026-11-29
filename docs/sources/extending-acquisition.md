# Extending acquisition beyond Libgen

How to add a second source without forking the search UI, the download queue or
the library model. This is the engineering half of [README.md](README.md); the
per-source facts are in the sibling docs.

## 1. What exists today

The acquisition path is concrete, not abstract:

```
SearchView.tsx  → platform.searchLibgen(query)
                → invoke("search_libgen")
                → Api::search_libgen          core/src/api.rs:230-240
                → LibgenProvider::search      core/src/acquisition/mod.rs:126-215
                → parse_search_page           core/src/acquisition/parse.rs:341-497

SearchView.tsx  → platform.enqueueDownload(request)
                → invoke("enqueue_download")
                → Api::enqueue_download       core/src/api.rs:255-258
                → Service::insert_download    core/src/service/downloads.rs:33-62
                → DownloadManager::run        core/src/download.rs:~180-245
                → resolve + fetch_to_part     core/src/download.rs:414-640
```

`Api` holds a concrete type:

```rust
pub struct Api {
    service: Arc<Service>,
    acquisition: LibgenProvider,      // core/src/api.rs:29
    downloads: DownloadManager,
    enrichment: Arc<EnrichmentService>,
    cover_cache: CoverCache,
}
```

There is no acquisition trait. The metadata side already has one
(`MetadataProvider`, `core/src/enrichment/provider.rs:204-212`) and that is the
pattern to copy — `BoxFuture` methods, one production implementation, and a
constructor that takes `Arc<dyn …>`.

## 2. The four hard-coded assumptions

Adding a source means relaxing exactly these:

| Assumption | Where |
|---|---|
| A search result is a Libgen row with an md5 and `ads.php` links | `parse.rs:433-443`, `parse.rs:497-520`, `SearchView.tsx:100-110` |
| A download starts at `ads.php` and goes through `get.php` | `download.rs:414-494`, `download.rs:737-783` |
| The catalogue is one provider with one health registry | `api.rs:29`, `acquisition/mod.rs:59-71` |
| A result is keyed by md5 | `models.rs:791-804` |

Everything else is already neutral: the cover cache takes a URL and a Referer,
the queue persists `source` and `mirror_urls` as strings, and landing dedups by
content hash, not md5.

## 3. Target design

### 3.1 A search provider trait

```rust
// core/src/acquisition/mod.rs (or a new provider.rs)
use futures_util::future::BoxFuture;

pub trait AcquisitionProvider: Send + Sync {
    /// Stable id used in settings, provider ids and logs.
    fn id(&self) -> &'static str;

    /// Human label for attribution, e.g. "Randombook".
    fn label(&self) -> &'static str;

    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage>>;

    fn result_cover<'a>(
        &'a self,
        request: CoverRequest<'a>,
    ) -> BoxFuture<'a, Result<ResultCover>>;
}
```

`CoverRequest` is the current `(md5, cover_url, size)` tuple plus the provider id
and the mirror base, so a provider can add the headers its cover host needs
(MotW needs a Chrome UA; Libgen needs a Referer).

### 3.2 A registry, not a fan-out inside `Api`

```rust
pub struct Catalog {
    providers: Vec<Arc<dyn AcquisitionProvider>>,
}

impl Catalog {
    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        // active providers from query.sources, in order
        // run concurrently with per-provider timeout
        // merge by result key, first provider wins
        // a provider error becomes a SourceStatus, not a page error
    }
}
```

Two rules that matter:

- **Partial success is success.** One source failing must not blank the page.
  Return results plus per-source status; only fail when every selected source
  failed.
- **Attribution is per row.** The merged page must keep which provider produced
  each row.

`SearchPage.health` stays Libgen-specific (it is the five-mirror registry). For
other providers leave it empty and carry their state in `sources`; do not fake
`MirrorHealth` entries for hosts that are not mirrors.

The wire shape grows:

```rust
pub struct SearchPage {
    // existing fields …
    pub sources: Vec<SourceStatus>,   // new: id, label, ok, error, count
}

pub struct LibgenResult {
    // existing fields …
    #[serde(default)]
    pub provider: String,             // "libgen", "randombook", "motw"
    #[serde(default)]
    pub provider_id: Option<String>,  // randombook id, MotW uuid, Z-Lib id:hash
}
```

Keep the type name `LibgenResult` for now. Renaming it to `AcquisitionResult`
touches every TS file and fixture for no behavioural gain; do it in a separate
mechanical change if the name starts to hurt.

### 3.3 Identity: keep `md5`, add a provider id

The queue uses `md5` as a dedup key (`service/downloads.rs:35-48`) and landing
dedups by content hash (`service/downloads.rs:290-293`). So `md5` only has to be
a **stable non-empty key**, not a real hash:

| Source | `md5` | `provider_id` |
|---|---|---|
| Libgen | real md5 | — |
| Randombook (search) | `randombook:<id>` | the numeric id |
| Randombook (resolver) | the md5 it was given | the id resolved from it |
| Memory of the World | `motw:<uuid>` | the uuid |
| Anna's (download only) | real md5 | — |
| Sci-Hub | `scihub:<doi>` | the DOI |
| Liber3 | `liber3:<cid>` | the CID |

This keeps the queue schema unchanged.

### 3.4 A download resolver per URL shape

`DownloadManager::resolve` currently assumes `ads.php` and walks to `get.php`.
Split it into a small dispatch:

```rust
pub enum Resolved {
    /// Existing ads.php → get.php chain.
    Get { url: String },
    /// A direct file URL, with any headers the host requires.
    Direct { url: String, headers: HeaderMap, expected_bytes: Option<u64> },
}

pub trait DownloadResolver: Send + Sync {
    fn matches(&self, url: &url::Url) -> bool;
    fn resolve<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Resolved>>;
}
```

`resolve()` tries resolvers in order and keeps the current `ads.php` behaviour as
the first one. Suggested matchers:

| Shape | Resolver |
|---|---|
| `*/ads.php?md5=…`, `*/get.php?…` | existing chain |
| `*/api/download?id=…` | direct stream, no headers, expected size from the result |
| `*/files/…` (MotW) | direct stream, Chrome UA |
| `*/eapi/book/*/*/file` (Z-Lib) | direct stream + session cookies; quota error |
| `ipfs://<cid>` or `*/ipfs/<cid>` | gateway picker, then direct stream |

**Randombook needs one extra thing.** Its file host answers a `Range` request
with `200` and `Transfer-Encoding: chunked`, **no `Content-Length`**, and ignores
the range. `fetch_to_part` (`download.rs:496-600`) currently rejects a 200
without a declared length as `DownloadTruncated`. The resolver must pass the
record's `fileSize` as `expected_bytes` (the probe downloaded exactly the
`fileSize` the search record advertised), or `fetch_to_part` needs an
"unknown-length, trust EOF" mode. The first is safer and keeps truncation
detection.

### 3.5 Errors

Today a failed search becomes `AllMirrorsFailed`/`Offline`. Multi-source needs
per-source reasons that the UI can show without failing the page:

```rust
pub struct SourceStatus {
    pub id: String,
    pub label: String,
    pub state: SourceState,   // Ok { count } | Failed { code, message } | Skipped
}
```

New `Error` variants worth adding only when a source needs them:

- `AuthRequired` — Z-Library cookies expired, or Anna's key missing.
- `QuotaExhausted` — Z-Library daily limit, Anna's fast-download limit.
- `ChallengeRequired` — the host served an interactive challenge (WeLib), which
  is different from a transient failure and must not cool the host down twice.

Map each to a stable `code()` in `core/src/error.rs:84-136` and to a human
message in the Tauri `ApiError` layer.

### 3.6 Commands and UI

Keep the existing command working; add a source-aware one beside it:

```rust
#[tauri::command]
async fn search_catalog(api: State<'_, Api>, query: SearchQuery)
    -> Result<SearchPage, ApiError>;

#[tauri::command]
async fn search_libgen(api: State<'_, Api>, query: SearchQuery)
    -> Result<SearchPage, ApiError>;   // thin alias, sources = ["libgen"]
```

`Platform` (`src/platform/types.ts:664-675`) gets `searchCatalog`, and
`createTauriPlatform` (`src/platform/tauri.ts:66-71`) maps it to the new command.
`mock.ts` returns a small merged fixture.

UI changes are small:

- A source filter row (chips or a sheet) bound to `query.sources`.
- A per-row source badge, already representable because `LibgenResult.source`
  exists; show `provider` when it differs from `libgen`.
- A page-level note when a source failed ("Z-Library needs a login"), from
  `SearchPage.sources`.
- `SearchView.enqueue` (`SearchView.tsx:91-126`) stops filtering for `ads.php`
  and passes `result.mirrors` as-is; the resolver dispatch decides what to do.

One UI consequence to accept: a merged page cannot promise Libgen's exact
`total`. Show `total` only when every selected source reported an exact count;
otherwise show "results from N sources".

## 4. Per-source adapter notes

| Source | Search mapping | Download mechanism | New code |
|---|---|---|---|
| [Randombook](randombook.md) | JSON `by-params`; 100 rows, no paging | `by-id` → `libgen.download/api/download?id=` | resolver + optional provider |
| [Memory of the World](memory-of-the-world.md) | JSON `/search/<field>/<term>`; offset paging | direct `/files/…` with Chrome UA | provider + direct resolver |
| [Anna's Archive](annas-archive.md) | HTML only (DDoS-Guard) — skip at first | `/dyn/api/fast_download.json?md5=&key=` | settings key + resolver |
| [Sci-Hub](sci-hub.md) | none; DOI lookup | scrape `citation_pdf_url`, range GET | separate action |
| [Z-Library](z-library.md) | eAPI search, needs session | `/eapi/book/<id>/<hash>/file` + quota | provider + auth + quota |
| [Welib](welib.md) | Cloudflare challenge | Anna's routes, challenge | defer |
| [Liber3](liber3.md) | JSON `POST /searchV2` | IPFS gateway | provider + IPFS resolver |

### Randombook

Search results carry `id` but no md5, and the download host is
`libgen.download` behind a 302 from `libgen.fyi`/`libgen.stream`. Use the numeric
id as `provider_id` and `randombook:<id>` as the queue key. Do the resolver first
(md5 → id lookup works), then the provider.

### Memory of the World

Cheapest provider: one JSON route, one list route, no auth. `formats[]` can hold
several files per book; take the EPUB/PDF ones as separate results or the first
supported one. The download URL is `{library_url}{dir_path}{file_name}`, and the
host requires a full Chrome UA (a short `Mozilla/5.0` gets `403 forbidden`).

### Anna's Archive

Do not scrape search. Treat it as a **download backend** for an md5 the app
already has: with a member key, `/dyn/api/fast_download.json` returns a direct
`download_url`; without one, the HTML record page is DDoS-Guarded. The key is a
user secret and belongs in the platform keystore, never in the database or logs.
The API's 401 body is its own contract, so parsing is stable.

### Sci-Hub

Not a catalogue. Add a "fetch paper by DOI" entry point in the book-detail or
search screen; the result is one PDF with `scihub:<doi>` as its key. Use
`sci-hub.st`; `.ru`/`.su` serve a JavaScript robot check. The page's
`citation_pdf_url` is the download URL and supports ranges.

### Z-Library

Only worth it behind a real account. Needs login, cookie storage, quota state,
and a `QuotaExhausted` error that does not trigger mirror cooldown. The public
API is unofficial and breaks; budget for maintenance.

### Welib / Liber3

Welib: interactive Cloudflare challenge and no unique catalogue — defer. Liber3:
the gateway did not resolve on the probe network; re-check DNS first, then the
IPFS path is a new fetch mechanism.

## 5. Suggested sequence

1. **Randombook resolver.** Smallest useful change: when Libgen cannot mint a
   `get.php`, resolve the md5 through Randombook. No schema, no UI.
2. **Memory of the World provider.** Proves the trait and the registry with a
   second catalogue, no auth, direct files.
3. **Anna's key resolver.** Optional setting; unlocks fast downloads and makes
   "all mirrors failed" rarer.
4. **Randombook search provider.** Reuses the resolver; adds the 100-row caveat.
5. **Sci-Hub DOI action.** A separate feature, not a search source.
6. **Z-Library, Welib, Liber3.** Only with an explicit product decision on
   accounts, browser challenges, or IPFS.

## 6. Tests and fixtures

Follow the existing pattern: no network in tests.

- One captured fixture per provider (`core/tests/fixtures/randombook-orwell.json`,
  `motw-orwell.json`, …) and a fake server in `core/tests/acquisition.rs`.
- Assert the exact request a provider makes (path, query, headers), the way
  `acquisition.rs` already does for Libgen.
- A merged-page test: two fake providers, one fails, the page still returns the
  other's rows plus a `SourceStatus`.
- Resolver tests in `core/tests/downloads.rs`: an `ads.php` chain, a direct file
  with `Content-Length`, and a chunked direct file with `expected_bytes`.
- A challenge test for WeLib-style 200-with-challenge-body, to prove it is
  classified as `ChallengeRequired`, not as content.

## 7. Risks and non-goals

- **Legal/ethical.** These sources serve copyrighted files. PocketLibrary's
  current stance is a user-initiated search and download with no bundled
  catalogue. Adding more sources widens that surface; keep every new source
  opt-in, keep attribution visible, and do not add background crawling or bulk
  downloading. Memory of the World is the one always-on second catalogue: it
  is still only contacted for an explicit user search, never in the background.
- **Credentials.** No source should require an account to use the app. Anna's
  key and Z-Library cookies must be optional and stored in the platform keystore.
- **Stability.** These hosts change weekly. Each provider needs a typed
  "layout changed" failure (`MirrorFormatChanged` today) so a broken parser
  degrades to "source unavailable", not to a crash or a blank page.
- **Not a goal.** Proxying, challenge solving, CAPTCHA farms, or bundling
  mirrors. If a source needs an interactive challenge (WeLib), it is out of
  scope until a real product decision says otherwise.
- **Research tooling is not runtime.** A warm session (`patchright-cli`,
  `wraith`, `cloak`) may be used to discover an endpoint and prove a replay.
  The shipped app still has to reach it natively or through a user-supplied
  session; the discovery tool does not become a dependency by default.

## 8. Decision record

This design deserves an ADR before implementation, alongside
`docs/adr/0006-cover-chooser-lookup.md`:

- **Decision:** introduce `AcquisitionProvider` + `Catalog` + `DownloadResolver`,
  keep `LibgenResult` and the queue schema, and add sources incrementally.
- **Context:** four hard-coded Libgen assumptions; seven sources with very
  different auth/protection profiles.
- **Consequences:** one new trait and one registry; `SearchPage` grows a
  `sources` list; the resolver becomes a dispatch; UI gains source attribution;
  no database migration.

Until that ADR lands, this document is the working spec.
