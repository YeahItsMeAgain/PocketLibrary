# AudioBookBay clients and integrations — what already exists

Research notes, 2026-11-29. Web/code reading only: no repository was modified, nothing was cloned,
no account was created, no login was attempted, and **no `.torrent` file was downloaded**. The only
live requests made to ABB were: the homepage, two search pages, one search RSS feed, the site feed,
one public detail page, and one unauthenticated GET of a `/downld0` link for which the response was
88 bytes of HTML (status/headers/length recorded, body not followed). See §0.

Everything below is either (a) quoted from a file I opened, with repo + path + commit/date, or
(b) my own measurement, labelled as such. Anything I could not open is marked **unverified**.

---

## 0. Ground truth measured today (2026-11-29)

Chrome 124 UA, datacenter IP, plain `fetch`, no cookies beyond a session the site sets itself.

| Request | Result |
| --- | --- |
| `GET https://audiobookbay.lu/` | `200`, `<title>Unabridged Audiobooks Free Online</title>`, 9 × `<div class="post">`, **no** `re-ab` markers in this response |
| `GET /?s=project+hail+mary&cat=undefined%2Cundefined` | `200`, `<title>Project Hail Mary Audiobook</title>`, 9 posts → answered query |
| `GET /?s=Project+Hail+Mary&cat=undefined%2Cundefined` | `200`, **final URL `https://audiobookbay.lu/`**, `<title>Unabridged Audiobooks Free Online</title>`, 9 posts → capitalised query silently dropped to the front page |
| `GET /feed/` | `200 text/xml`, RSS 2.0, 9 items: `<title>`, `<link>`, `<category>`, `<description>` (format/bitrate/"Shared by"), `media:thumbnail`. **No info hash, no magnet, no `.torrent` URL** |
| `GET /?s=hail+mary&feed=rss2` | `200 text/xml`, 9 items — WordPress search-as-RSS works unauthenticated |
| `GET /abss/a-question-of-blood-book-14-inspector-rebus-ian-rankin/` | `200`; table rows `Info Hash:` + 10 × `Tracker:`; links `/downld0?downfs=…`, `/dedl4-now?teb=…`, `/hi-3dl?downf=…`; **no `magnet:` anywhere in the HTML** |
| `GET /downld0?downfs=34Ian_Rankin___A_Question_of_Blood` (guest, redirects manual) | `200 text/html`, **88 bytes**: `<meta http-equiv='Refresh' content='0; url=https://audiobookbay.lu/member/login.php?r='>` |
| `HEAD https://audiobookbay.lu/downld0…` | not attempted; only the 88-byte HTML above |

Exact detail-page markup (copied verbatim):

```html
<tr>
<td>Info Hash:</td>
<td>0bf036461b09a290997ca8f8d3a85f3cda1adc9c</td>
</tr>
<tr>
<td>Torrent Download</td>
<td><span style='font-weight:bold;font-size:11px;font-family:Arial;display:block;'><a href='/downld0?downfs=34Ian_Rankin___A_Question_of_Blood'>Torrent Free Downloads</a></span></td>
<td style='display:none;'></td>
</tr>
<tr>
<td>Tips</td>
<td>Sometimes the torrent health info isn&#8217;t accurate, so …</td>
</tr>
<tr>
<td>Direct Download</td>
<td><span …><a href='/dedl4-now?teb=34Ian_Rankin___A_Question_of_Blood'>Start Downloads Now</a></span></td>
```

Trackers appear as repeated sibling rows, not a list in one cell:

```html
<tr> <td>Tracker:</td> <td>http://bt.okmp3.ru:2710/announce</td> </tr>
<tr> <td>Tracker:</td> <td>udp://open.stealth.si:80/announce</td> </tr>
…
```

Mirror reachability from this host (2026-11-29):

| Host | HTTPS | HTTP | Note |
| --- | --- | --- | --- |
| `audiobookbay.lu` | 200 | – | works |
| `audiobookbay.nl` | – | 200 | redirects to `https://audiobookbay.lu/` |
| `audiobookbay.is` | **TLS failure** | 200 | no valid cert / no TLS listener |
| `audiobookbay.fi` | **TLS failure** | 200 | " |
| `audiobookbay.se` | **TLS failure** | 200 | " |
| `audiobookbay.li` | **TLS failure** | 200 | " |
| `theaudiobookbay.se` | `ERR_TLS_CERT_ALTNAME_INVALID` | – | broken cert; Jackett notes the same ("invaid CA cn=nicereads.org") |

This matches Jackett's decision to use `http://` for `.is/.se/.fi/.ws` and `https://` only for `.lu`.

---

## (a) Table of every tool found

`pushed_at` / stars / licence come from the GitHub API search of 2026-11-29 unless a commit is cited.
"Not opened" means I only saw repository metadata, never the code — treat those rows as leads.

| Tool | Lang | Repo (path) | Last activity | Licence | How it gets the torrent | Maintained? |
| --- | --- | --- | --- | --- | --- | --- |
| **Jackett** (native indexer) | C# | `Jackett/Jackett` `src/Jackett.Common/Indexers/Definitions/AudioBookBay.cs` | 2025-06-04 (`149814f8`) | GPL-2.0 (repo) | Detail page → `td:contains("Info Hash:") ~ td` → magnet via `MagnetUtil.InfoHashToPublicMagnet` | **Yes** (only maintained indexer-definition implementation) |
| Jackett (old Cardigann YAML) | YAML | same repo, `…/Definitions/audiobookbay.yml` (deleted 2023-02-15) | 2022-12-05 | GPL-2.0 | `download: infohash:` block, same selector | Removed, migrated to C# |
| **Prowlarr** (native indexer) | C# | `Prowlarr/Prowlarr` `src/NzbDrone.Core/Indexers/Definitions/AudioBookBay.cs` | removed 2023-05-08 (`4990e53d`) | GPL-3.0 (repo) | Identical to Jackett's (shared code) | **Removed** |
| **abb-torznab** | Python | `jpdexter101-lang/abb-torznab` | 2026-10-19 | MIT | Scrape detail page → 302 to synthesised magnet; also ships a Prowlarr custom YAML | Yes |
| **abb-reveal** | Python | `rusty4444/abb-reveal` | 2026-11-12 | MIT (LICENSE present) | Reverse proxy that decodes base64 posts for a custom Prowlarr YAML; magnet from hash | Yes |
| **bookorbit ABB plugin** | JS/ESM | `nabukado/bookorbit-audiobookbay-plugin` | 2026-10-12 | AGPL-3.0 | Logs in, fetches real `.torrent` from `/downld0` (bencode bytes); magnet path also implemented | Yes, most rigorous source found |
| **shelfmark** | Python | `calibrain/shelfmark` `shelfmark/release_sources/audiobookbay/` | active (see grep hits) | unverified | Scrape → magnet from Info Hash + trackers | Yes |
| **audiobookbay-automated** | Python/Flask | `JamesRy96/audiobookbay-automated` | 2026-01-23 | MIT | Magnet from Info Hash + page trackers, pushed to qBittorrent/Transmission/Deluge | Yes (273★) |
| **audiobookbay-cli** | **Rust** | `kernelzeroday/audiobookbay-cli` | 2026-06-14 | WTFPL | Login + magnet from hash/trackers; optional `.torrent` save via `href` containing `.torrent`/`/torrent/` | hobby, 0★ |
| **librarr** | Go | `JeremiahM37/librarr` `internal/search/audiobookbay.go` | 2026 (14 grep hits) | unverified | Magnet from detail page; mirrors + fallback trackers from a JSON registry | Yes |
| **TorrentSearch** (Android) | Kotlin | `prajwalch/TorrentSearch` `…/providers/AudioBookBay.kt` | 2026 | unverified | `MagnetUri.RequiresFetch(detailUrl)` → hash from `td:containsOwn(Info Hash:)` | Yes; useful for a mobile client |
| **AudioBookBay-Magnet-Assistant** | JS (WebExtension) | `djfdat/AudioBookBay-Magnet-Assistant` | 2026-03-06 | MIT | In-page parse of table rows → magnet; 5–20 s fetch delay | Yes |
| **audiobookbay-magnet** | JS (extension) | `ArrCee76/audiobookbay-magnet` | 2026-02-22 | none stated | `<tr><td>` label scan → magnet, fallback tracker list | Yes |
| **audiobookbay-search** | JS/Node | `JaegerMaster/audiobookbay-search` | 2025-09-07 | MIT | `#magnetLink` element, else 40-hex scan → magnet | Yes |
| **audiobookbay** (npm pkg) | TS | `licavalentin/audiobookbay` | 2024-04-03 (npm 2.0.6, 2023-09-21) | none stated | Scrape `/audio-books/<id>/` → magnet | **Stale** (old URL scheme, dead domain) |
| **qBittorrent search plugin** | Python | `padmesh6119/Qbit-Plugins` `audiobookbay.py` (by nKlido, v0.4) | 2026-04-02 | MIT-ish header | `fetchTorrentDetails` → hash → magnet with hardcoded trackers | Copy, not upstream |
| **Audiobookbay-Downloader** | Python | `moonblade/Audiobookbay-Downloader` | 2026-11-29 | see repo | **No ABB scraping** — Jackett Torznab `/results` → follows 302 to magnet | Very active (30★) |
| **prettylazylibwrapper** | Python | `bushibot/prettylazylibwrapper` | 2026-11-25 | MIT | Serves its own Torznab ABB bridge | Yes, 0★ |
| **audiobookbay-api** | Python/Django | `phil-bell/audiobookbay-api` | 2020-12-19 | GPL-3.0 | not opened (Django REST wrapper) | Abandoned |
| **bookorbit** (app) | TS | `bookorbit/bookorbit` issue #1824 | 2026 | – | Requests a built-in ABB source; not shipped | Feature request |
| **Prowlarr for Unraid** (fork) | – | Unraid CA app "Prowlarr … adds back AudioBookBay" | – | – | Patched Prowlarr binary | **unverified**, not opened |
| **Readarr / Lidarr / Kapowarr** | C# / Python | – | – | – | **No ABB indexer of their own**; they consume Prowlarr/Jackett Torznab | n/a |
| **jackettless** | Python | `gusperroni/jackettless` | – | – | Cannot run ABB: "Jackett's sites … such as AudioBookBay" are C#, not YAML | unverified beyond README line |
| **auto-torrent** | Python | `oscargavin/auto-torrent` | 2026-10-10 | none | not opened — CLI, aria2 | lead only |
| **Freedify** | – | `BioHapHazard/Freedify` | – | – | not opened — 10 grep hits for `audiobookbay` | lead only |
| **BusTAudioBooks** | – | `AFK-Goblin/BusTAudioBooks` | – | – | not opened — 9 grep hits | lead only |
| **Holester**, **akvedi**, **hibajbali**, **GoldRift**, **audimo**, **masterrarrow**, **AceSea28** | mixed | see §(d) | 2022–2026 | mixed | not opened | leads only |

