# AudiobookBay mirrors: does an Open SLUM for ABB exist?

Probe date **2026-11-29 (UTC)**, from the development host, Chrome 136 desktop and
Android UAs, `HEAD`/`GET` of public pages only. No account, no cookie, no login,
no torrent or audio payload fetched. This extends
[`sources-probe.md`](sources-probe.md) §4 and §6 with the one question those
notes left open: **is there a machine-readable service that tracks AudiobookBay
domains the way SLUM tracks Libgen, Anna's Archive and Z-Library?**

**Short answer: no.** Open SLUM does not list AudiobookBay, and no Open
SLUM-style uptime tracker for it exists. The closest maintained list is a
human-curated array in Jackett's C# source, and the only machine-readable
registry found is a third-party JSON file (`librarr-sources`, MIT) whose ABB
entries are already stale. Neither is an uptime service; both are just domain
lists.

---

## 1. What Open SLUM actually is, and why ABB is not on it

`core/src/acquisition/discovery.rs` consumes `https://open-slum.org/status.json`
(a FlatMonitor deployment, MIT). The snapshot has one object per group and a
`domains` array per group. The live snapshot of 2026-11-29T18:34:03Z contains
exactly six groups:

| Group id | Domains | Any audiobook/torrent site? |
|---|---|---|
| `annas` | annas-archive.gl/.pk/.gd, software.annas-archive.gl, two download hosts | no |
| `libgen` | libgen.bz, .gl, .la, .vg, .li | no |
| `zlibrary` | z-library.sk, z-lib.sk, 1lib.sk, z-lib.gl, z-lib.gd, two access hosts | no |
| `scihub` | sci-hub.ru/.su/.st/.box, sci-net.xyz, sci-hub.red | no |
| `Randombook` | libgen.pw/.me/.xyz, Randombook.org | no |
| `other` | welib.org, fmhy.net, liber3.eth.limo, library.memoryoftheworld.org | no |

The homepage is rendered from the same data and has the same six groups. There
is no `audiobookbay` entry, no torrent group, and no "unknown site" bucket that
would accept it. FlatMonitor's `config/domains.yaml.example` shows that the site
list lives in the deployment's server-side config, not in an API the public can
extend; open-slum.org publishes only the generated snapshot. `robots.txt` is
`User-agent: * / Allow: /`.

So SLUM answers the same question for shadow *libraries* only. It cannot answer
it for ABB, now or by configuration from this app's side.

Other Open SLUM-style trackers checked in the same pass (FlatMonitor
deployments, uptime pages) either do not exist for ABB or are not machine
readable. The searches surfaced only proxy directories and app repositories,
listed below.

---

## 2. Candidate sources, with what they actually return

