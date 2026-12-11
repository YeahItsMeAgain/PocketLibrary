# Ownership table (parallel work)

Integrator: this session, in `/mnt/ssd2/Projects/PocketLibrary-app-size`
(branch `feat/app-size-packs`, integration). Implementer subagents each get
their own worktree + branch off the integration tip, commit on their ticket
branch, and report; the integrator merges and runs the gate. One owner per
file; the frontier never assigns the same file twice.

| Ticket | Owns (writes) | Reads only / must not touch |
|---|---|---|
| 01 Phase 1 waste | `scripts/stage-spine-android-assets.sh`, `src-tauri/src/spine_assets.rs`, `scripts/android-build.sh`, `scripts/release-check.sh`, `scripts/android-patches/apply.py`, `src-tauri/gen/android/app/build.gradle.kts` (via applier), `docs/build.md` | `src-tauri/src/lib.rs`, align/pack code, web |
| 02 Pack core | new packs module, `src-tauri/src/asset_copy.rs`, `align_assets.rs`/`spine_assets.rs` resolver seams (post-01), `src-tauri/src/lib.rs` (only if command registration needed early) | Kotlin overlay, web, release scripts |
| 03 Align pack | `align_assets.rs`, `scripts/stage-align-android-assets.sh`, `scripts/android-build.sh`, `scripts/release.sh`, `scripts/release-check.sh` | spine assets, Kotlin, web |
| 04 Service + connectivity | Kotlin overlay (pack plugin/service), `scripts/android-patches/apply.py` (manifest), new pack supervisor, `src-tauri/src/lib.rs` invoke handler | web, align/spine resolvers |
| 05 Assets page | `src/App.tsx` gate, new Assets page component, `src/platform/types.ts`, `src/platform/mock/`, e2e spec | Rust shell, Kotlin, release scripts |
| 06 Spine pack | `spine_assets.rs`, `spine_service.rs`, `src/App.tsx` (completion re-query only, after 05), `scripts/stage-spine-android-assets.sh`, `scripts/release.sh` | align resolver, Kotlin |
| 07 Docs/ADR | new ADR, spine/alignment ADRs (supersede notes), `docs/build.md`, `docs/device-checklist.md` | all code |
| 08 Integration | gate runs + fixes only in files owned by their ticket's implementer via follow-up | — |
| 09 Device pass | `ready-for-human` (owner phone) | — |

Shared-file serialization: `lib.rs` (02/04), `release.sh` (03/06),
`android-build.sh` (01/03/06), `App.tsx` (05/06) — edges in the ticket
graph already serialize these; integrator re-checks at merge time.
Ports: none assigned (no dev server / Playwright full runs in worktrees;
integrator runs the full suite at integration).
