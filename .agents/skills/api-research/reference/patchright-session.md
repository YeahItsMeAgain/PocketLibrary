# Warm sessions with Patchright

Reference for step 4 of [../SKILL.md](../SKILL.md): a cold probe is blocked or
returns a hollow SPA shell, so one real browser load is used to see the request
the page itself makes. The goal is the **endpoint**, not the rendered page.

## Setup

```bash
uvx patchright-cli --version            # run without installing
pip install patchright-cli              # or install it
python -m patchright install chrome     # real Chrome, once; on Linux this may
                                        # ask for sudo to install OS packages
```

patchright-cli drives **real Chrome** (`channel=chrome`), not the bundled
Chromium, so Chrome must exist at `/opt/google/chrome/chrome` (or the platform
equivalent). On a headless box without Chrome, use `wraith-mcp` or `cloak`
instead; `--headless` selects the display mode, not a different binary.

Headed is the default because it is less detectable; use `--headless` only when
there is no display. `--profile=<name>` persists cookies and storage across
sessions; `-s=<name>` isolates a whole identity.

## Capture the XHR

```bash
patchright-cli open "https://host/search?q=orwell"
patchright-cli network
# #12 GET 200 https://host/api/search/by-params?query=orwell&collection=libgen
patchright-cli request 12 --body
patchright-cli state-save /tmp/opencode/host-auth.json
patchright-cli close
```

`network` prints one line per request as `#<id> METHOD STATUS URL`.
`request <id> --body` prints its headers and response body — that is the
contract to document.

If the XHR fires only after an interaction, arm the capture first:

```bash
patchright-cli open https://host/
patchright-cli network
patchright-cli fill e3 "orwell"
patchright-cli press Enter
patchright-cli network
```

`find` is cheaper than `snapshot` on a large page:

```bash
patchright-cli find "search"
```

## Replay cold

`state-save` writes Playwright storage state (a JSON `cookies` array). Turn it
into a curl header:

```bash
jq -r '.cookies[] | "\(.name)=\(.value)"' /tmp/opencode/host-auth.json | paste -sd';'
curl -sS "https://host/api/search?q=orwell" \
  -H "Cookie: <the line above>" \
  -H "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0 Safari/537.36" \
  -H "Referer: https://host/"
```

If the replay works, the endpoint is integrable with a cookie jar. If it only
works inside the browser, the verdict is *needs a browser* and the doc says so.

## Guardrails

- Public pages or a session the user owns. Stop at the login form.
- Never capture or store credentials, and never write cookies into the repo;
  keep them under `/tmp/opencode/` and delete them when done.
- One to three URLs and a handful of rows. This is due diligence, not a crawl.
- No interactive CAPTCHA solving: a Turnstile checkbox or image grid is a
  verdict. A passive JS/TLS challenge (DDoS-Guard, Cloudflare interstitial) is
  what the real browser is for.
- No rate-limit bypass. If the endpoint answers `429`, record it and stop.

## Which driver

| Driver | Use |
|---|---|
| `patchright-cli` | scripted capture: exact request ids, headers, `state-save` |
| `wraith-mcp` | natural-language task ("open X and return the JSON the search box calls") when the harness registers it |
| `cloak` (agentcloak) | snapshot/click automation plus network capture, when already loaded |

## Worked examples (2026-11-28)

- **Randombook.** `/search` is a Nuxt shell cold, but the first load's network
  log names `GET /api/search/by-params?query=…&collection=libgen`. That endpoint
  then answers cold, so the warm session is discovery only.
- **Anna's Archive.** `/md5/<md5>` is DDoS-Guarded cold. A warm session shows the
  record page's own requests and its IPFS CID; `state-save` lets the reachable
  `/dyn/*` routes be replayed. Treat the key-gated fast-download API as the
  integration path.
- **Z-Library.** `/eapi/book/search` answers `Access denied` cold. A logged-in
  owned session reveals the request shape and the `remix_userid` /
  `remix_userkey` cookies. Record that auth is required and stop; do not store
  them.
- **Sci-Hub.** `sci-hub.st` already answers cold with `citation_pdf_url`; no warm
  session is needed.

## Method credit

The access-class split (public / owned session / licensed / provided
credentials) and the warm-session replay idea come from
[`Pranjay-kumar/universal-data-acquisition-pipeline-skill`](https://github.com/Pranjay-kumar/universal-data-acquisition-pipeline-skill),
child skill `data-acquisition-browser`. The CLI recipes follow
[`AhaiMk01/patchright-cli`](https://github.com/AhaiMk01/patchright-cli) and its
[`SKILL.md`](https://github.com/AhaiMk01/patchright-cli/blob/main/skills/patchright-cli/SKILL.md).
