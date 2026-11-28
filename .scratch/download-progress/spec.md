# Honest download progress

Branch `fix/download-progress` in worktree `PocketLibrary-dl-progress`, based on
`f49a6b6`. No release, no version bump, no push.

## The report

> A book download stays a lot of time on "Downloading 0%" until it downloads if
> it even does. I think it's doing stuff but not sure what. Maybe it's a bug — the
> progress of what it does should be displayed.

Confirmed. The queue was not lying about a stalled byte counter: it had no
phase to show and no total until the very last moment of the pre-stream work.
It also claimed 100% while the file was still being checked and written.

## What was measured

Five live searches/results and six real downloads through the production
`LibgenProvider`/`DownloadManager` code (not curl) at 2026-11-28 15:14–16:03
UTC+2, with a 50 ms poll of `list_downloads`, so every observed row is what the
UI's 450 ms poll would have shown. The fake-server tests in
`core/tests/downloads.rs` supplied the deterministic phase/timing coverage; the
live probe supplied the numbers below.

Successful small download, 284 KB EPUB (`081059…`, libgen.li):

| Phase | Start | Duration | Bytes / total | Old UI | New UI |
|---|---:|---:|---|---|---|
| Queued | 0.000 s | 0.05 s | 0 / unknown | Queued | Queued |
| Resolving | 0.053 s | 0.74 s | 0 / unknown | Downloading 0% | Finding a mirror |
| Connecting | 0.788 s | **4.88 s** | 0 / unknown | **Downloading 0%** | Connecting |
| Downloading | 5.668 s | 0.57 s | 0 → 284 KB / 284 KB | 0% → 49.6% | Downloading 0 B of 284 KB → 49% |
| Verifying | ~6.18 s | < 0.05 s | 284 KB / 284 KB | 100% | Checking the file (99%) |
| Landing | 6.234 s | 0.36 s | 284 KB / 284 KB | 100% | Adding to your library (99%) |
| Completed | 6.597 s | — | 284 KB / 284 KB | Added to library | Added to library (100%) |

Successful large download, 36.5 MiB PDF (`ad489…`, libgen.li):

| Phase | Start | Duration | Bytes / total | Old UI | New UI |
|---|---:|---:|---|---|---|
| Resolving | 0.002 s | 0.66 s | 0 / unknown | Downloading 0% | Finding a mirror |
| Connecting (stalled, hit 12 s first-byte bound) | 0.664 s | **12.29 s** | 0 / unknown | **Downloading 0%** | Connecting |
| Resolving (fresh ticket, same host) | 12.953 s | 1.12 s | 0 / unknown | **Downloading 0%** | Finding a mirror |
| Connecting (headers at 25.195 s) | 14.075 s | **11.12 s** | 0 / unknown | **Downloading 0%** | Connecting |
| Downloading | 25.195 s | 70.61 s | 0 → 36.5 MB / 36.5 MB | 0% → 99.5% | Downloading 0 B of 36.5 MB → 99% |
| Verifying | 95.801 s | 0.107 s | 36.5 MB / 36.5 MB | **100%** | Checking the file (99%) |
| Landing | 95.908 s | 0.910 s | 36.5 MB / 36.5 MB | **100%** | Adding to your library (99%) |
| Completed | 96.818 s | — | 36.5 MB / 36.5 MB | Added to library | Added to library (100%) |

The first byte arrived at 25.409 s (the 25.195 s sample is the phase update that
precedes the body). **The old UI showed `Downloading 0%` for 25.2 seconds on a
download that then succeeded.** The small book showed 0% for 5.7 s. That is the
reported hang.

Rate during the large body was ~540 KB/s (37.8 MB in 70.6 s), varying between
~300 KB/s and ~2.4 MB/s. Reading back and hashing the 38 MB file took 0.107 s;
the fake SAF write plus PDF metadata extraction and catalogue insert took
0.91 s. On a phone the SAF copy is the part most likely to take seconds; the
landing phase is now written before that call.

## Why it sat at 0%

1. `downloadPercent` needs `totalBytes`. `DownloadManager::fetch_to_part` only
   calls `update_download_progress(..., Some(total))` **after** `send()` has
   resolved and the response headers are parsed. Mirror resolution (ads page →
   `get.php` ticket) and the wait for response headers are invisible in the
   persisted row, so its percent is 0.
2. The row had no phase field at all. `state = running, bytes = 0,
   total_bytes = null` was the only thing the UI could see for 5–25 s.