---

## (b) Per-tool detail

### 1. Jackett — the reference implementation (C#, in-tree)

Repo: <https://github.com/Jackett/Jackett>
Path: `src/Jackett.Common/Indexers/Definitions/AudioBookBay.cs`
Latest commit touching it: `149814f8` (2025-06-04, *"audiobookbay: more alternate domains"*) —
<https://github.com/Jackett/Jackett/commit/149814f8812c2e956777ed259caf2a4798a4c673>
History of interest: `fc79f23d` (2023-02-15) *"audiobookbay: migrate to C#. resolves #8687"*;
`fdb2e68e` (2023-02-26) *"increase requestDelay (#14099)"*; `58c73770` (2021-09-16)
*"use download block infohash"*; `72f9c24a` (2019-07-27) *"loginbeforedownload. resolves #5702"*.

**Domains, with the reason for each scheme** (note the `//` comments Jackett keeps):

```csharp
public override string SiteLink { get; protected set; } = "https://audiobookbay.lu/";
public override string[] AlternativeSiteLinks => new[]
{
    "https://audiobookbay.lu/",
    "http://audiobookbay.is/",
    "http://audiobookbay.se/",
    "http://audiobookbay.fi/",
    "http://audiobookbay.ws/",
    "http://theaudiobookbay.se/",
};
public override string[] LegacySiteLinks => new[]
{
    "https://audiobookbay.la/",
    "http://audiobookbay.net/",
    "http://audiobookbay.nl/", // redirects to .lu
    "https://audiobookbay.nl/", // redirects to .lu
    "http://audiobookbayabb.com/",
    "https://audiobookbay.fi/", // redirects to http
    "https://audiobookbay.li/",
    "https://audiobookbay.se/", // redirectds to http
    "https://theaudiobookbay.se/", // invaid CA cn=nicereads.org
    "https://audiobookbay.is/" // redirects to http
};
```

**Rate limiting is explicit**: `webclient.requestDelay = 6.1;` (6.1 s between requests, raised from 2 s
in `fdb2e68e`). `PageSize => 9` (the site shows 9 cards today; the old YAML comment said 7).

**Search** — query is stripped of non-word chars and lowercased, `tt=1` is always sent, and only
pages 1–2 are fetched (the YAML used to walk pages 1–5):

```csharp
searchString = Regex.Replace(searchString, @"[\W]+", " ").Trim().ToLower();
queryParameters.Set("s", searchString);
queryParameters.Set("tt", "1");
...
var pageUrls = new HashSet<string> { _siteLink, _siteLink + "page/2/" };
// searchUrl += $"?{queryParameters.GetQueryString()}"  →  /?s=the+hobbit&tt=1
```

**Row selector and field regexes**:

```csharp
var rows = dom.QuerySelectorAll("div.post:has(div[class=\"postTitle\"])");
var detailsLink = row.QuerySelector("div.postTitle h2 a")?.GetAttribute("href")?.Trim().TrimStart('/');
var title = row.QuerySelector("div.postTitle")?.TextContent.Trim();
// Format: (.+) \/            Bitrate: (.+)File
// File Size: (.+?)s?$        Posted: (\d{1,2} \D{3} \d{4})  ("d MMM yyyy")
// div.postInfo first child text → "Category: X;Y;Z" split on ';'
```

**Base64-obfuscated result cards** are re-inflated before parsing (same as the old YAML engine and
Prowlarr):

```csharp
var hidden = dom.QuerySelectorAll("div.post.re-ab");
foreach (var element in hidden)
{
    var body = dom.CreateElement<IHtmlDivElement>();
    body.ClassList.Add("post");
    body.InnerHtml = Encoding.UTF8.GetString(Convert.FromBase64String(element.TextContent));
    element.Parent.ReplaceChild(body, element);
}
```

**Download = synthesised magnet from the detail page** (this is the whole trick):

```csharp
public override async Task<byte[]> Download(Uri link)
{
    var response = await RequestWithCookiesAsync(link.ToString());
    var dom = new HtmlParser().ParseDocument(response.ContentString);

    var hash = dom.QuerySelector("td:contains(\"Info Hash:\") ~ td")?.TextContent.Trim();
    if (hash == null) throw new Exception($"Failed to fetch hash from {link}");

    var title = dom.QuerySelector("div.postTitle h1")?.TextContent.Trim();
    title = StringUtil.MakeValidFileName(title, '_', false);

    var magnet = MagnetUtil.InfoHashToPublicMagnet(hash, title);
    return await base.Download(magnet);
}
```

`MagnetUtil` (master, `src/Jackett.Common/Utils/MagnetUtil.cs`) — note the tracker list is Jackett's
own, **not** the site's; the site's `Tracker:` rows are ignored:

```csharp
private static readonly NameValueCollection _Trackers = new NameValueCollection
{
    {"tr", "udp://tracker.opentrackr.org:1337/announce"},
    {"tr", "udp://open.demonii.com:1337/announce"},
    {"tr", "udp://open.stealth.si:80/announce"},
    {"tr", "udp://tracker.torrent.eu.org:451/announce"},
    {"tr", "udp://vito-tracker.space:6969/announce"},
    {"tr", "udp://vito-tracker.duckdns.org:6969/announce"},
    {"tr", "udp://tracker.theoks.net:6969/announce"},
    {"tr", "udp://tracker.srv00.com:6969/announce"},
    {"tr", "udp://tracker.qu.ax:6969/announce"},
    {"tr", "udp://tracker.corpscorp.online:80/announce"}
};
// comment in source: "Update best trackers from https://github.com/ngosang/trackerslist"
public static Uri InfoHashToPublicMagnet(string infoHash, string title)
    => new Uri($"magnet:?xt=urn:btih:{infoHash}&dn={WebUtilityHelpers.UrlEncode(title, Encoding.UTF8)}&{_TrackersEncoded}");
```

So: **Jackett never logs in, never fetches a `.torrent`, and never uses a hash cache.** It builds a
magnet and lets the client fetch metadata from the swarm.

#### 1a. The archived Cardigann YAML (useful because it is the shape Prowlarr consumes)

Path at its last revision: `src/Jackett.Common/Definitions/audiobookbay.yml`, commit before the C#
migration `0d3bc6a5` (2022-12) —
<https://raw.githubusercontent.com/Jackett/Jackett/0d3bc6a5035acc3dd70c2a96a19b326d934b5a57/src/Jackett.Common/Definitions/audiobookbay.yml>