| Source | URL | What it returns | Maintainer / licence | Last activity | Fetchable at runtime, no browser/login? |
|---|---|---|---|---|---|
| Open SLUM snapshot | `https://open-slum.org/status.json` | JSON, six shadow-library groups | Open SLUM / FlatMonitor, MIT | generated 2026-11-29T18:34Z | **yes**, but has **no ABB group** |
| Prowlarr `Indexers` | `https://github.com/Prowlarr/Indexers` | YAML indexer definitions; v11 has 585, no `audiobookbay.yml` (only `audionews.yml`, `proaudiotorrents.yml`, `thepiratebay.yml` in the audio/torrent space) | Prowlarr team, GPL-3.0 | ABB native indexer deleted 2023-05-08, commit `4990e537ebb1` ("Fixed: AudioBookBay removed") | yes, but nothing ABB to fetch |
| Jackett `AudioBookBay.cs` | `https://raw.githubusercontent.com/Jackett/Jackett/master/src/Jackett.Common/Indexers/Definitions/AudioBookBay.cs` | C# source containing `AlternativeSiteLinks` (6) and `LegacySiteLinks` (10), `requestDelay = 6.1`, selectors | Jackett team, GPL-2.0 | last touched 2025-06-04, commit `149814f881` ("more alternate domains") | yes as text, but it is source code, not a data feed; parsing C# arrays would be a fragile build-time or runtime hack |
| `JeremiahM37/librarr-sources` | `https://raw.githubusercontent.com/JeremiahM37/librarr-sources/main/sources.json` | JSON registry: `audiobookbay.mirrors` (3) + `audiobookbay.trackers` (7), plus other indexers | Librarr project (312★), **MIT** | created 2026-05-13; ABB entry unchanged since creation; repo pushed 2026-11-13 (`update Z-Library domain`) | **yes** — raw JSON, no auth; the only machine-readable ABB registry found |
| torrends.to proxy list | `https://torrends.to/proxy/audiobook-bay` | HTML marketing page; the mirror rows are injected by JavaScript and list `.biz`, `.nl`, `.me`, `audiobookbay.unblockit.lat`, `audiobookbayabb.com` as "online" | Torrends, commercial | claims hourly testing, no visible timestamp | **no** — the raw HTML contains one link; the list needs a browser render. `robots.txt` only disallows `/out/` |
| unblockit | `https://unblockit.app/`, `https://unblockit.li/` | Navigation directory; Books section entry `audiobb` → `audiobb.unblockit.black` | Unblockit, no licence stated | domain rotates; no date | **no** — `audiobb.unblockit.black` and `audiobookbay.unblockit.lat` both `302` to ad-click hosts (`click-v4.*`) on 2026-11-29; not ABB content |
| Community scrapers (`jpdexter101-lang/abb-torznab`, `rusty4444/abb-reveal`, `JamesRy96/audiobookbay-automated`, `kernelzeroday/audiobookbay-cli`, `JaegerMaster/audiobookbay-search`, `BusTAudioBooks`, Cinder extension) | GitHub | Code with one hardcoded base (usually `.lu`/`.is`) or a user-set `ABB_DOMAIN`; none publishes a domain list | individual authors, mostly MIT | 2025-09 → 2026-11 | no list to fetch; a user-set domain is the common pattern |
| r/AudioBookBay | Reddit | Human posts with "current link" | community | continuous | no machine format; out of scope |

### 2.1 The current base list, measured

Each host was fetched over both schemes with a Chrome UA. "Content" means the
response had ABB's front-page title (`Unabridged Audiobooks Free Download`) and
`div.postTitle` rows, not a parked page or an ad redirect.

| Base | Scheme that works | TLS | Content today | Notes |
|---|---|---|---|---|
| `audiobookbay.lu` | **https** | valid | yes, 36 514 B | canonical; `.nl` redirects here |
| `audiobookbay.is` | **http** | certificate expired | yes, 36 514 B | `https` fails verification |
| `audiobookbay.fi` | **http** | certificate expired | yes, 36 514 B | `https` fails verification |
| `audiobookbay.se` | **http** | no SAN match | yes, 36 514 B | `https` fails verification |
| `audiobookbay.ws` | **http** | no SAN match | yes, 36 514 B | `https` fails verification |
| `theaudiobookbay.se` | **http** | no SAN match | yes, 36 514 B | Jackett's "invalid CA cn=nicereads.org" |
| `audiobookbay.nl` | http | no SAN match | redirects to `https://audiobookbay.lu` | redundant |
| `audiobookbay.li` | http | issuer not trusted | **no** — 5 572 B "Redirecting…" shell | Jackett legacy; not a content mirror now |
| `audiobookbay.la` | — | — | NXDOMAIN | Jackett legacy |
| `audiobookbay.net` | https/http | valid | **no** — parked domain page | Jackett legacy |
| `audiobookbay.biz` | http | — | **no** — ad redirect (`click-v4.explorclk.com`) | appears on proxy lists |
| `audiobookbay.me` | https/http | — | **no** — parked (`ww38.audiobookbay.me`) | appears on proxy lists |
| `audiobookbayabb.com` | https | valid | **no** — parked domain listing | Jackett legacy |

