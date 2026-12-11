# 10: Mandatory game-style first-launch assets

**What to build:** Owner reversal of the optional design: the Assets page is no longer skippable. On first launch (whenever a pinned pack is missing) it auto-starts the missing pack downloads on an unmetered connection under one overall loading bar, stays up until every pack is ready, and offers no Continue/skip. Metered connections keep the tap-first rule with the exact-MB button. Failure keeps the reader on the page with retry. Context: spec.md owner-reversal note, ADR 0016 delivery paragraph.

**Blocked by:** 05, 06

**Status:** ready-for-agent

- [ ] No dismissal state anywhere: gate derives solely from pack status; upgrade over installed packs still falls straight through with zero downloads
- [ ] Auto-start fires once per missing pack on online+unmetered (supervisor queues one-at-a-time); paused/failed packs are never auto-retried in a loop
- [ ] Overall loading bar (received/total across packs) visible from first paint; per-pack rows, Pause/Cancel, Settings and pairing surfaces unchanged
- [ ] E2E reworked: mandatory gate/no-skip, auto-start calls, metered suppression, failure-stays-on-page; spec/ADR/checklist/ticket 09 updated
- [ ] No spine generation until every pack download has finished: the spine worker waits for the align pack too, and the queue is kicked only when both packs are in (owner clarification, ticket 10)
- [ ] `./scripts/check.sh` no new failures vs recorded baselines; rebuilt test APK re-hosted for the device pass