```yaml
id: audiobookbay
type: public
requestDelay: 2
download:
  infohash:
    hash:
      selector: td:contains("Info Hash:") ~ td
      filters:
        - name: regexp
          args: ([A-F|a-f|0-9]{40})
    title:
      selector: h1
      filters:
        - name: trim
        - name: validfilename

search:
  paths:
    # with just 7 results per page, try to grab up to 35 results
    - path: "{{ if .Keywords }}?s={{ .Keywords }}&tt=1{{ else }}{{ end }}"
    - path: "page/2/{{ if .Keywords }}?s={{ .Keywords }}&tt=1{{ else }}{{ end }}"
    … pages 3–5 …
  rows:
    selector: div.post:has(div[class="postTitle"])
    filters:
      - name: andmatch
  fields:
    category:  { selector: div.postInfo,   regexp: "Category: (.+?)\\s" }
    _format:   { selector: div.postContent, regexp: "Format: (.+?) /" }
    _bitrate:  { selector: div.postContent, regexp: "Bitrate: (.+?)File" }
    title:     { selector: div.postTitle,  append: " [{{ .Result._format }}] [{{ .Result._bitrate }}]" }
    details:   { selector: div.postTitle h2 a, attribute: href }
    download:  { selector: div.postTitle h2 a, attribute: href }   # ← detail page, not a file
    date:      { selector: div.postContent, regexp: "(\\d{1,2} \\D{3} \\d{4})", dateparse: "2 Jan 2006" }
    size:      { selector: div.postContent, regexp: "File Size: (.+?)$" }
    seeders:   { text: 1 }      # ABB publishes no swarm counts
    leechers:  { text: 1 }
```

The `download:` value is deliberately the **detail-page URL**; Cardigann's `download: infohash:` block
then turns it into a magnet at grab time. This is the pattern to copy for a Torznab-ish design:
search results carry a *pointer*, and the magnet is materialised only on grab.

#### 1b. History of the login gate (Jackett)

The 2019 YAML — `72f9c24a` (2019-07-27), <https://raw.githubusercontent.com/Jackett/Jackett/72f9c24a/src/Jackett.Common/Definitions/audiobookbay.yml>
— declared the tracker `semi-private` and did automate a login:

```yaml
type: semi-private
login:
  path: member/login.php
  form: form[action$="/member/login.php"]
  method: post
  inputs:
    username: "{{ .Config.username }}"
    password: "{{ .Config.password }}"
    login: "Login"
  error:
    - selector: td.embedded:has(h2:contains("Invalid"))
download:
  method: get
  before:
    path: member/login.php
    method: "post"
    inputs:
      username: "{{ .Config.username }}"
      password: "{{ .Config.password }}"
...
  download:
    selector: a[href^="/dl-now?f="]
    attribute: href
    filters:
      - name: replace
        args: ["/dl-now?f=", "/download?f="]
```

So the login requirement was historically real: the old grab path was `/download?f=…`, which needed a
session. Jackett dropped it in favour of the infohash magnet (`58c73770`, 2021-09-16). By December 2022
the YAML has **no** `login:` block at all and `type: public`. This is exactly the boundary our app
relies on: the search and detail pages are anonymous; only `/downld0` is member-gated.

---

### 2. Prowlarr — removed, and why