3. There was no first-byte/header timeout. A host that accepted the TCP
   connection but never sent headers left the row in `connecting` until the
   file client's whole-request timeout (120 s), repeated across up to five
   mirrors and three passes. The first probe was still stuck after 14 minutes
   on `libgen.la`; the 37 MB run above hit the same stall twice on libgen.li
   and only succeeded on a fresh ticket.
4. `downloadPercent` reported all of `bytes / total` while the row was still
   running. When the body ended, bytes == total, so the bar showed 100% during
   `fs::read` + magic + BLAKE3, the SAF write, metadata extraction and the
   catalogue insert. The book was not in the library yet.
5. Progress events were not being lost: there is no download event in the
   Tauri shell, by design; the App polls `listDownloads` every 450 ms. The
   missing fields, not the poll, were the problem.

Ruled out:

- **Content-Length absent**: every successful CDN response in the sample had
  it (`711168`, `1443733`, `38305474`). A 200 without a declared length is
  still rejected as `truncated_file` (existing safety); that path was not the
  cause on these mirrors.
- **Range/206 resume path**: the existing truncation/resume tests still pass;
  no resume was involved in the stalled runs.
- **Whole download finishing before the first event**: the opposite; the
  pre-stream work was the long part.

## "If it even does": live failure numbers

Five-book live run (Dune query, before the timeout changes; 20 s first-byte
bound was not yet in the build, so the old 120 s client timeout applied until
the first probe was killed):

| Book | Result | Wall time | What the row showed |
|---|---|---:|---|
| 284 KB EPUB | completed | 6.6 s | resolve → connect → download → land |
| 704 KB EPUB | failed `offline` | 71.2 s | tried li, bz, vg, la, gl twice; all stalled in connecting |
| 1 MB EPUB | failed `offline` | 22.1 s | all five hosts tried once; no headers |
| 3 MB EPUB | failed `mirror_failed` | 48.3 s | 503 from the CDN on the surviving host |
| 9 MB EPUB | failed `mirror_failed` | 66.2 s | first-byte timeouts on all five, both passes |

That is **1 of 5 successes**, with failures taking 22–71 s and one earlier
attempt still stuck after 14 minutes. A second run (Harry Potter query) under
the same pre-fix configuration spent 240 s walking five hosts × three passes on
its first book and failed with `Trying another mirror failed.`; it was stopped
there. The 37 MB PDF was separately verified to download through the same
mirror in 17 s with curl, so the mirrors were not globally down: the
tickets/CDNs for individual books were stalling, and the runner had no bound
worth the name.

