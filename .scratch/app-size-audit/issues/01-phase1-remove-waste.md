# 01: Phase 1 — remove APK waste (duplicate ORT asset, stripped libc++)

**What to build:** The APK shrinks from 148.3 MB to ~132.6 MB with no behavior change: the duplicate ONNX Runtime copy in the model assets is gone (the native-libs slot copy is the only one, still hash-pinned), its fallback-extraction code path is deleted in favor of a hard, intelligible diagnostics error, and the C++ runtime library ships stripped via the Android patch applier so the fix survives patch re-application. Context: spec.md, handoff §3 Phase 1, phase0-libcpp.md (mechanism + verification numbers).

**Blocked by:** None (can start immediately)

**Status:** resolved

- [ ] Staging no longer copies the verified runtime into model assets; AAR extraction, SHA verification, and native-libs placement unchanged
- [ ] Fallback extraction deleted; absent native runtime is a user-safe diagnostics error; changed docs/build descriptions updated
- [ ] Patch applier deletes the mis-scoped debug-symbols exemption and keeps an exemption for the pinned runtime library only (its release-check byte pin must still pass); optional NDK pin from NDK_HOME
- [ ] APK asserts: no duplicate runtime asset, native runtime hash unchanged, libc++ stripped intermediate is 1,253,544 bytes and its APK entry compresses to ~0.39 MB, no "Unable to strip" warning
- [ ] `./scripts/check.sh` passes; spine/align host asset tests still pass

## Comments

Integrator closure (01): Merged via 8581199. Verified at ticket 08: real APK has no duplicate ORT asset, ORT pin cdb41e8b intact, libc++ stripped intermediate 1,253,544 B / 397,503 B compressed, zero strip warnings.
