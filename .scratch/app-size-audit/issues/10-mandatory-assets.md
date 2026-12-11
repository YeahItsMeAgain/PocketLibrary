# 10: Mandatory game-style first-launch assets

**What to build:** Owner reversal of the optional design: the Assets page is no longer skippable. On first launch (whenever a pinned pack is missing) it auto-starts the missing pack downloads on an unmetered connection under one overall loading bar, stays up until every pack is ready, and offers no Continue/skip. Metered connections keep the tap-first rule with the exact-MB button. Failure keeps the reader on the page with retry. Context: spec.md owner-reversal note, ADR 0016 delivery paragraph.

**Blocked by:** 05, 06

**Status:** resolved

- [x] No dismissal state anywhere: gate derives solely from pack status; upgrade over installed packs still falls straight through with zero downloads
- [x] Auto-start fires once per missing pack on online+unmetered (supervisor queues one-at-a-time); paused/failed packs are never auto-retried in a loop
- [x] Overall loading bar (received/total across packs) visible from first paint; per-pack rows, Pause/Cancel, Settings and pairing surfaces unchanged
- [x] E2E reworked: mandatory gate/no-skip, auto-start calls, metered suppression, failure-stays-on-page; spec/ADR/checklist/ticket 09 updated
- [x] No spine generation until every pack download has finished: the spine worker waits for the align pack too, and the queue is kicked only when both packs are in (owner clarification, ticket 10)
- [x] Bar-only gate page (owner follow-up after device screenshot): no per-pack rows or download options on the Assets page — overall bar, one status line, at most one action; connectivity classification is live from plugin creation so auto-start cannot deadlock on boot-time Unknown; the spine activity chip stands down while the gate covers the library
- [x] `./scripts/check.sh` no new failures vs recorded baselines; rebuilt test APK re-hosted for the device pass

## Comments

Integrator closure: mandatory gate + overall bar + auto-start (metered tap retained) implemented web-side; spine worker waits for align pack too (9ad9904). Assets e2e 9/9, unit 303/303, contract/structure/docs pass; android-build exit 0, APK 35,124,211 B sha256 7603db5d9f655782 re-hosted at http://192.168.31.221:18765/. Device proof remains ticket 09.

Follow-up closure (device screenshot): bar-only page, unconditional auto-start with supervisor metered enforcement, PackPlugin connectivity registered at construction, spine/align chips stood down behind the gate. Assets e2e 8 pass + 1 retry-pass; android-build exit 0, APK 35,124,915 B sha256 cceba10996441e27 re-hosted.
