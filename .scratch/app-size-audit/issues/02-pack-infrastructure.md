# 02: Pack infrastructure core

**What to build:** One shared pack module that both model bundles will use: a Range-resume fetcher with `.part` retention, cancel and progress reporting, and a storage guard; content-hash staging directories; a generalized atomic install that verifies in staging, writes `verified.json`, and renames over the old install only on success; GC rules R1–R5 (never the pinned running bundle, superseded bundles only after verified replacement, active `.part` kept across upgrades, scoped to pack roots only); and a startup sweep recovering half-renamed backups. The ONNX Runtime location step is split out of spine extraction so alignment can initialise it independently. Packs live in app-private storage keyed by bundle id — never the cache directory, never the library folder. Context: spec.md Implementation Decisions, handoff §2 decision 1.

**Blocked by:** 01 (Phase 1 removes the fallback this module replaces)

**Status:** resolved

- [ ] Fetcher resumes by Range from `.part` (hash-keyed staging names), tolerates Range-ignoring servers by restarting, reports progress, supports cancel; storage guard refuses before `.part` grows, reserving installed + incoming bytes (~2× rule)
- [ ] Hash mismatch deletes `.part`, retries once, then surfaces a retryable error; corrupted source is an error, never adopted
- [ ] Atomic install: verify in staging → `verified.json` → rename; existing verified install untouched on any failure; startup recovery sweep handles leftover `.<tag>.old-<pid>` backups
- [ ] GC obeys R1–R5 and never traverses the spine-art cache or model directories; one download at a time per pack root
- [ ] Runtime-location split out and callable from the align resolver without any spine status call; tests cover resume, retry-once, guard, atomicity, GC, and sweep at the existing resolver/install seams
- [ ] `./scripts/check.sh` passes

## Comments

Integrator closure (02): Merged via a77faaa (+ packs/ split fix aeaf899). 34 harness tests; Structure stage green after split.
