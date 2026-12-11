# 04: Pack foreground service + connectivity bridge

**What to build:** Started pack downloads continue when the user leaves the Assets screen: a foreground service (dataSync, not stopped with the task) shows a progress notification with Pause/Cancel, modeled on the existing download service — the service is a view of pack state maintained by a Rust supervisor, and completion/failure surface via notification. A platform network callback bridges metered/unmetered and lost/regained connectivity into that supervisor: nothing auto-starts or auto-resumes on metered; user-started downloads pause to "Waiting for Wi-Fi" and resume on unmetered networks. Context: spec.md Implementation Decisions (tap-first, foreground service), handoff §3 Phase 2a.

**Blocked by:** 02

**Status:** resolved

- [ ] Service starts only from a visible user tap; progress notification reflects pack state; Pause/Cancel actions reach the Rust supervisor via the JNI bridge; notification permission denied still runs the service
- [ ] Metered connections never auto-start/resume; unmetered regained resumes user-started downloads; network loss pauses with `.part` retained for Range resume
- [ ] Pack commands registered in the shell invoke handler; supervisor follows the existing download-service re-arm pattern
- [ ] Manifest registration goes through the Android patch applier (survives re-application); `./scripts/check.sh` passes

## Comments

Integrator closure (04): Merged via 98f8efc. 17/17 supervisor state tests; Kotlin compiled in the ticket-08 APK build. Wire contract consumed by ticket 05.