- Prowlarr ships **no** AudioBookBay indexer today. `definitions/v11` contains 585 YAMLs and none match
  `audio` except `audionews.yml` and `proaudiotorrents.yml` (checked 2026-11-29 via
  <https://api.github.com/repos/Prowlarr/Indexers/contents/definitions/v11>).
- It used to be a **native C# indexer**, not YAML: `src/NzbDrone.Core/Indexers/Definitions/AudioBookBay.cs`
  in `Prowlarr/Prowlarr`. Removed by commit `4990e537` — *"Fixed: AudioBookBay removed"*, 2023-05-08 —
  <https://github.com/Prowlarr/Prowlarr/commit/4990e537ebb1db2c9c97bb20d3a927deb58da255>.
  The file before deletion (parent `f8111ac7`) is near-identical to Jackett's, including
  `td:contains("Info Hash:") ~ td`, `div.post.re-ab` base64 decoding, `?s=…&tt=1`, pages 1–3, and
  `MagnetLinkBuilder.BuildPublicMagnetLink(hash, title)` in `Download()`.
- Maintainer confirmation: HalianElf on `Prowlarr/Indexers#1072` (2026-09-30) — *"ABB was removed from
  Prowlarr so you're using a non official version and won't get support here"* —
  <https://github.com/Prowlarr/Indexers/issues/1072>.
- Earlier issue worth reading for behaviour: `Prowlarr/Prowlarr#2010` (2024-01-30) *"Prowlarr -> Jackett
  -> AudiobookBay results in The 'magnet' scheme is not supported."* — i.e. the magnet-synthesis path
  can break a downstream client that only accepts `.torrent`. (Title only; body not opened.)

**Consequence for us:** there is no upstream YAML to copy. The two community YAMLs below are the
current best "Prowlarr definition" artefacts.

---

### 3. abb-torznab — the most explicit write-up of the blocking behaviour

Repo: <https://github.com/jpdexter101-lang/abb-torznab>, MIT, last push 2026-10-19.
Files: `abb_torznab/scraper.py`, `prowlarr/audiobook-bay.yml`, `docs/HOW-IT-WORKS.md`.

`docs/HOW-IT-WORKS.md` states four gates and their fixes:

| Block | What you see | Fix |
| --- | --- | --- |
| VPN exit blocked | Every ABB address times out | route ABB only through a non-VPN proxy |
| Bot user agent | `404 Not Found` from Prowlarr, `200` in a browser | send a normal Chrome UA |
| Capital letters | searches return the front page | lowercase the query |
| No magnet in results | hash only on the book page | open the book page on grab, build a magnet |

`scraper.py` header comments and constants:

```python
# ABB answers 404 to non-browser user agents.
USER_AGENT = ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
              "(KHTML, like Gecko) Chrome/124.0 Safari/537.36")

DEFAULT_MIRRORS = [
    "audiobookbay.lu", "audiobookbay.is", "audiobookbay.fi", "audiobookbay.se",
    "audiobookbay.li", "audiobookbay.nl", "theaudiobookbay.se",
]
DEFAULT_TRACKERS = ["udp://tracker.opentrackr.org:1337/announce",
                    "udp://tracker.torrent.eu.org:451/announce",
                    "udp://open.stealth.si:80/announce"]
```

Search path construction, with the case rule stated twice:

```python
def search_path(query: str, page: int = 1) -> str:
    # ABB ignores searches containing capitals and serves its front page instead.
    q = urllib.parse.quote_plus(query.strip().lower())
    prefix = f"/page/{page}" if page > 1 else ""
    return f"{prefix}/?s={q}" if q else (prefix + "/")
```

Mirror failover keeps the winner sticky:

```python
def get(self, path_and_query: str) -> tuple[str, str]:
    order = [self.active] + [m for m in self.mirrors if m != self.active]
    for host in order:
        try:
            html = self._get(f"https://{host}" + path_and_query)
        except (urllib.error.URLError, TimeoutError, OSError) as e:
            log.warning("mirror %s failed: %s", host, e); continue
        if host != self.active:
            log.info("switching active mirror to %s", host)
            self.active = host
        return html, f"https://{host}"
```

Detail-page parse (label-exact, then a strict hash check):

```python
for td in soup.select("td"):
    label = td.get_text(strip=True)
    nxt = td.find_next_sibling("td")
    if not nxt: continue
    if label == "Info Hash:":
        infohash = nxt.get_text(strip=True).lower()
    elif label == "Tracker:":
        trackers.append(nxt.get_text(strip=True))
if not infohash or not re.fullmatch(r"[0-9a-f]{40}", infohash):
    raise ValueError("no info hash on details page")
```

Its Prowlarr custom YAML (`prowlarr/audiobook-bay.yml`, `id: audiobook-bay`) is the closest thing to an
official definition today:

```yaml
search:
  headers:
    User-Agent: ["Mozilla/5.0 (Windows NT 10.0; Win64; x64) … Chrome/124.0 Safari/537.36"]
  paths:
    - path: /
  # ABB redirects searches containing capitals to its front page.
  keywordsfilters:
    - name: tolower
  inputs:
    s: "{{ .Keywords }}"
  rows:
    selector: div.post:has(div.postTitle h2 a)
  fields:
    title:    { selector: div.postTitle h2 a }
    details:  { selector: div.postTitle h2 a, attribute: href }
    download: { selector: div.postTitle h2 a, attribute: href }
    poster:   { selector: div.postContent img, attribute: src }
    date:     { selector: 'div.postContent p[style="text-align:center;"]',
                regexp: 'Posted: (\d{1,2} \w{3,4} \d{4})', replace: ["Sept","Sep"], dateparse: "d MMM yyyy" }
    size:     { selector: 'div.postContent p[style="text-align:center;"]',
                re_replace: ["\\s+"," "], regexp: 'File Size: ?([\d\.]+ ?[KMGT]B)' }
    seeders:  { text: 1 }
download:
  infohash:
    hash:
      selector: 'td:contains("Info Hash:") + td'
    title:
      selector: h1
```

---

### 4. abb-reveal — the base64-card problem

Repo: <https://github.com/rusty4444/abb-reveal>, MIT, last push 2026-11-12.
It is a reverse proxy in front of ABB; the Prowlarr YAML's `links:` points at the proxy, not the site.

`reveal.py` docstring states the mechanism precisely:

```
Some listing rows arrive as <div class="post re-ab" style="display:none;">BASE64</div>.
The decoded text is the post's inner HTML (title, size, link), not a replacement for
the outer div. Cardigann matches div.post:has(div.postTitle h2 a), so the outer
post element has to stay.
```

Core decode, tolerant of whitespace and repeated passes:

```python
RE_AB = re.compile(
    r"(?is)"
    r"(<(?P<tag>[a-zA-Z][\w:-]*)\b[^>]*?\bclass\s*=\s*(?P<q>[\"'])[^\"']*\bre-ab\b[^\"']*(?P=q)[^>]*>)"
    r"(?P<body>[^<]*)"
    r"</(?P=tag)\s*>"
)
def try_decode(body: str) -> str | None:
    raw = re.sub(r"[^A-Za-z0-9+/=]", "", body)
    if len(raw) < 32: return None
    raw += "=" * (-len(raw) % 4)
    html = base64.b64decode(raw, validate=True).decode("utf-8", "replace")
    if "<" not in html: return None
    return html
```

**Important nuance:** I did not see `re-ab` in the homepage, search page or detail page I fetched today
(0 occurrences in three responses). It appears to be intermittent (A/B or load-dependent). The projects
that handle it treat it as normal: Jackett, Prowlarr (before removal), shelfmark, kernelzeroday's Rust
CLI, and abb-reveal all decode it.

`kernelzeroday/audiobookbay-cli` handles it with a much blunter string splice
(`src/main.rs`, `decode_base64_posts`), keyed on the literal marker
`class="post re-ab" style="display:none;">` — proof the class name is stable:
`re-ab` + `display:none;` on a `div.post`.

---

### 5. bookorbit plugin — the only code that documents the member `.torrent` endpoint

Repo: <https://github.com/nabukado/bookorbit-audiobookbay-plugin>, AGPL-3.0, last push 2026-10-12.
`indexers/audiobookbay/index.mjs` (57 KB) + `ARCHITECTURE.md` + synthetic fixtures.
`ARCHITECTURE.md` says every fact was *measured against the live site on 2026-10-12*.

Measured facts it records (all consistent with what I saw today):

- **Search is case-sensitive** (`?s=Baldur` → front page; `?s=baldur` → results). Queries **AND**, so
  shorter queries work better; it tries `decorated → title+author → title → word → word`.
- **A dropped search returns HTTP 200 with the front page**, and the only reliable signal is `<title>`:
  answered = `"<Query> Audiobook"` (or `…, Page N`), dropped = `"Unabridged Audiobooks Free Online"`.
  It explicitly notes `response.url` is *not* reliable (the site sometimes reports the bare homepage
  while returning results) — while `shelfmark`'s code does use the homepage redirect as the signal.
  My probe today saw the redirect happen, so both signals exist at different times; **the `<title>`
  check is the safe one**.
- **Rate limiting on bursts**: "Single requests a few seconds apart are answered indefinitely; requests
  arriving back to back make the site answer its front page instead of results." Default 1 s pacing,
  minimum enforced.
- Transient `500`s are normal; retried once.
- **PHPSESSID warm-up**: a homepage GET first, best effort (the homepage answered 500 for them while
  `/?s=` worked).
- Typographic punctuation: WordPress outputs curly quotes but the index matches the stored ASCII text,
  so `’`, `–`, `…` must be folded back before searching.

The five download affordances on a detail page (their table, verbatim):

| Link label | Path | Behaviour |
| --- | --- | --- |
| **Torrent Download** | `/downld0?downfs=…` | **Member:** `200 application/x-bittorrent`, bencode, `content-disposition: attachment; filename="<id>.torrent"`. **Guest:** 88 bytes of HTML pointing at the login form. |
| Torrent Download (icon) | `/dodl3-no?dow=…` | 302 to `cyberpour.com`, a paid signup service |
| Start Direct Download | `/dedl4-now?teb=…` | 302 to `cyberpour.com` |
| Download Files Now | `/hi-3dl?downf=…` | 302 to `cyberpour.com` |
| (icons) | `/ddeaatr`, `/dl-14-days-trial` | 302 to an affiliate tracker |

I independently confirmed the guest half of that table: **88 bytes**, `text/html`, body
`<meta http-equiv='Refresh' content='0; url=https://audiobookbay.lu/member/login.php?r='>`.

Login is `POST /member/login.php` with `username`, `password`, optional `_formkey_` taken from the form
page; a 302 is success, a 200 that still contains `name="password"` is a rejection. Login is required
**only** for that one grab path — its own `resolveMagnet()` works anonymously:

```js
async function resolveMagnet(release, config, host, signal) {
  const detailUrl = detailUrlOf(release, config, host);
  const response = await request(config, host, detailUrl, { signal });
  const html = await response.text();
  const hash = infoHashFromHtml(html);
  if (!hash) throw host.fail('error', 'AudiobookBay detail page stated no usable info hash');
  const trackers = trackersFromHtml(html);
  return buildMagnet(hash, trackers.length > 0 ? trackers : DEFAULT_TRACKERS);
}

export function buildMagnet(hash, trackers) {
  const clean = String(hash ?? '').replace(/\s+/g, '').toUpperCase();
  if (!/^[0-9A-F]{40}$/.test(clean) && !/^[0-9A-F]{64}$/.test(clean)) throw new Error('invalid info hash');
  const parts = [`magnet:?xt=urn:btih:${clean}`];
  for (const tracker of trackers ?? []) { const v = String(tracker).trim(); if (v) parts.push(`tr=${encodeURIComponent(v)}`); }
  return parts.join('&');
}
```

Hash extraction, with the servicing of the "lowercase / split across lines" quirk and an in-page magnet
fallback:

```js
export function infoHashFromHtml(html) {
  for (const row of detailRows(html)) {
    const hash = normalizeHash(row.value);
    if (hash) return hash;
    if (!/^info\s*hash$/i.test(row.label.replace(/\s+/g, ' ').trim())) continue;
    const next = normalizeHash(row.value) ?? normalizeHash(row.label);
    if (next) return next;
  }
  // Fallback: a magnet posted on the page (for example in a comment) still identifies the torrent.
  const magnet = /magnet:\?[^\s"'<>]*xt=urn:btih:([0-9a-zA-Z]{40,64})/i.exec(html);
  if (magnet) return normalizeHash(magnet[1]);
  return null;
}
function normalizeHash(value) {
  const clean = String(value ?? '').replace(/\s+/g, '').toUpperCase();
  if (/^[0-9A-F]{40}$/.test(clean) || /^[0-9A-F]{64}$/.test(clean)) return clean;
  return null;
}
```

Note the `detailRows()` helper: it walks `<tr>`/`<td>` pairs and returns `{label, value, colspan, single}`;
`trackersFromHtml()` accepts a URL-shaped cell in *either* the value or the label and requires no
whitespace — robust to the "one tracker per row" markup I saw.

Its fixtures (`fixtures/README.md`) are a checklist worth mirroring in our test suite, because they pin
"shapes that have caused a real bug": `detail-login-gate.html` (HTML, not bencode),
`detail-magnet-fallback.html`, `detail-messy-hash.html`, `detail-no-hash.html`,
`detail-single-file.html` vs `detail-torrent-page.html` (multifile marker + file table),
`search-dom-drift.html`, `search-typographic-title.html`. All synthetic, deliberately.

---

### 6. shelfmark — the source bookorbit ported from

Repo: <https://github.com/calibrain/shelfmark> (Python). Paths:
`shelfmark/release_sources/audiobookbay/{scraper,source,handler,settings}.py`.
Found via grep.app (`calibrain/shelfmark` has 32 hits for `audiobookbay`). Stars/last-commit not
captured (GitHub API rate limit hit); treat as **unverified** except for the code I read.

Behaviour that matters:

- Base64 cards: `_decode_post()` skips anything shorter than 32 chars, base64-decodes with
  `validate=True`, and only accepts the result if `"postTitle" in html` — a cheaper validity test than
  abb-reveal's.
- Search URL builder, with the legacy category param:

```python
# Page 1 uses ABB's root search endpoint; pagination continues via /page/{n}/.
if page <= 1: url = f"https://{hostname}/?s={query_encoded}"
else:         url = f"https://{hostname}/page/{page}/?s={query_encoded}"
if include_legacy_category:
    return f"{url}&cat={LEGACY_CATEGORY_QUERY}"     # LEGACY_CATEGORY_QUERY = "undefined%2Cundefined"
```

- Rate limit is a config knob: `config.get("ABB_RATE_LIMIT_DELAY", 1.0)` seconds.
- It *does* use the homepage-redirect signal (`_is_homepage_redirect`) and refreshes the session and
  retries page 1 when it happens — the opposite conclusion from bookorbit on `response.url`, but the
  same remedy.
- Magnet only; no login, no `.torrent`:

```python
info_hash = re.sub(r"\s+", "", info_hash).upper()
if not re.match(r"^[0-9A-F]{40}$|^[0-9A-F]{64}$", info_hash):
    magnet_match = re.search(r"magnet:\?xt=urn:btih:([0-9a-fA-F]{40,64})", detail_html)
    …
tracker_params = "&".join(f"tr={quote(tracker)}" for tracker in trackers)
magnet_link = f"magnet:?xt=urn:btih:{info_hash}&{tracker_params}"
```

Its `DEFAULT_TRACKERS` are the stale 2016-era list (`tracker.openbittorrent.com:80`,
`tracker.ccc.de:80`, `tracker.coppersurfer.tk:6969`, …) — most of those are dead; do not copy.

---

### 7. JamesRy96/audiobookbay-automated — 273★, "no account needed"

Repo: <https://github.com/JamesRy96/audiobookbay-automated>, MIT, last push 2026-01-23. Flask app +
qBittorrent/Transmission/Deluge push. README states the position plainly:

> **No AudioBook Bay Account Needed**: The app automatically generates magnet links from the displayed
> infohashes and push them to your torrent client for downloading.

Search loop (note: no `tt=1`, no `cat=`, `+` for spaces, walks `PAGE_LIMIT` pages, stops on empty):

```python
for page in range(1, max_pages + 1):
    url = f"https://{ABB_HOSTNAME}/page/{page}/?s={query.lower().replace(' ', '+')}"
    response = requests.get(url, headers=headers, timeout=15)
    soup = BeautifulSoup(response.text, "html.parser")
    posts = soup.select(".post")
    if not posts: break
    for post in posts:
        title_element = post.select_one(".postTitle > h2 > a")
        …
        details_paragraph = post.select_one(".postContent p[style*='text-align:center']")
        post_date_match = re.search(r"Posted:\s*([^<]+)", details_html)
        format_match = re.search(r"Format:\s*<span[^>]*>([^<]+)</span>", details_html)
        file_size_match = re.search(r"File Size:\s*<span[^>]*>([^<]+)</span>\s*([^<]+)", details_html)
```

Magnet, using the site's own trackers (found by matching **any** `td` whose text looks like a URL, which
is a neat shortcut around the `Tracker:` label):

