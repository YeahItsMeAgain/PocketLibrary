---
name: api-research
description: Reverse-engineer and document an undocumented or bot-protected HTTP API. Use when a site or app has no usable docs, when a private API must be mapped from a front-end bundle, when deciding whether a source can be integrated, or when a probe returns a challenge page and you need to tell auth from anti-bot from a dead endpoint.
---

# API research

Turn a black-box site into a findings doc another agent can act on: endpoints,
request and response shapes, what blocks a non-browser client, and a dated
verdict.

The work is a **probe ladder**: one request per rung, one variable changed at a
time, every result recorded. The doc falls out of the log.

## 1. Fix the question and the verdict

Write down what the answer must support before probing:

- **Read** — search, record lookup, metadata.
- **Write** — download, upload, account state.
- **Neither** — pure discovery (is this source real, alive, worth it?).

The verdict is one of: *integrable now*, *integrable with a key/account*,
*needs a browser*, *not a source*. Everything below serves that verdict; skip
rungs that cannot change it.

Done when the question names the operation and the verdict shape.

## 2. Capture the client

Fetch the page once and keep it. The endpoint list is almost never in the HTML
you see; it is in the code that runs.

- Grep the HTML for `src=`, `href=`, `__NEXT_DATA__`, `__NUXT__`,
  `window.__RESTAPI__`, `data-*` config.
- Fetch each JS bundle and grep for `"/api/`, `fetch(`, `axios`, `endpoint`,
  `baseURL`, `http`, `search`, `download`.
- Check `*.map` sourcemaps, service workers, and any mobile app's strings.
- When the bundle is minified, look for constants first (`GATEWAY=`, `API_BASE=`),
  then call sites (`ajax({url:`), then field names (`ipfs_cid`, `fileSize`).

Write the candidate endpoint list before sending a request.

Done when every candidate has a method, a path, and where it was found.

## 3. Walk the probe ladder

Cheapest rung first, one change at a time:

1. Bare `GET` with a browser UA.
2. Add required query parameters (`collection`, `limit`, `id`).
3. `POST` with JSON or form body.
4. Add `Origin`, `Referer`, `Accept`, `Accept-Language`.
5. Add a session cookie or key.
6. Add `Range` or a body read to prove bytes.

For every rung record: URL, method, status, `content-type`, `size_download`,
first ~200 bytes of the body, and the date. Keep the command copy-pasteable.

Done when every candidate has a probe row, or is marked for the warm-session
rung.

## 4. Escalate to a warm session

A challenge page or an SPA shell is not a closed door. See what a real browser
asks for: open the one URL, read the network log, and take the request the page
itself uses.

```bash
patchright-cli open "https://host/path?q=…"    # headed by default
patchright-cli network                          # #id METHOD STATUS URL
patchright-cli request 12 --body                # headers + response body
patchright-cli state-save /tmp/opencode/auth.json
patchright-cli close
```

- `patchright-cli` is the preferred driver: a real Chrome behind a persistent
  daemon, `network` / `request <id> --body` for capture, `state-save` and
  `cookie-export` for replay.
- `wraith-mcp` is the same idea as an MCP server, installed at
  `~/.local/bin/wraith-mcp`; use it when the harness registers it and a
  natural-language task is enough.
- `cloak` (the `agentcloak` skill) is also installed and captures network
  traffic.

Take the smallest thing that answers the question: one page load, one XHR, one
replay. Re-run the cold probe with the captured cookies and headers. If the data
only answers inside the browser, the verdict is *needs a browser* and the doc
says so.

Guardrails: public or user-owned sessions only; stop at login; never capture
credentials; never solve an interactive CAPTCHA. A passive JS/TLS challenge
(DDoS-Guard, Cloudflare interstitial) is what the browser is for; a Turnstile
checkbox or image grid is a verdict.

Done when the network log names the data endpoint, or the site is proven
browser-only.

## 5. Classify the response

Status alone lies. Four things look like `200`:

| Body | Meaning |
|---|---|
| Real content | keep going |
| SPA shell (small HTML, same title on every path) | the route is client-rendered; find the API |
| Challenge page | anti-bot; see the fingerprint table |
| JSON error | the contract; read it (step 6) |

And two things look like failure but are not: `403` on HTML with `200` on
`/api/*` (path-scoped protection), and `200` with a challenge title (WeLib).

Done when each non-content response has a named cause, not "blocked".

## 6. Read the contract error

The most valuable response is often a rejected request. Send the endpoint with a
missing or invalid key and read the body: many APIs describe every parameter and
the success shape in the 400/401.

Example: Anna's Archive returns its whole fast-download contract, including
optional parameters and the error shape, from a `401 Invalid secret key`.

Done when the doc can state the request and response shape without guessing.

## 7. Prove the download

A listing is not a download. For the final URL:

- `GET` with `Range: bytes=0-1023`; note `206` vs `200`, `Accept-Ranges`,
  `Content-Length`, `Content-Disposition`.
- Save the bytes and run `file` on them; confirm the format matches the claim.
- Note whether the host ignores `Range`, omits `Content-Length`, or streams
  chunked — each changes the client design.
- `HEAD` first only as a liveness probe; many hosts answer `405` or lie.

Done when the file's type, size and range behaviour are recorded.

## 8. Write the findings doc

Match the repo's existing docs; if there is none, put one file per source under
`docs/sources/` with a shared `README.md`. Each doc:

- **Shape** — what the thing is and how it relates to the others.
- **Domains** — hosts plus independent health data, if a tracker exists.
- **Read** — endpoint, params, response, limits.
- **Write** — the exact URL chain.
- **Protection** — what blocked which client, and what a warm session reached.
- **Fit** — adapter cost and where it plugs in.
- **Probes** — commands and results, dated.

Lead with the verdict. Put the probe log last so the claims above it stay
checkable.

Done when a fresh agent can re-run the probes and reach the same verdict.

## Rules

- **Date every claim.** These hosts change weekly; an undated endpoint is a rumour.
- **Separate evidence from hearsay.** Mark community-client knowledge as such.
- **Escalate once, then classify.** A challenge on a cold probe earns one warm
  session; if that cannot reach the data, write `needs a browser`.
- **Stop at the login boundary.** Record that auth is required; never store or
  request credentials.
- **Do not solve interactive CAPTCHAs.** A Turnstile checkbox or image grid is a
  verdict, not an obstacle to grind through.
- **Prefer the smallest request.** One field probe beats a full crawl; one page
  load beats a browser crawl.
- **Record the negative results.** "DNS did not resolve" and "403 on HTML, 200 on
  JSON" are findings.

## Browser drivers

| Tool | Use |
|---|---|
| `patchright-cli` | default warm session: headed Chrome, network capture, state save |
| `wraith-mcp` | when the harness registers it; natural-language browser tasks |
| `cloak` / `agentcloak` | already installed; stealth plus network capture |
| `universal-data-acquisition-pipeline` | access classes and the warm-session replay method |

See [reference/probe-playbook.md](reference/probe-playbook.md) for fingerprints,
header sets, the status matrix and the probe-log template, and
[reference/patchright-session.md](reference/patchright-session.md) for the full
warm-session recipes.
