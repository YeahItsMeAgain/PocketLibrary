# 0.1.24 release plan

Owner: this session. **No other session commits to or merges into `master`
until 0.1.24 ships.** Everyone else keeps to their own worktree and reports.

## What is in it

| Change | State |
|---|---|
| Spine tracking fixes (`d9b7346` → `c02fe31`): Art fill, Cloth/Typography centring, Art medium-title growth | on master, CI green at `9ad1a0d`/`d366bce` |
| Live Libgen domain discovery from SLUM (`feat/source-discovery`, cross-checked) | merged as `850ee7c` |
| Build hygiene (`chore/build-hygiene`): release-only builds, shared cargo target, `scripts/clean.sh` | waiting on the worker; branch predates `7640ee4`, needs a re-merge |
| Other agents' merges (`7640ee4`: cover gate split, download module split, agent checks) | on master, CI pending |

## Why the version must move

`latest.json` says `0.1.23`, and the app offers an update only for a *newer*
semver (`core/src/updates.rs`, `is_newer_than`). The two post-publish rebuilds
of 0.1.23 never reached anyone already on 0.1.23. Rule now written in
`docs/updates.md` ("Never rebuild a published version").

## Order

1. Green CI on the current `master` (`37ad6c4` at the time of writing).
2. Merge `chore/build-hygiene` once its worker reports, re-merge master into it
   first if `git merge-tree` shows drift.
3. Bump `0.1.24` / versionCode `1024` in every copy: `package.json`,
   `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `core/Cargo.toml`,
   `src/platform/mock.ts`, `src-tauri/gen/android/app/tauri.properties`.
4. `docs/release-0.1.24.md` in the notes voice: plain opening,
   `## What you'll see`, mechanism only below `## Why it happened` / `## Numbers`.
   `npm run check:docs` enforces it.
5. `scripts/release.sh`, then verify tag → commit, asset size/SHA, public
   `latest.json`.
6. `scripts/clean.sh` over the per-worktree debug targets (main `src-tauri`
   was 21 GB; seven worktrees at ~8 GB each). Never touch release profiles.

## Known follow-ups, not in 0.1.24

- Discovered hosts do not join `expand_libgen_mirrors`, so a search answered by
  a discovered-only host has no cross-mirror download failover
  (`core/src/acquisition/parse.rs`). Needs the active list threaded into the
  parser.
- Memory of the World provider (open REST API, 180k books, 0.9–4.2 MB/s).
- Transport remainder: shard as health unit, ticket mints, prefetch.
- Anna's Archive / Z-Library / WeLib / Sci-Hub stay parked.