```python
info_hash_row = soup.find("td", string=re.compile(r"Info Hash", re.IGNORECASE))
info_hash = info_hash_row.find_next_sibling("td").text.strip()
tracker_rows = soup.find_all("td", string=re.compile(r"udp://|http://", re.IGNORECASE))
trackers = [row.text.strip() for row in tracker_rows] or [ …fallback list… ]
trackers_query = "&".join(f"tr={requests.utils.quote(tracker)}" for tracker in trackers)
magnet_link = f"magnet:?xt=urn:btih:{info_hash}&{trackers_query}"
```

No `dn=` — works, but clients then name the torrent from metadata only.

---

### 8. kernelzeroday/audiobookbay-cli — the Rust precedent

Repo: <https://github.com/kernelzeroday/audiobookbay-cli>, WTFPL, last push 2026-06-14. One file,
`src/main.rs`, 33 KB, deps `reqwest` (blocking, cookies), `scraper`, `base64`, `clap`, `toml`.
It **does** log in (`POST /member/login.php`, `username`/`password` from `config.toml` or env), so its
grab path is not ours — but the scraping and mirror machinery is directly transplantable.

```rust
const MIRRORS: &[&str] = &[
    "https://audiobookbay.lu", "https://audiobookbay.se", "https://audiobookbay.nl",
    "https://audiobookbay.li", "https://audiobookbay.is", "https://audiobookbay.fi",
];
```

Mirror probing is concurrent, first wins, and the winner is cached to
`~/.config/audiobookbay/mirror`:

```rust
let winner: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
thread::scope(|s| {
    for &mirror in MIRRORS {
        s.spawn(move || {
            if winner.lock().unwrap().is_some() { return; }
            if let Ok(resp) = client.get(mirror).send() {
                if let Ok(html) = resp.text() {
                    if is_valid_abb_html(&html) { …*w = Some(mirror.to_string())… }
                }
            }
        });
    }
});
fn is_valid_abb_html(html: &str) -> bool {
    let lower = html.to_lowercase();
    lower.contains("audiobookbay") || lower.contains("audiobook bay") || lower.contains("member/login")
}
```

Search URL (lowercased, `%20`-encoded rather than `+`), and a session-expiry signal taken from the URL:

```rust
let url = if page > 1 { format!("{}/page/{}/?s={}", base_url, page, urlencoding(&query_lower)) }
          else         { format!("{}/?s={}", base_url, urlencoding(&query_lower)) };
…
if !final_url.contains("?s=") && !final_url.contains("&s=") { bail!("session_expired"); }
if lower.contains("nothing found") || lower.contains("no post found") { return Ok(String::new()); }
```

Detail parsing walks the flat `td` list and looks at `i + 1` (simple and effective for this markup):

```rust
const FALLBACK_TRACKERS: &[&str] = &[ "udp://tracker.opentrackr.org:1337/announce", … 11 entries … ];

let tds: Vec<_> = doc.select(&td_sel).collect();
for (i, td) in tds.iter().enumerate() {
    let text: String = td.text().collect();
    if text.contains("Info Hash") {
        if let Some(next_td) = tds.get(i + 1) {
            let hash = next_td.text().collect::<String>().trim().to_string();
            if hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()) { info_hash = hash; }
        }
    }
    if text.contains("Tracker") && !text.contains("Info Hash") {
        …split the sibling cell on newlines, keep lines starting udp:// http:// https://…
    }
}
```

Torrent-link discovery, if one ever wants a `.torrent` without a cache:

```rust
for a in doc.select(&a_sel) {
    if let Some(href) = a.value().attr("href") {
        if href.contains(".torrent") || href.contains("/torrent/") { torrent_url = …; break; }
    }
}
```

Caveat: this is a hobby repo (0★, no tests beyond unit tests) and its `torrent_url` heuristic finds
nothing on today's `/abss/` pages (the only torrent-ish link is `/downld0?downfs=…`, which contains
neither `.torrent` nor `/torrent/`).

---

### 9. The browser-extension family (magnet only, no networking)

- **djfdat/AudioBookBay-Magnet-Assistant** (MIT, 2026-03-06) — clearest selector/domain constants:

```js
const ABB_DOMAINS = ["audiobookbay.lu","audiobookbay.li","audiobookbay.fi","audiobookbay.nl","audiobookbay.is","audiobookbay.se"];
const FETCH_DELAY_MIN_MS = 5000, FETCH_DELAY_MAX_MS = 20000;   // clamped
const SELECTORS = {
  isSinglePost: [".postContent > table"],
  postTitle: [".postTitle"],
  titleCandidates: [".postTitle h1", ".postTitle"],
  postRows: [".postContent table tr", ".torrent_info tr"],
  listLinks: [".postTitle a"],
  nativeMagnetLink: ["#magnetLink"]
};
const PARSER_FALLBACKS = { infoHashLabels: ["info hash","hash"], trackerLabels: ["tracker","announce url","announce"] };
```

  Label matching is normalised (`lowercase`, strip trailing `:`) and alias-based; magnet assembled as
  `magnet:?xt=urn:btih:<hash>&dn=<title>&tr=…` with trackers optional. It polls detail pages only on
  hover/click by default ("Always" was removed to avoid background fetching).

- **ArrCee76/audiobookbay-magnet** (2026-02-22) — same table-row idea, but title comes from
  `document.title.split('|')[0]` with an `h2` fallback, hash regex accepts **40 or 64 hex**, and it has a
  5-entry fallback tracker list. Worth copying: the `_64` acceptance and the title-from-`<title>`
  fallback (the detail page `<title>` is `<Book> Audiobook M4B`).

- **JaegerMaster/audiobookbay-search** (MIT, 2025-09-07) — the only project that reads a `#magnetLink`
  element, with a full-document 40-hex scan as fallback:

```js
const magnetElement = $('#magnetLink');
if (magnetElement.length > 0) magnetHash = magnetElement.text().trim();
if (!magnetHash) {
  $('*').each((_, el) => {
    const text = $(el).text().trim();
    if (text.match(/^[a-fA-F0-9]{40}$/)) { magnetHash = text; return false; }
  });
}
```

  I found **no** `id="magnetLink"` in the detail page I fetched today (no `magnet:` at all), so this is
  either legacy markup or client-side injected — treat as **unreliable**. Its search URL uses
  `/page/${page}/?s=…&cat=undefined%2Cundefined` and quotes each term.

---

### 10. librarr (Go) — mirrors/trackers treated as runtime data

Repo: <https://github.com/JeremiahM37/librarr>, file `internal/search/audiobookbay.go`.
Defaults live in `internal/sources/sourcestest/sources.json`:

```json
"audiobookbay": {
  "mirrors": ["audiobookbay.lu", "audiobookbay.li", "audiobookbay.se"],
  "trackers": ["udp://tracker.opentrackr.org:1337/announce", "udp://open.stealth.si:80/announce",
               "udp://exodus.desync.com:6969/announce", "udp://tracker.torrent.eu.org:451/announce",
               "udp://tracker.tiny-vps.com:6969/announce", "udp://tracker.dler.org:6969/announce",
               "http://tracker.files.fm:6969/announce"]
}
```

Search sends a full browser header set (it notes a Bot-UA `404`) and lowercases:

