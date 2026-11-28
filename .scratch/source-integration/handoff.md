# Source integration handoff (0.1.24)

Rule for whoever integrates source work next: **read and re-verify the last
source commit another agent wrote before building on it.** A summary is not
evidence — the commit is. The commit is unmerged, so nothing on `master` proves
it still holds.

## The commit to check

| | |
|---|---|
| Commit | `d41ad23 feat(acquisition): discover live Libgen domains from SLUM` |
| Branch | `feat/source-discovery` |
| Worktree | `/mnt/ssd2/Projects/PocketLibrary-sources` |
| Base | `ca073cc` (0.1.22) — 5 commits behind `master` (`d9b7346`) |
| Size | 18 files, +2826 / −187 |
| Merge preview | `git merge-tree --write-tree master feat/source-discovery` → clean, no textual conflicts |

Overlap to look at by hand, because "no textual conflict" is not "correct":

- `src-tauri/src/lib.rs` — also edited by the in-flight download transport work
  (uncommitted in the main checkout). The branch adds a discovery command; the
  merge must not drop either side's registrations.
- `src/platform/mock.ts` — `master` bumped the version/mock app info for 0.1.23;
  the branch adds mock discovery data. Confirm `MOCK_APP_INFO.appVersion` and
  `schemaVersion` still agree with `package.json` and `core`.
- `core/src/acquisition/mod.rs` (`+274`) and `mirror.rs` (`+166/−?`) — the
  branch rewires the candidate list; the transport branch changes
  `core/src/download.rs`. Check the merged shard walk still uses the merged list.

## What to verify in `d41ad23` (not trust from the description)

1. `git show d41ad23` end to end. The commit is 2826 lines; read the Rust, not
   just the stat.
2. **Additive only**: `BOOTSTRAP_MIRRORS` is unchanged, discovered hosts are
   appended, capped at 8, deduped by lowercase host, `UP` sorted before
   `DEGRADED`.
3. **Never blocks**: the refresh runs from `search()` in the background; no
   search or download path awaits the SLUM fetch, and a SLUM outage cannot turn
   into a failed search.
4. **Admission rule** is what the spec claims: only `UP`/`DEGRADED`, only
   `body_contains_pass == true`, only unprotected, only `https`, valid DNS host,
   rejects IP/localhost/bad labels/`collecting`/`PROTECTED`/`DOWN`.
5. **Failure path**: changed markup, non-200, unreadable body → warning + `last_error`,
   previous snapshot kept, no panic, no empty list.
6. **Cache**: 6 h TTL, atomic write of `source-discovery.json` beside
   `library.db`, last-good snapshot survives restarts.
7. **Fixtures** carry real dates (`slum-status-2026-11-28.json` includes a DOWN
   domain); the parser is defensive about missing keys.
8. **Settings → Sources** wording does not claim SLUM is authoritative — it is a
   candidate source, and the per-file shard probe stays the runtime truth.
9. **No version bump, no schema change, no new dependency** in the commit, and
   `npm run check:docs` stays green on the merged tree.
10. Re-run on the merged tree, not on the branch: `cargo test -p
    pocketlibrary-core acquisition`, the full core suite, `clippy -D warnings`,
    `tsc --noEmit`, `npm run build`, and the settings Playwright spec (the
    branch was verified against 0.1.22, before 0.1.23's spine/test changes).

## Boundaries

- SLUM is a **candidate-domain source, not an oracle**. Its labels are wrong in
  both directions (`libgen.gl/.la` and the four Randombook hosts work despite
  `PROTECTED`; `libgen.li` is `DOWN` yet sometimes searches). Keep the shard
  probe; discovery only widens the list.
- Memory of the World (open REST API, 180k books, 0.9–4.2 MB/s, 31–110 KB
  covers) is a **separate new provider**, not part of `d41ad23`. Treat it as
  user-initiated with caching: its `robots.txt` is `Disallow: /`.
- Parked, do not resurrect: Anna's Archive, Z-Library, WeLib, Sci-Hub (real
  challenges: DDoS-Guard, DiamWall, captcha, altcha). Sci-Net only if papers
  become a product line.
