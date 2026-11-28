# Liber3

An ENS-named, IPFS-backed book index. Clean API contract, no accounts, but the
API gateway did not resolve on the probe network.

## Shape

Liber3 is an Ethereum-ENS site (`liber3.eth`) served through `eth.limo`, with a
search gateway that indexes book metadata and hands back **IPFS CIDs** instead
of file URLs. Downloading means fetching a CID from an IPFS gateway.

That makes it architecturally different from every other source here: no
mirrors, no file host, no `get.php`. The app would need an IPFS fetch path.

## Domains

```
https://liber3.eth.limo            UP   (SPA, 24 KB shell + 3.8 MB bundle)
https://gateway.glitternode.ru     API gateway (did not resolve)
https://lgate.glitternode.ru       alternate gateway (did not resolve)
https://dmca.liber3.eth.limo       DMCA page
```

At 2026-11-28 neither gateway hostname resolved from the probe network:

```
$ getent hosts gateway.glitternode.ru lgate.glitternode.ru
(no output)
```

The SPA itself loaded, so this may be a regional DNS block rather than a dead
service. Re-check from the target network before ruling it out.

## Search

The SPA calls:

```
POST {prefix}/searchV2
Content-Type: application/json

{ "address": "<wallet address or empty>", "word": "<text>" }
```

`prefix` is the gateway (`https://gateway.glitternode.ru`). The community CLI
uses the same route with a version segment:

```
POST https://lgate.glitternode.ru/v1/searchV2
Origin: https://liber3.eth.limo
Referer: https://liber3.eth.limo/
```

Response used by clients:

```json
{
  "data": {
    "book": [
      {
        "title": "…",
        "author": "…",
        "publisher": "…",
        "year": "…",
        "language": "english",
        "extension": "epub",
        "filesize": "888664",
        "ipfs_cid": "Qm…",
        "book_id": "…"
      }
    ]
  }
}
```

`address` is optional and is a wallet address used for comments/attribution, not
authentication. There is no cookie, key or quota.

## Record and download

```
https://<ipfs-gateway>/ipfs/<cid>
```

The bundle lists these gateways:

```
https://dweb.link
https://gateway.ipfs.io
https://cloudflare-ipfs.com
https://gateway.pinata.cloud
https://ipfs.fleek.co
https://gateway.magnode.ru
https://gateway-ipfs.st
```

The CLI builds a filename-preserving URL:

```
https://gateway-ipfs.st/ipfs/<cid>?filename=<title>_<author>_liber3.<extension>
```

and sends `Referer: https://liber3.eth.limo/` plus browser headers. A bare
`/ipfs/<cid>` should serve the bytes too; gateways differ in rate limits and
whether they ignore the filename hint.

Covers use `https://library.lol/covers/<…>`, the same cover host Libgen uses.

## Protection and limits

- No anti-bot challenge on the SPA; the gateways are the fragile part.
- Gateway DNS/availability varies by network and country.
- IPFS gateways rate-limit and can time out on large files; no Range guarantee.
- CIDs are opaque; there is no md5 to dedup against, so dedup relies on the
  landing-time content hash.
- Catalogue overlaps Libgen/Anna's substantially, so the unique value is
  moderate.

## Fit

**Medium effort, defer until the gateway resolves.** The search contract is
trivial (one POST, JSON list), but the download path is a new mechanism:
gateway selection, CID fetch, no range guarantee, and a filename hint. That is
more new code than Randombook or Memory of the World for less unique content.

If pursued:

- Provider id `liber3:<cid>`, `md5` synthetic.
- Search maps `data.book[]` to the shared result shape; `extension` and
  `filesize` are strings and need parsing.
- Resolver branch picks a gateway, fetches `/ipfs/<cid>`, verifies the content
  hash at landing as usual.

## Probes (2026-11-28)

```
GET https://liber3.eth.limo/
→ 200, ~24 KB SPA shell; main bundle 3,818,893 bytes

GET https://liber3.eth.limo/main-es-a04f3513.js
→ 200; constants GATEWAY="https://gateway.glitternode.ru",
  COVER_DOMAIN="https://library.lol/covers/"

getent hosts gateway.glitternode.ru lgate.glitternode.ru
→ no result

POST https://lgate.glitternode.ru/v1/searchV2
→ curl (6) Could not resolve host
```
