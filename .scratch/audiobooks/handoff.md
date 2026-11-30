# Handoff — audiobooks

State at the end of the planning-and-first-ticket session, 2026-11-29.

## Where

- Worktree: `../PocketLibrary-audiobooks`, branch `feat/audiobooks`, cut from
  `0371b68` (0.1.27). `master` was never touched; another agent's spine-studio
  and release work stays in the main checkout.
- Commits: `f018ab5` (spec, ADRs, glossary, prototype, tickets) and `b929e94`
  (ticket 01).
- `npm ci` has run in the worktree. Host Rust builds share
  `/mnt/ssd2/Projects/cargo-target`; `check.sh` sets that itself.
- Give this worktree its own ports before running Playwright:
  `POCKETLIBRARY_DEV_PORT=1440 POCKETLIBRARY_PREVIEW_PORT=1441`.

## Done

**Ticket 01 — an audiobook becomes a Book on the shelf.** `format` gains
`audio`; migration 9 rebuilds `books` for the CHECK and adds `narrations` (one
per Book, `ON DELETE CASCADE`). The scan takes `.m4b`/`.m4a`, reads duration from
`mvhd`, refuses `.aax`/`.aa` and encrypted sample entries as `drm_protected`, and
refuses junk as `invalid_audio`. An audiobook is shelved, labelled and given a cover
like a Book; the Flip hides Read until the player exists.

Tests: `cargo test --test scan` (19 pass, five of them new), the migrations
suite (four pass, one new), `check.sh` fast gate — everything green except two
Playwright tests that flake under CPU load and pass in isolation
(`smoke.spec.ts` brass drawer, `reader.spec.ts` desk readout).

## Next, in dependency order

1. **Ticket 08 — benchmark gate** is running in a background agent; its work sits
   in `.scratch/audiobooks/bench/` (untracked). When it reports, put the named
   model and bundle id into ADR 0009 and commit the report.
2. **Ticket 02 — native playback** is the critical path but cannot be verified
   here: it needs a real Android device pass (screen off, lock screen, kill and
   resume). The Kotlin service goes in the overlay under
   `scripts/android-patches/overlay/`, registered the way `UpdatesPlugin` is.
3. **Ticket 06 — pairing** is the next ticket that is fully testable headlessly.
   Two details the ticket does not spell out and which the implementer will hit:
   - a paired narration's identity lives in `narrations.content_hash`, so the
     scan must reconcile narrations as well as books or it will re-create an
     audio-only Book on every rescan;
   - pairing works in both arrival orders (recording first, reading file first),
     and both end in the same one-row state.
4. Tickets 03/04 follow 02; 07, 12 and 13 are independent of the player except
   for the parts of their UI that say "Listen".

## Open design items

- The ♪ spine mark is deliberately out of the first slice (see the prototype
  notes for why the head band is risky).
- The alignment model is unnamed until the benchmark reports; ADR 0009 explains
  why that is a gate rather than a gap.

## Running the gate

`./scripts/check.sh` from the worktree. Logs pile up in a temp dir unless
`CHECK_LOG_DIR` is set. If Playwright fails one or two unrelated specs, re-run
them alone before believing it: this host was running a model benchmark in
parallel and timing-sensitive specs flaked.

## Release gate: manual testing first

Do not open a PR, and do not merge `feat/audiobooks` into `master`, until the
user has tested the build locally, extensively, and said it is ready. The branch
and the worktree are the only place this work lands until then; `check.sh` green
is necessary, not sufficient. The device pass in `docs/device-checklist.md` is
the user's to run, on their phone.