The scheme difference matters and is the reason health in the provider is keyed
by **base URL**, not by host: `https://audiobookbay.lu` is the only HTTPS base
that verifies, while every other live base works only over plain HTTP.

### 2.2 What the lists say versus what works

- Jackett's `AlternativeSiteLinks` today is
  `.lu` (https), `.is`, `.se`, `.fi`, `.ws`, `theaudiobookbay.se` (all http).
  That is six of the six live bases, and it is the most accurate list found.
  `LegacySiteLinks` is a graveyard: `.la` is NXDOMAIN, `.nl` is a redirect,
  `.li` is an ad shell, `.net` and `audiobookbayabb.com` are parked.
- `librarr-sources` lists `.lu`, `.li`, `.se`. One live, one dead, and it misses
  `.is`, `.fi`, `.ws` and `theaudiobookbay.se`. It is a good *format* for a
  remote registry but not a good *source of truth* today.
- torrends.to and the unblockit directories are monetised: their "online"
  entries redirect through click trackers. They are not evidence that a domain
  serves ABB.

---

## 3. Verdict

**1. Compile these six bases, with the scheme that works today:**

```text
https://audiobookbay.lu
http://audiobookbay.is
http://audiobookbay.fi
http://audiobookbay.se
http://audiobookbay.ws
http://theaudiobookbay.se
```

They are the cold-start truth. `.lu` is the sticky first choice; the five HTTP
bases are ordered by learned health. The provider learns `tls_ok` per base from
real answers, never assumes HTTPS, and adds `http://<host>` as a session
fallback when an HTTPS base fails with a certificate/TLS error.

**2. Nothing at Open SLUM can be refreshed for ABB.** There is no ABB group in
`status.json`, and open-slum.org does not accept domain submissions through an
API. A "SLUM for ABB" does not exist as of 2026-11-29.

**3. One remote list is worth a best-effort hint, not a dependency.**
`JeremiahM37/librarr-sources/sources.json` is raw JSON, MIT, designed for
`LIBRARR_SOURCES_URL`-style refresh, and reachable without auth. It is stale
today, so the provider treats it as **additive only**: fetch it once per session
in the background with a short timeout, accept only well-formed public
hostnames, add `https://<host>` candidates after the compiled six, cap the
number, and never remove a compiled base or let a hint outrank local health. A
failed fetch is silent (diagnostics only) and must never delay or fail a search.
The provider's `DISCOVERY_URL` constant is the one switch; deleting the call
leaves the compiled list as the whole story.

**4. Do not scrape torrends.to, unblockit or Reddit at runtime.** The first two
are JavaScript/redirect-driven and monetised, the third has no schema. They are
useful for a human deciding whether a domain is alive, not as an input to a
client that promises not to use a browser.

**5. Re-check by hand when the site moves.** The realistic maintenance story is
the one every project in §2 uses: bump one constant when ABB changes domain.
Jackett is the best place to look for the new name because it is actively
maintained and its whole purpose is indexer compatibility. This ticket does not
automate that read: parsing another project's C# source at runtime would couple
the app to Jackett's file layout and GPL-2.0 code for a list that changes a few
times a year.

---

## 4. Method and limits

- `curl` with `-L`, 12–20 s timeouts, a Chrome 136 desktop UA and a Pixel 8
  Android UA for the content checks; one variable changed per probe.
- "Works" means the HTML parsed with a title and `div.postTitle`, not merely a
  `200`. Parked pages, ad redirects and "Redirecting…" shells are called dead
  even when they answer `200`.
- One vantage point. As `sources-probe.md` records, ABB availability is
  per-network: a datacenter or VPN address can be blocked while a mobile carrier
  address is not. The compiled list is therefore a candidate set, and the
  provider's local health is the authority for this device.
- No login, no `downld0`, no `.torrent`, no audio. The only bytes fetched were
  home/search/detail pages and the two JSON documents above.
