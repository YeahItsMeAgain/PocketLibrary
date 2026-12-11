# 03: Align pack — hosted archive replaces APK-bundled model

**What to build:** The alignment bundle (same bundle id, same pinned bytes) leaves the APK and arrives as one project-hosted pack: the resolver derives the content-addressed URL from bundle id + compiled-in packed hash, downloads through the pack module, decompresses via the existing packed-asset path, and installs atomically. Android staging and APK assertions for the align model are removed. Release tooling publishes the pack to the app release that introduces its pins, refuses to overwrite an existing content-addressed name, and verifies the public URL. Context: spec.md, handoff §3 Phase 2a (align parts), phase0-range.md.

**Blocked by:** 02

**Status:** resolved

- [ ] Resolver order: verified cache → pack download (no APK-asset step, no third-party upstream URL anywhere)
- [ ] Installed files reproduce today's pinned model exactly; corruption semantics ("error, never adopted") and retry-once preserved
- [ ] Android build no longer stages align assets; APK contains no align assets; release tooling publishes the pack immutably and refuses clobber
- [ ] Adapted align/pack unit tests pass; `./scripts/check.sh` passes

## Comments

Integrator closure (03): Merged via ba09ce2 (+ align_assets/ split fix). Pack align-wav2vec2-base960h-int8-en-v1-2c8fab2a905306b6.zst, 60,952,420 B; release-check alignment section PASS.
