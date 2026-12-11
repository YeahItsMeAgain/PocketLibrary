# Acquisition sources

Notes on the shadow-library sites tracked by [open-slum.org](https://open-slum.org/).
Each note records what the site exposes over HTTP. It records how the site could
extend PocketLibrary's current Libgen-only acquisition.

The point of this set is **integration feasibility**. It is not catalogue
archaeology. For every source, it records the endpoints, the request and
response shapes, the bot protection, and the download path. It records the probe
that proved each claim. Every "observed" line carries the date it was checked.
These hosts change weekly.

## Method

Probes were made on **2026-11-28 (UTC)** with:

- `curl` and a full Chrome 136 user agent, plus `Origin`/`Referer` where a
  browser would send them;
- one variable changed per probe (path, then method, then headers, then auth);
- the open-slum snapshot at `2026-11-28T17:53Z` for independent health data.

PocketLibrary's own client is `wreq` with `Emulation::Chrome136`, so a curl
result is a **lower bound**: TLS-impersonating requests can pass checks that
plain curl fails. The reverse is not true — an HTML challenge that needs
JavaScript ("Just a moment…", "Verify you are human") will not pass from `wreq`
either. Each doc says which kind it saw.

No credentials, cookies or API keys are recorded here. Where a source needs an
account, the doc says so and stops at the login boundary.

A cold probe is what a native client would get, so the docs record the cold
result even when a browser could get further. The escalation for *discovery* is
a warm Patchright session — one real browser load, read the XHR the page itself
makes, replay it cold, record the endpoint. That recipe lives in the
`api-research` skill (`reference/patchright-session.md`). If the replay works
with a user-supplied session, the source is integrable with an account; if only
the browser works, it stays a *needs a browser* verdict.

## How open-slum classifies a domain

`https://open-slum.org/status.json` is the machine-readable snapshot. Each site
has a `health` (`UP`, `DEGRADED`, `DOWN`, …) and each domain a recent
`last_check`:

```json
{
  "timestamp": "2026-11-28T17:52:23Z",
  "http_status": 200,
  "latency_ms": 517,
  "cert_expiry": "2027-01-15T11:36:18Z",
  "body_contains_pass": false,
  "protection_type": "DDoS-Guard"
}
```

Status vocabulary (the first three appear in this snapshot; the rest are defined
by open-slum for domains it cannot reach):

| Status | Meaning in practice |
|---|---|
| `UP` | The check reached the site's own content. |
| `PROTECTED` | A response arrived, but it was an anti-bot page rather than the site. The domain is alive; a non-browser client is not welcome. |
| `DEGRADED` | The site answers, but slowly or with errors. |
| `COLLECTING` | Too new for a verdict. |
| `DOWN` / `TIMEOUT` | No usable response. |

`PROTECTED` is the interesting state for an app: it says nothing about whether
the *API* is usable, because challenge pages are usually applied per path. Anna's
Archive is the clearest example — every HTML page is `PROTECTED`, yet
`/dyn/api/fast_download.json` and `/dyn/md5/inline_info/<md5>` answer JSON
normally from the same host.

## Snapshot, 2026-11-28

| Site | SLUM health | Domains and status | Protection seen |
|---|---|---|---|
| Anna's Archive | UP | `.gl` core, `.pk`, `.gd`, `software.` — all `PROTECTED`; `yqrii5.org`, `wbsg8v.xyz` `UP` | DDoS-Guard on HTML |
| Library Genesis | DEGRADED | `.bz` `DEGRADED`; `.gl`, `.la` `PROTECTED`; `.vg`, `.li` `UP` | Cloudflare on `.gl`/`.la` |
| Z-Library | UP | `.sk` core and six siblings, all `PROTECTED` | DiamWall (`.sk`), Cloudflare (`.gl`/`.gd`) |
| Sci-Hub | UP | `.su` core, `.ru`, `.st`, `.box`, `sci-net.xyz`, `.red` — all `PROTECTED` | DDoS-Guard; robot check on `.ru`/`.su` |
| Randombook | UP | `libgen.pw`, `libgen.me`, `libgen.xyz`, `Randombook.org` — all `PROTECTED` | DiamWall / Cloudflare |
| Other | UP | `welib.org` `PROTECTED`; `fmhy.net` `PROTECTED`; `liber3.eth.limo` `UP`; `library.memoryoftheworld.org` `UP` | Cloudflare (WeLib) |

## The sources

| Doc | What it is | Verdict for PocketLibrary |
|---|---|---|
| [libgen.md](libgen.md) | The five Libgen mirrors the app already uses | Integrated; keep as the baseline |
| [randombook.md](randombook.md) | Libgen front-end with a clean JSON search API and its own file host | **Best second source.** Low effort. Also useful as a download resolver for md5s the mirrors cannot serve |
| [memory-of-the-world.md](memory-of-the-world.md) | Curated Calibre libraries behind an unauthenticated JSON API | **Cheap supplement.** Direct PDF/EPUB URLs, no auth, small catalogue |
| [annas-archive.md](annas-archive.md) | Aggregator over Libgen, Z-Library and SciDB | Medium effort. Member key unlocks a stable JSON download API; without it, HTML is DDoS-Guarded |
| [sci-hub.md](sci-hub.md) | Papers by DOI | Medium effort. No search, DOI-only lookup; one mirror still serves PDFs without a captcha |
| [z-library.md](z-library.md) | Large book catalogue behind an unofficial eAPI | High effort. Needs an account, cookies and a daily quota; bot protection on every host |
| [welib.md](welib.md) | Anna's-Archive-stack aggregator | High effort. Interactive Cloudflare challenge on search and record pages |
| [liber3.md](liber3.md) | ENS + IPFS book index | Medium, but the API gateway did not resolve on the probe network |
| [fmhy.md](fmhy.md) | Wiki of free-media links | Not a source. Useful as an index of other sources |
| [audiobooks.md](audiobooks.md) | Survey: where audiobooks exist over HTTP (none of the tracked sites) | **New format, not a new book source.** Internet Archive first; AudiobookBay is torrent-only |

Suggested order, cheapest first:

1. **Randombook** as a search provider and a resolver (one JSON API, no auth).
2. **Memory of the World** as a second catalogue (one JSON API, no auth).
3. **Anna's Archive** fast-download API behind an optional member key.
4. **Sci-Hub** as a "fetch this DOI" action, separate from book search.
5. Z-Library, WeLib and Liber3 only if a browser-grade challenge solver or a
   user-supplied account is acceptable.

## Reading a source doc

Each doc follows the same shape:

- **Shape** — what the site is and how it relates to the others.
- **Domains** — the hosts and their SLUM status.
- **Search** — endpoint, parameters, response, limits.
- **Record** — how one item is addressed (md5, id, DOI, UUID).
- **Download** — the exact URL chain and what the bytes look like.
- **Protection and limits** — what blocks a non-browser client.
- **Fit** — what an adapter would cost and where it plugs in.
- **Probes** — the commands run and what they returned, dated.

The engineering seam is in [extending-acquisition.md](extending-acquisition.md):
the current `LibgenProvider`, the result model, the download resolver, and a
provider-neutral design that fits each source above.
