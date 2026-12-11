# Phase 0 spike 1 — GitHub Range support

Date: 2026-12-11. Probe:

```
curl -r 0-1023 -L https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/v0.4.0/PocketLibrary-0.4.0.apk
```

Result: **206 Partial Content**, 1024 bytes downloaded, `accept-ranges: bytes`,
`content-range: bytes 0-1023/148894852` (after the 302 redirect to Azure Blob).

Conclusion: HTTP Range resume works on GitHub Release assets. The generalized
pack fetcher's restart-from-zero tolerance for Range-ignoring servers remains
as a safety net only; resume across network loss, process death, and upgrades
is expected to work against the real host.
