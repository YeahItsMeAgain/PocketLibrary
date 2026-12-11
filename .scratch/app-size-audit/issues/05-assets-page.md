# 05: Assets page — first-install pack downloads

**What to build:** The dedicated Assets screen: on first launch with a ready library whenever a pinned pack is missing (missing-ness re-derived from a status command, never persisted flags; dismissal in-memory per launch), each missing pack shows a plain-language name and exact size with Download (per-pack and all) and a "Continue without downloading" path. Metered overrides show the exact MB ("Download anyway · 61 MB"). The same pack commands are reachable from Settings and from the pairing-time alignment status. The app is fully usable before packs arrive. Platform types and the browser mock mirror the new wire contract. Context: spec.md, handoff §2 decision 2.

**Blocked by:** 02, 04

**Status:** resolved

- [ ] Route gate shows the page exactly when library is ready and a pinned pack is missing; upgrade over a pack-installed install shows no page and makes no network calls
- [ ] Per-pack exact sizes, tap-first metered copy with sized override, skip path; started downloads keep running (service ticket) and progress/completion/failure are visible on return via page and Settings
- [ ] Wire types + mock updated together; e2e covers gating, sizes, metered copy, and skip; `./scripts/check.sh` passes

## Comments

Integrator closure (05): Merged via 5725c5c. 9/9 assets e2e, unit 303/303, contract+structure pass for web files (types.ts at 1222/1223 lines — note for future platform additions).