After the fix, the same 37 MB book was downloaded successfully end to end. Its
first attempt stalled for 12 s and was reminted; the second delivered the body
after another 11.1 s wait for headers. A targeted rerun of the 260 KB EPUB that
had taken 240 s in the five-host app run was given only libgen.li (the direct
probe inherits the result's ads URL): it failed honestly in **27.1 s** after
two 12 s header stalls, instead of 240 s. The worst case in the app is now
bounded at 12 s per header attempt × 5 hosts × 2 passes, plus resolution and
the 30 s mid-body stall bound, rather than the old 120 s × 5 × 3. Failures that
used to look like a silent hang now show `Connecting`, `Trying another
mirror…` and a terminal reason within a bounded walk.

Every failed row carried a typed reason (`truncated_file`, `mirror_failed`,
`offline`) and reached the Retry affordance; no failure was left in `running`.
The UI now shows the phase and the failover note while that retrying happens.

## The fix

### Core

- `DownloadPhase` (`queued`, `resolving`, `connecting`, `downloading`,
  `verifying`, `landing`, `preparing`) on `Download`, persisted in migration
  8 (`downloads.phase`, nullable, checked). Terminal rows clear the phase.
- `claim_queued_downloads` starts a row at `resolving`;
  `update_download_attempt` records the mirror and the `Trying another
  mirror…` note in that phase.
- `fetch_to_part` writes `connecting` **before** `send()`, then writes
  `downloading` with the total as soon as the headers arrive — before the body
  starts. The first streamed chunk updates bytes immediately; later chunks are
  throttled to one write per 100 ms, and the final byte is always written.
- After the body: `verifying` is written before `fs::read` / magic / BLAKE3,
  and `landing` before the SAF write, metadata extraction and catalogue insert.
- `complete_download` clears the phase, so completed is the only 100% state.
- New bounds: 12 s for response headers (`connecting`), 30 s without a body
  chunk, 1800 s whole request as a backstop, 12 s per ads/get page request.
  Mirror passes reduced from 3 to 2. The 200-without-length policy is
  unchanged.

### UI

- `src/downloads/format.ts` owns the labels: Finding a mirror, Connecting,
  Downloading `12.4 MB of 46.1 MB`, Checking the file, Adding to your
  library, Preparing the spine.
- When the total is unknown the bar is indeterminate (`is-indeterminate`, an
  animated sweep plus `aria-valuetext`) and labels bytes · rate, e.g.
  `12.4 MB · 3.2 MB/s`; the determinate bar and percent return as soon as the
  total is known. Rate is a smoothed reading of successive poll samples, so it
  needs two ticks and never invents a speed.
- A running row is capped at 99%. 100% is only ever the completed row.
- Resolving/connecting rows show the phase label without an empty progress
  bar; the bar appears with the first total/byte.
- `Preparing the spine` is derived from the existing spine-activity per-book
  job state (waiting/working) for a completed download. The spine queue is
  owned by the shell, so the download row does not persist that phase.

## Tests

- `core/tests/downloads.rs`: new `phases_are_visible_before_and_after_the_body`
  asserts resolving → connecting → downloading → landing order, the total and
  zero-byte update before the body, the unknown-total connecting window, landing
  with the full byte count while still running, and no phase on completion.
  Failure/cancel rows assert a cleared phase. All 24 download tests pass.
- `core/src/migrations.rs`: `version_seven_gains_the_download_phase_column`
  plus the existing migration tests; all pass.
- `tests/e2e/ui-helpers.spec.ts`: phase labels, 99% cap, indeterminate helper,
  unknown-total text never reads `0%`, completed 100%. Includes the regression
  assertion for the old `Downloading 0%` copy.
- `tests/e2e/downloads-progress.spec.ts` (new): the queue walks every phase;
  unknown total renders the indeterminate bar with bytes and rate; a landed
  book shows `Preparing the spine` while its job is paused; a failure shows the
  reason, Retry and Report. Evidence shots at 390 px / DPR 2 are under
  `.scratch/download-progress/evidence/`.
- Existing `tests/e2e/search.spec.ts` download tests still pass.
- `npm run build` passes.
- `cargo test` (core), `cargo fmt --check` and `cargo clippy --all-targets -D
  warnings` pass.
- `node scripts/check-docs.mjs` passes (schema 8); `check-contract.mjs` only
  reports the generated `src-tauri/gen/android/app/tauri.properties` absent in
  this worktree.

Evidence files:

```
phase-resolving.png      Finding a mirror
phase-connecting.png     Connecting
phase-downloading.png    determinate bar, 7.7 MB of 46.1 MB
phase-indeterminate.png  15.4 MB · 11.4 MB/s, indeterminate bar
phase-verifying.png      Checking the file, 99%
phase-landing.png        Adding to your library, 99%
phase-preparing.png      Preparing the spine
failure-retry.png        mirror refused or timed out + Retry/Report
probe-five-books.txt     raw 50 ms sample log, five-book live run
probe-large-pdf.txt      raw log, 36.5 MiB successful live download
probe-failure.txt        raw log, bounded failure after the fix
```

## Remaining risk

- **Slow but alive mirrors.** 12 s to headers may be too tight on a very slow
  mobile connection. We saw a healthy first byte take 4.9 s (small book) and
  11.1 s on the retry of the large book. If real devices fail more often,
  raise `FIRST_BYTE_TIMEOUT`; the phase will still be honest.
- **Mirrors without a length.** A 200 response with no `Content-Length` is
  still rejected as truncated rather than streamed as an unknown-total body.
  That keeps the truncation guarantee, but means the indeterminate-with-bytes
  state is exercised in tests/mocks and only transiently in production before
  headers arrive. Supporting it safely would need a post-body ZIP
  central-directory / PDF EOF check before the file enters the library.
- **SAF copy duration.** The host landing took 0.91 s. On a phone, copying
  46 MB through SAF can take seconds; `landing` is written before
  `write_file`, so it will be visible, but it has not been measured on a
  device in this task.
- **Spine preparation** is UI-derived, not persisted. If the app is killed
  between landing and the spine job, a completed row says `Added to library`
  rather than `Preparing the spine`; the spine queue itself still resumes.
- **Sample size and network variance.** Five-book live samples are small and
  Libgen mirror health changes hourly. The failure rates above are evidence of
  the old unbounded stall, not a stable population estimate.
- **Download mirror health** is still not fed into `HealthRegistry`; only
  search does that. Out of scope here.
