# Acquisition cover previews — ownership

Worktree `/mnt/ssd2/Projects/PocketLibrary-acq-cover`, branch
`feat/acq-cover-preview`, based on `f49a6b6`. Nothing here is released or
pushed; the integrator reviews and merges.

| Agent | Owns (writes) | Reads only / must not touch |
|---|---|---|
| acq-cover | `core/src/acquisition/parse.rs`, `core/src/acquisition/cover.rs` (new), `core/src/acquisition/mod.rs`, `core/src/api.rs`, `core/src/lib.rs`, `core/tests/acquisition.rs`, `core/tests/fixtures/libgen-cover-column.html` (new), `src/platform/types.ts`, `src/platform/tauri.ts`, `src/platform/mock.ts`, `src/platform/mockCover.ts` (new), `src/search/SearchView.tsx`, `src/search/ResultDetail.tsx`, `src/search/ResultCover.tsx` (new), `src/search/useResultCover.ts` (new), `src/styles/front-desk.css`, `src-tauri/src/lib.rs`, `tests/e2e/search.spec.ts`, `tests/e2e/search-covers.spec.ts` (new), `playwright.config.ts` (ports only), `vite.config.ts` (watch ignores only) | `src-tauri/gen/android/**`, `latest.json`, `scripts/**`, `package.json`, `docs/updates.md`, every other worktree |

Ports for this worktree: dev `1470`, preview `1471` (the shared 1420/1421
pair is reserved for the release lane).
