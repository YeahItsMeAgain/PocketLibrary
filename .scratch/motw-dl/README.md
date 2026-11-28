# MOTW end-to-end download harness (2026-11-29)

Branch `test/motw-download`, based on master `6885b67` (the merge that added
`core/src/acquisition/motw.rs`). Owner: this worktree only.

## What was proven

A Memory of the World row chosen from a real merged search, enqueued with the
same `DownloadRequest` the UI builds (`src/search/SearchView.tsx`), downloads
through `Api::enqueue_download` + `Api::process_downloads` and lands a valid
file.

The unverified path was broken: the queue's `resolve()` treated every mirror as
a Libgen `ads.php` page, fetched the whole book with the Chrome-emulated page
client, looked for a `get.php` link inside the EPUB/PDF, and failed the row with
`mirror_failed` / "the ads page had no download link".

Fix: `direct_file_mirror()` in `core/src/download/mod.rs` hands a
`motw:`-keyed mirror straight to `fetch_to_part`, skipping page resolution.

## Harness

```bash
cd /mnt/ssd2/Projects/PocketLibrary-motw-dl
CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target/core \
  cargo test --manifest-path core/Cargo.toml --test motw_download

# live (5 user-initiated requests in total: 2 searches, 2 files, 1 range)
CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target/core \
  cargo test --manifest-path core/Cargo.toml --test motw_download -- \
  --ignored --nocapture --test-threads=1
```

Offline tests (fake host, no network):

- `a_motw_row_declares_a_direct_file_so_the_queue_fetches_it_without_an_ads_page`
- `a_truncated_motw_file_is_detected_then_retry_resumes_with_range`
- `an_unreachable_motw_host_fails_the_row_with_a_typed_error`

Live tests (`#[ignore]`):

- `live_motw_epub_and_pdf_download_through_the_queue`
- `live_motw_resume_continues_a_partial_file`

## Live run

Query: `title=Orwell and Empire` (one search). Rows from
`library.memoryoftheworld.org`, honest UA
`PocketLibrary/0.1.24 (+https://github.com/YeahItsMeAgain/PocketLibrary)`.

| File | Bytes | Declared | Magic | Validation | First progress | Done | MB/s |
|---|---:|---:|---|---|---:|---:|---:|
| `Douglas Kerr - Orwell and Empire (2022).epub` | 1,034,199 | 1,034,199 | `PK 03 04` | `unzip -t` clean, rbook landed | 537 ms | 4.49 s | 0.23 |
| `Douglas Kerr - Orwell and Empire (2022).pdf` | 1,243,015 | 1,243,015 | `%PDF-1.6` | Ghostscript 216 pages, renders page 1 | 482 ms | 6.10 s | 0.20 |

An earlier run measured 748 ms / 2.78 s (0.37 MB/s) for the EPUB and 821 ms /
4.94 s (0.25 MB/s) for the PDF; the host's throughput varies between runs.

`Done` is the first terminal poll, so it includes landing (metadata extraction
and cover), not just the HTTP body; `MB/s` is therefore conservative. `First
progress` is the first non-zero `downloads.bytes` poll, after connect/headers.

Resume: seeded 517,099 of 1,034,199 bytes into a fresh queue's `.part`, enqueued
the same live EPUB row, and the first non-zero progress was already >= 517,099 —
the host answered the queue's `Range: bytes=517099-` with 206 and the final file
was byte-identical to the first download.

Progress samples were polled every 5 ms for each row: non-decreasing, total
known before the body streamed, intermediate values observed for both files.

Truncation and unreachable-host behaviour were proven against the fake host:
the row fails `truncated_file` with the resume point kept and nothing written to
the shelf; retry sends `Range` and completes. A dead host fails the row with
`offline` and the calm "network is unavailable" message.

A Libgen download of the same book was not attempted: the mirrors are frequently
unreachable from this box, it would add unrelated traffic, and the file-level
validation above is conclusive.

Evidence files: `downloads/` beside this note (untracked).

The final gate ran against a private target root
(`/mnt/ssd2/Projects/cargo-target-motw-dl/core`): another agent's
`scripts/clean.sh --all` removed the shared debug output between two runs and a
stale `libpocketlibrary_core` was linked for one run. The private root gives a
deterministic build; the shared root is fine when no one cleans mid-build.