```go
// ABB redirects capitalized queries to its home page instead of results.
q.Set("s", strings.ToLower(query))
q.Set("tt", "1")
…
req.Header.Set("User-Agent", abbBrowserUserAgent)
req.Header.Set("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8")
req.Header.Set("Accept-Language", "en-US,en;q=0.9")
req.Header.Set("Upgrade-Insecure-Requests", "1")
req.Header.Set("Accept-Encoding", "identity")
```

`ResolveABBMagnet` is a fallback-heavy implementation: it tries `tr`/`td` parsing first, then a regex over
the whole document (`(?i)Info\s*Hash:[^\r\n]*?(?:<td[^>]*>)?\s*([0-9a-fA-F]{40})`), then a bare 40-hex
word-boundary scan; trackers via `<td>((?:udp|http)://[^<]+)</td>`; `dn` from `<h1>`. It refuses to run
without a configured mirror/tracker list, explicitly to avoid "a stale fallback".

---

### 11. prajwalch/TorrentSearch (Kotlin/Android) — closest analogue to our target platform

Repo: <https://github.com/prajwalch/TorrentSearch>, path
`app/src/main/kotlin/com/prajwalch/torrentsearch/providers/AudioBookBay.kt`.

Its design is exactly "list page → provisional result → fetch magnet lazily on tap":

```kotlin
override suspend fun search(query: String, category: Category): List<Torrent> {
    val requestUrl = "$url/?s=$query"                 // url = "https://audiobookbay.lu"
    val responseHtml = networkClient.getText(requestUrl)
    return resultsPageParser.parse(html = responseHtml, pageUrl = requestUrl)
}

private const val LIST_ITEM = "div.post"
private const val TORRENT_NAME = "div.postTitle > h2 > a"
private const val TORRENT_INFO = "div.postContent > p:nth-child(3)"
…
magnetUri = MagnetUri.RequiresFetch(detailsPageUrl)
```

Detail parse, with the selector that matters:

```kotlin
private const val TORRENT_NAME = "div.postTitle > h1"
private const val INFO_HASH   = "td:containsOwn(Info Hash:)"
private const val SIZE        = "td:containsOwn(File Size:)"
private const val SIZE_ALT    = "td:containsOwn(Combined File Size:)"
private const val UPLOAD_DATE = "td:containsOwn(Creation Date:)"

val infoHash = html.selectFirst(INFO_HASH)?.nextElementSibling()?.ownText() ?: return@withContext null
```

Notably `enabledByDefault = false` and it does **not** lowercase the query (a known weakness given the
case-sensitivity finding). It also carries a commented-out `getInfoHash` showing the same
`containsOwn(Info Hash:)` → `nextElementSibling()` pattern.

---

### 12. licavalentin/audiobookbay — the npm package (stale)

<https://github.com/licavalentin/audiobookbay>, npm `audiobookbay@2.0.6` published 2023-09-21,
repo last push 2024-04-03. Domain constant is `http://audiobookbay.me` and paths are
`/audio-books/<id>/` — both gone. Its value is the magnet helper, which is the exact string format most
projects converge on:

```ts
const generateMagnetUrl = (hash, title, trackers) =>
  hash.length > 0
    ? `magnet:?xt=urn:btih:${hash}&dn=${encodeURIComponent(title)}&tr=${trackers.join("&tr=")}`
    : undefined;
```

…and the label-equality detail scan:

```ts
$(".postContent table tr").each((index, element) => {
  const tdFirst = $(element).find("td:first-child");
  const tdSecond = $(element).find("td:last-child");
  switch (tdFirst.text()) {
    case "Tracker:":   trackers.push(tdSecond.text()); break;
    case "Info Hash:": hash = tdSecond.text(); break;
  }
});
```

Note `tdSecond.text()` on `td:last-child` — the detail table has a hidden third `<td style='display:none;'>`
on the download row, so `last-child` is only safe for the hash/tracker rows. Our parser should use
`td[1]` / `nextElementSibling`.

---

### 13. qBittorrent search plugin (novaprinter) — `nKlido`, v0.4

Vendored at `padmesh6119/Qbit-Plugins` → `audiobookbay.py`. Hosts:
`http://theaudiobookbay.se/`, `http://audiobookbay.fi/`, `http://audiobookbay.is/` (all `http`, all
alive today). It re-implements the search page as a streaming `HTMLParser`, follows
`?s=<term>&cat=<cat>` and `/page/<n>/`, then per result:

```python
def fetchTorrentDetails(self, title, url):
    html = retrieve_url(url)
    parser = self.TorrentPageParser(); parser.feed(html)
    link = ("magnet:" + "?xt=urn:btih:" + parser.hash
            + "&dn=" + urllib.parse.quote(title)
            + "&tr=udp%3A%2F%2Ftracker.coppersurfer.tk%3A6969" …)   # 9 hardcoded, mostly dead
```

Its `find_healthy_url()` is a serial mirror probe — simpler than kernelzeroday's, and fine.

---

### 14. moonblade/Audiobookbay-Downloader — the "don't scrape at all" architecture

<https://github.com/moonblade/Audiobookbay-Downloader>, pushed today (2026-11-29), 30★, ships
`jackett-seed/Jackett/Indexers/audiobookbay.json` and `scripts/setup-jackett.sh`.

It never touches ABB. It asks **Jackett** (`/api/v2.0/indexers/audiobookbay/results`, `Category=audiobooks`)
and resolves the returned link by following a 302 to the magnet:

```python
def get_jackett_magnet(url):
    if url.startswith("magnet:"): return url
    response = requests.get(url, allow_redirects=False)
    if response.status_code in [301, 302]:
        return response.headers.get("Location", url)
```

This is the pattern to use if we ever host a companion service: delegate the scrape to Jackett and treat
its release link as a redirect to a magnet. It also means the whole "how do I get the torrent" question
disappears — the indexer answers with a magnet.

---

### 15. Small / historical

- **phil-bell/audiobookbay-api** — Django REST wrapper for `audiobookbay.nl`, GPL-3.0, last push
  2020-12-19, 0★. Not opened. Effectively dead (the domain now redirects to `.lu`).
- **prettylazylibwrapper** (MIT, 2026-11-25) — "AudioBookBay has no real API, so this scrapes it and
  exposes a Torznab-compatible endpoint"; its README also states the app has **no login of its own**
  ("LAN / Tailscale use only … anyone who can reach it … can read the AudioBookBay bridge's API key").
- **bookorbit** (the reader app) has an open feature request for a built-in ABB source:
  `bookorbit/bookorbit#1824`, title only: *"[Feature] Built-in AudiobookBay and Anna's Archive sources +
  post-processing hook for Requests"*. Not shipped.

---

## (c) Reusable patterns for us

Concretely, what to copy — in Rust/Tauri terms.

### 1. Search-result parsing

Use the **Jackett/Prowlarr selectors**, they are the most battle-tested, and add the case rule and the
`<title>` oracle from abb-torznab/bookorbit:

- URL: `https://<mirror>/?s=<lowercased, punctuation-normalised, spaces as +>&tt=1` for page 1, then
  `/page/2/?s=…&tt=1`. (`cat=undefined%2Cundefined` is optional; bookorbit, shelfmark and JaegerMaster
  send it, Jackett/JamesRy96/librarr do not. Sending it is harmless.)
- Rows: `div.post:has(div.postTitle h2 a)` (CSS4 `:has`; if your CSS crate lacks `:has`, select
  `div.post` and require a `div.postTitle h2 a` child).
- Title: `div.postTitle h2 a` text; detail link: same anchor's `href` (relative, usually `/abss/<slug>/`).
- Body text for the metadata regexes: `div.postContent` flattened to text, whitespace collapsed first —
  values are wrapped in styled `<span>`s (`File Size: <span>377.44</span> MBs`).
- Fields: `Format:\s*(.+?)\s*/`, `Bitrate:\s*(.+?)\s*(?:Kbps|File)`, `File Size:\s*([\d.,]+)\s*([KMGT]B)`,
  `Posted:\s*(\d{1,2}\s+\w{3,4}\s+\d{4})` (`Sept` must be normalised to `Sep`), language from
  `div.postInfo` up to `Keywords:` or a word boundary.
- **Base64 cards**: before parsing, replace every `div.post.re-ab` (also `style="display:none;"`) whose
  text content base64-decodes to markup containing `postTitle`. Keep the outer `div.post`. Do this with
  a real HTML parser (Jackett's approach) rather than string surgery (kernelzeroday's), because the
  decoded payload can contain nested `<div>`s.
