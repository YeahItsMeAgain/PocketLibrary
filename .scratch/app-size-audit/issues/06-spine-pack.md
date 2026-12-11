# 06: Spine pack — hosted archive, read-only status, queue kick

**What to build:** The spine bundle (same bundle id `spine-v1`, same pinned bytes, same flat installed layout) leaves the APK and arrives as the spine pack through the pack module, mirroring ticket 03 for align. Spine status becomes read-only (no install side effect); cached model-load results keep successes only and are invalidated on pack install, with missing-model errors re-checked against the filesystem. On pack completion the spine queue is kicked and the UI re-queries spine status, so queued spines generate without relaunch. Model staging into APK assets stops; release tooling publishes the spine pack content-addressed. Host-environment model paths are unchanged. Context: spec.md (slot invalidation — the #1 risk, test explicitly), handoff §3 Phase 2b.

**Blocked by:** 02, 05

**Status:** resolved

- [ ] Absent-cache resolution goes through the pack module (download → verify → decompress → atomic install); read-only `cache_ready` for status; installed layout matches what the engine expects
- [ ] Stale-error slot cannot hide a freshly installed pack: explicit test proves generation proceeds after install without relaunch, including the background-completion/process-killed path (filesystem re-derivation)
- [ ] Align works with the spine pack absent (runtime decoupling proof); Android build drops model-asset assertions, keeps the native runtime check; release-check model hash checks move off APK entries
- [ ] `./scripts/check.sh` passes with adapted spine asset tests

## Comments

Integrator closure (06): Merged via 2829243 (+ mock pin fix b359bfd, spine_assets/ split c31aad9, spine_service tests extraction eb61a65). Pack spine-v1-20db4697ba29124a.zst, 36,161,135 B; stale-slot + read-only-status tests green (53 harness tests).
