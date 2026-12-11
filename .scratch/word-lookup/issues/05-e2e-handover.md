# 05 — E2E, gate, and owner test handover

Status: ready-for-agent
Blocked by: 03, 04

- Playwright spec (`tests/e2e/word-lookup.spec.ts`) against the mock
  platform: single-word selection enables Define and the sheet shows the
  *serendipity* fixture + captured sentence; multiword selection disables
  Define; *petrichor* shows the online-tagged fixture; unknown word shows
  not-found wording; Follow-playing case pauses on open.
- Run `./scripts/check.sh`. Known baseline noise: Playwright fast failed
  pre-change with `EACCES` on `/tmp/playwright-transform-cache-1000`
  (environment, not code) — re-run with `TMPDIR=/tmp/opencode` and report
  the delta vs baseline honestly. `diagnostics.spec.ts:293` is a known
  pre-existing failure (see project memory).
- Build the signed release APK via `./scripts/android-build.sh`; verify
  `assets/dictionary/dictionary.sqlite` is present and record the new APK
  size vs the 142 MB baseline.
- **Gate: hand the APK to the owner and wait.** No `git push`, no
  `./scripts/release.sh`, no version bump until the owner tests on-device
  (select a word mid-book, airplane-mode lookup, online fallback on a
  cache-cold word, Follow pause/resume) and approves.

Acceptance: gate green or baseline-identical failures only; test APK
built + checks printed; handover message with install/test instructions
and an explicit "not pushed, awaiting your test" status.

## Comments

2026-12-11: e2e `word-lookup.spec.ts` 5/5 pass; existing
`annotations.spec.ts` 3/3 pass; Playwright fast subset 221 passed / 1
flaky (follow scroll timing, passed on retry). `./scripts/check.sh` fast
gate fails only on the pre-existing `spine_width` font-metric test —
verified identical on pristine HEAD in a separate worktree (165.6 vs
207.0 for "The Collector"); all other stages pass (structure baselines for
the four grown allowlisted files refreshed with dated reasons). Android
clippy `-D warnings` fails on 8 pre-existing lints/test errors in
align/audio/spine_service code, none in the new files. Test APK built by
`./scripts/android-build.sh` (dictionary asset assertion inside it):
151.8 MiB compressed (+10.4 MiB over the 141.4 MiB baseline = the
dictionary entry), signed `CN=PocketLibrary`, sha256
`02b621b3453856add67a621cdb4fb54182964cc0337b24f62840d2a4fdf78ecc`, copied
to `/tmp/opencode/pocketlibrary-word-lookup-test.apk`.
**Not committed, not pushed, not released — awaiting owner on-device test.**