- **Query construction**: lowercase; fold typographic punctuation to ASCII (`’→'`, `–→-`, `…→...`);
  collapse non-word chars to single spaces; then `encodeURIComponent` and turn `%20` back into `+`
  (bookorbit's note: `URLSearchParams` produces `%2B` and searches for a literal `+`).
- **Detect a dropped search** by `<title>`: answered ⇒ title contains the query's first word;
  dropped ⇒ `Unabridged Audiobooks Free Online`. Do **not** rely on final URL alone, and do not treat
  "front page" as an error the user sees — retry once after ~2 s, then report "throttled".
- **Pacing**: Jackett 6.1 s, bookorbit 1 s minimum, shelfmark 1 s default, djfdat 5–20 s per card.
  Pick one global pacer per mirror, ~1 s minimum, and serialise all requests through it (bookorbit's
  reasoning: a search produces warm-up + query + retry back-to-back, which is a burst).
- **Seeders/leechers**: the site publishes none. Report `null`/unknown, not `0` (bookorbit explains why
  a zero trips downstream zero-seeder filters).

### 2. Infohash extraction from the detail page

Two equivalent approaches; both are in production code:

```rust
// (a) CSS, Jackett/Prowlarr/abb-torznab/Prowlarr-YAML:
"td:contains(\"Info Hash:\") ~ td"      // or  td:contains("Info Hash:") + td
// (b) row walk, bookorbit/librarr/kernelzeroday:
for each <tr> with >= 2 <td>: label = text(td0).trim_end_matches(':'), value = text(td1)
   if label.eq_ignore_ascii_case("info hash") -> normalise(value)
```

Normalisation that is actually required (all observed in the wild):

1. strip **all** whitespace (the hash can arrive split across lines),
2. accept **40 or 64** hex chars (SHA-1 and BitTorrent v2 SHA-256),
3. uppercase before building the magnet (base32 not used by this site),
4. if the labelled cell is junk, fall back to any in-page `magnet:?…xt=urn:btih:<40–64>` (bookorbit,
   shelfmark), then to a bare 40-hex sweep (librarr, JaegerMaster — broadest, riskiest).

Prefer `td[1]` over `td:last-child` on these rows: the download row has a hidden third `<td>`.

### 3. Magnet construction

Converge on the Jackett/bookorbit/JamesRy96 shape:

```
magnet:?xt=urn:btih:<UPPERCASE_HASH>&dn=<percent-encoded title>&tr=<tracker>&tr=<tracker>…
```

- `dn` is optional but harmless; Jackett sanitises the title to a filename first
  (`MakeValidFileName(title,'_',false)`) — useful because our library folder is named from it.
- Two viable tracker policies:
  - **Use the page's trackers** (JamesRy96, bookorbit, librarr, kernelzeroday, licavalentin, qbit
    plugin). Today's page carried 10 live-looking `udp://`/`http://` trackers. This maximises the chance
    of finding peers for older torrents.
  - **Use a maintained public list** (Jackett's `MagnetUtil`, sourced from `ngosang/trackerslist`).
    More stable than the page (ABB's list contains dead hosts), but not torrent-specific.
  - Recommended: page trackers first, then de-duplicate against a small maintained fallback list.
- Do **not** reuse shelfmark's `DEFAULT_TRACKERS` or the qbit plugin's list — both are 2016-era and
  mostly dead (`tracker.coppersurfer.tk`, `tracker.leechers-paradise.org`, `tracker.ccc.de`).
- Every project that builds a magnet normalises the hash to uppercase; clients accept either, but be
  consistent so dedupe by infohash works.
- A synthesised magnet has no piece hashes, so the client must fetch metadata from the swarm. That is a
  behavioural difference from a real `.torrent` (relevant to our "never uploads" requirement: a
  metadata fetch is not uploading, but it does contact peers — worth stating in our UI copy).

### 4. Mirror fallback

Consensus list, with the scheme that actually works (my §0 probes agree with Jackett's comments):

```
https://audiobookbay.lu        // primary, TLS ok
http://audiobookbay.is         // no TLS
http://audiobookbay.fi         // no TLS
http://audiobookbay.se         // no TLS
http://audiobookbay.li         // no TLS
http://audiobookbay.ws         // Jackett alt
http://theaudiobookbay.se      // broken cert (nicereads.org) — http only
http://audiobookbay.nl         // 301 → https://audiobookbay.lu
```

Mechanics worth copying:

- **Serial sticky failover** (abb-torznab, librarr): try in order, keep the winner as "active" for the
  session; don't re-probe every request.
- **Parallel race** (kernelzeroday): spawn one probe per mirror, first valid wins, persist the winner to
  disk. Validate with `host contains "audiobookbay" || "member/login"` — cheap and effective.
- **Validate before trusting a mirror**: a dead mirror may return a 200 captive/placeholder page.
  bookorbit's `looksLikeAudiobookBay()` (`/audiobookbay/i` or `class="post"` or `postTitle`) is the
  minimum.
- Expect the mirror set to rot: Jackett's current `LegacySiteLinks` carries 11 dead or downgraded
  entries (`.la`, `.net`, `.nl` ×2, `audiobookbayabb.com`, `.li`, and https forms of `.fi/.se/.is`), and
  the archived YAML listed 24, including a dozen `audiobookbay.unblockit.*` proxies. Ship a
  remote-updatable list, not a constant.
- Never hardcode a single mirror: `audiobookbay.lu` works today, but Jackett has touched the
  domain/proxy list at least eight times: 2020-10 (add unblockit proxy), 2021-10 (change `*.ws` mirror),
  2022-02 ("new domains"), 2022-08 (restore unblockit proxy), 2022-12 ("new domain"), 2023-04 ("new
  domain"), 2024-09 ("add alternate domain"), 2025-06 (restore `*.se`, "more alternate domains").

### 5. The `.torrent` cache call

If we want real `.torrent` bytes without a member session, the established pattern is
**infohash → public cache**, HTTP GET with an **uppercase** hash and a `.torrent` suffix, verified by
`Content-Type`. Live code:

- **Flexget** `flexget/components/sites/sites/torrent_cache.py`:

```python
MIRRORS = ['https://thetorrent.org/', 'http://torrage.com/torrent/',
           'http://zoink.it/torrent/', 'http://itorrents.org/torrent/']
urls = [host + info_hash.upper() + '.torrent' for host in MIRRORS]
random.shuffle(urls)
# "Built-in status is disabled due to this not working properly currently
#  https://github.com/Flexget/Flexget/issues/2307"
plugin.register(TorrentCache, 'torrent_cache', api_ver=2, builtin=False)
```

- **lwhiteley/magnet-to-torrent** (`index.js`) — the clearest fallback chain, and it *verifies*:

```js
const servUrl = [
  hash => `http://btcache.me/torrent/${hash}`,
  hash => `http://bt.box.n0808.com/${hash.slice(0,2)}/${hash.slice(-2)}/${hash}.torrent`,
  hash => `http://reflektor.karmorra.info/torrent/${hash}.torrent`,
  hash => `http://torcache.net/torrent/${hash}.torrent`,
  hash => `https://torrage.com/torrent/${hash}.torrent`,
];
// HEAD (follow_max 5) then require
//   status 2xx && content-type in {'application/octet-stream','application/x-bittorrent'}
```
  Note the sharded path form `bt.box.n0808.com/<first2>/<last2>/<hash>.torrent`.

- **iccfish/BtResourceGrabber** `I_TorrentsDownloadProvder.cs` — sets a **Referer**, which some caches
  check:

```csharp
var url = $"http://itorrents.org/torrent/{torrent.Hash}.torrent";
var ctx = NetworkClient.Create<byte[]>(HttpMethod.Get, url, ReferUrlPage /* "http://itorrents.org/" */).Send();
if (ctx.IsRedirection || ctx.Response.ContentType.IndexOf("application/x-bittorrent") == -1) return null;
```

Liveness from this host today: `itorrents.net` 200, `itorrents.org` **403 (Cloudflare, datacenter IP)**,
`btcache.me` 200, `torrage.info` 405 on `/`, `thetorrent.org` connection failure. So: the `.org` cache
is Cloudflare-fronted and UA/IP sensitive, and half of Flexget's list is dead — consistent with Flexget
disabling the plugin as a builtin.

**Bottom line for our design:** none of the ABB clients use a hash cache. They all build a magnet and let
the BitTorrent client fetch metadata. The cache route is used by generic magnet→`.torrent` tools and
SickChill/Medusa-style TV grabbers, and it is the only route to a *real* `.torrent` without an account —
but it is unreliable, Cloudflare-sensitive, and adds a third-party dependency that can disappear. If we
implement it, do it as an optional "try to get a `.torrent` first, fall back to magnet", behind a
`Content-Type` check, never as the only path.

### 6. What our client must also handle

- **PHPSESSID**: the site sets one; bookorbit warms it with a homepage GET and carries it explicitly.
  For us, a plain cookie jar per session is enough; warm-up is best-effort, never fatal.
- **`500`s are normal** under load; retry once per search, and never treat a 5xx as "no results".
- **`404` for non-browser UA** — set a real Chrome UA on every request (abb-torznab states this
  explicitly; librarr's header set is a good template, including `Accept-Encoding: identity`).
- **Datacenter/VPN IPs are blocked** — expect a mobile carrier IP to work and a cloud VM not to.

---

## (d) What does not exist / dead ends

1. **No official, current Prowlarr YAML.** Prowlarr's was a native C# class, deleted 2023-05-08
   (`4990e53d`), and the `Indexers` repo has no `audiobookbay.yml` (checked, 585 definitions).
   Anything claiming otherwise is a custom file: `abb-torznab/prowlarr/audiobook-bay.yml` and
   `abb-reveal/prowlarr/audiobook-bay.yml` are the two maintained ones.
2. **No JSON API.** prettylazylibwrapper: "AudioBookBay has no real API". No `/api/...` endpoint exists
   in any project; every one scrapes HTML.
3. **No documented unauthenticated `.torrent` or magnet endpoint.** `/torrent/<hash>.torrent` does not
   exist on ABB; `/dl/<hash>` does not exist; `/download?f=` is the old (~2019) path and is gone;
   `/downld0?downfs=…` exists but is member-only (88-byte HTML to a guest — verified today). No project
   found any other route.
4. **RSS exists but is useless for hashes.** `/feed/` and `/?s=<q>&feed=rss2` return post titles, links,
   categories and descriptions — no infohash, no magnet, no `.torrent`. It *is* a cheap way to list
   search results (one request, no HTML drift), but a per-book detail fetch is still required.
5. **No PyPI package.** `audiobookbay-api`, `audiobookbay`, `audiobookbay-dl`, `abb-dl` all 404 on PyPI
   (checked 2026-11-29). The npm `audiobookbay` package exists but is stale (2.0.6, 2023-09-21).
6. **No "official" plugin for Readarr / Lidarr / Kapowarr.** They are indexer-agnostic (Prowlarr/Jackett).
   Kapowarr is comics-only and has no ABB code path at all.
7. **`jackettless` cannot run ABB** — it only executes YAML definitions and ABB is a C# indexer.
8. **Stale/abandoned code to avoid**: `phil-bell/audiobookbay-api` (2020), `licavalentin/audiobookbay`
   (`/audio-books/` + `audiobookbay.me`), `AceSea28/AudioBookBay` (Dart, 2022), `masterrarrow/AudiobookBayParser`
   (2022). All use URL schemes or domains that no longer exist.
9. **Nothing found that uses `itorrents.net`** for ABB, and `itorrents.org` is Cloudflare-403 to a
   datacenter client today. Treat the cache route as best-effort.
10. **No project found that relies on the ABB login gate *and* is maintained**, other than the bookorbit
    plugin (and kernelzeroday's CLI). Everyone else avoids the gate entirely by synthesising a magnet.

---

## (e) Legal / ToS posture as the projects state it (factual, not advice)

- **JamesRy96/audiobookbay-automated** README: *"No AudioBook Bay Account Needed: The app automatically
  generates magnet links from the displayed infohashes"* and *"This app does not download or move any
  material itself (including torrent files)."*
- **abb-torznab** README: *"This project is not affiliated with AudioBook Bay. It hosts no content and
  only translates the site's public pages into the Torznab format. You are responsible for what you
  download and for following the laws where you live."* (MIT.)
- **bookorbit plugin** `ARCHITECTURE.md`: treats the login as a hard product boundary —
  `requiresCredential: true`, *"AudiobookBay serves `.torrent` files only to a logged-in account"*, and it
  records that BookOrbit lends a plugin exactly one credential slot. It automates login (which we will
  not) and says why: the alternative (a synthesised `.torrent`) is invalid — *"A `.torrent` is never
  synthesised. A torrent is identified by its piece hashes, which only the real file carries."*
- **Jackett**: dropped its login block entirely (2021-09-16, `58c73770`) and now declares
  `type: public`; no credentials are collected for this indexer.
- **Prowlarr**: removed the indexer (2023-05-08) and will not support custom copies
  (maintainer statement on `Indexers#1072`).
- No project found in this survey documents ABB's ToS; none discusses uploading behaviour, ratio rules,
  or seeding policy. Our "download only, never upload" requirement is not something any of these tools
  implement or discuss.

---

## Source index (every code claim above)

| Claim | Source |
| --- | --- |
| Jackett selectors, requestDelay 6.1, mirrors, magnet-in-Download | `Jackett/Jackett` `src/Jackett.Common/Indexers/Definitions/AudioBookBay.cs` @ `149814f8` (2025-06-04) — <https://github.com/Jackett/Jackett/blob/master/src/Jackett.Common/Indexers/Definitions/AudioBookBay.cs> |
| Jackett YAML `download: infohash`, pages 1–5, `?s=&tt=1` | same repo @ `0d3bc6a5` (2022-12) — raw path above |
| Jackett 2019 login block, `semi-private`, `/dl-now?f=` | same repo @ `72f9c24a` (2019-07-27) — raw path above |
| Jackett tracker list / `InfoHashToPublicMagnet` | `src/Jackett.Common/Utils/MagnetUtil.cs` (master) |
| Prowlarr removal | `Prowlarr/Prowlarr` commit `4990e537` (2023-05-08), file `src/NzbDrone.Core/Indexers/Definitions/AudioBookBay.cs` |
| Prowlarr will not support forks | `Prowlarr/Indexers` issue #1072, comment by HalianElf, 2026-09-30 |
| No ABB in Prowlarr definitions | `definitions/v11` listing, 585 files, 2026-11-29 |
| Blocking matrix + custom YAML + mirrors | `jpdexter101-lang/abb-torznab` — `docs/HOW-IT-WORKS.md`, `abb_torznab/scraper.py`, `prowlarr/audiobook-bay.yml` @ HEAD (HEAD = 2026-10-19 push) |
| Base64 `re-ab` cards | `rusty4444/abb-reveal` `reveal.py`, `prowlarr/audiobook-bay.yml`; also Jackett/Prowlarr C#, shelfmark `_decode_post`, kernelzeroday `decode_base64_posts` |
| Case sensitivity, `<title>` oracle, 88-byte login gate, `/downld0` semantics, 1 s pacing | `nabukado/bookorbit-audiobookbay-plugin` `indexers/audiobookbay/index.mjs`, `ARCHITECTURE.md`, `fixtures/README.md` (measured 2026-10-12) |
| Base64 decode + magnet + 1 s rate limit | `calibrain/shelfmark` `shelfmark/release_sources/audiobookbay/scraper.py` |
| Magnet from hash + page trackers, no account | `JamesRy96/audiobookbay-automated` `app/app.py`, README |
| Rust mirrors/base64/hash/torrent-link | `kernelzeroday/audiobookbay-cli` `src/main.rs`, `Cargo.toml` |
| Go mirrors/trackers registry, regex fallbacks | `JeremiahM37/librarr` `internal/search/audiobookbay.go`, `internal/sources/sourcestest/sources.json` |
| Android lazy magnet, `containsOwn(Info Hash:)` | `prajwalch/TorrentSearch` `app/src/main/kotlin/com/prajwalch/torrentsearch/providers/AudioBookBay.kt` |
| Extension selectors/domains/delays | `djfdat/AudioBookBay-Magnet-Assistant` `core/constants.js`, `core/parser.js`, `core/magnet.js` |
| Table-row magnet, 40/64 hex | `ArrCee76/audiobookbay-magnet` `chrome/content.js` |
| `#magnetLink` + 40-hex sweep | `JaegerMaster/audiobookbay-search` `index.js` |
| npm magnet helper, `td:last-child` pitfall | `licavalentin/audiobookbay` `src/utils/generateMagnetUrl.ts`, `getAudiobook.ts`, `constants.ts`; npm registry `audiobookbay@2.0.6` |
| novaprinter plugin, http-only mirrors | `padmesh6119/Qbit-Plugins` `audiobookbay.py` (nKlido v0.4) |
| Jackett-mediated magnet via 302 | `moonblade/Audiobookbay-Downloader` `source/abb/audiobookbay.py`, `torrent.py` |
| Torrent caches | `Flexget/Flexget` `flexget/components/sites/sites/torrent_cache.py`; `lwhiteley/magnet-to-torrent` `index.js`; `iccfish/BtResourceGrabber` `src/BRG.Engines.BuildIn/DownloadProviders/I_TorrentsDownloadProvder.cs` |
| LazyLibrarian/Shelfarr bridge, "no real API" | `bushibot/prettylazylibwrapper` README |
| No PyPI package | pypi.org JSON API, four names, 2026-11-29 |
| Live behaviour (titles, 88-byte gate, mirror TLS) | my probes, 2026-11-29, §0 |

### Not opened (leads, nothing claimed)

`oscargavin/auto-torrent`, `BioHapHazard/Freedify`, `AFK-Goblin/BusTAudioBooks`, `Holester/holester-audiobookbay`,
`akvedi/Audiobookbay-Maganet-Generator`, `hibajbali/audiobookshelf-discord-bot`, `GoldRift/SignalBooks`,
`audimo-addons/audimo-audiobooks`, `masterrarrow/AudiobookBayParser`, `AceSea28/AudioBookBay`,
`fabiangroen/bookorbit-audiobookbay-plugin`, `Mhs11294/audiobookbay-enhancer`,
`djfdat/AudioBookBay-Navigation-Assistant`, the "Prowlarr for Unraid" binary fork.
Metadata for these came from <https://api.github.com/search/repositories?q=audiobookbay> (24 results,
2026-11-29); they are listed in §(a) only where the description made the behaviour unambiguous.
