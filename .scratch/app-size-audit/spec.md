# Spec: shrink the APK, then move spine/align models to downloadable packs

**Status:** ready-for-agent
**Source:** handoff.md + report.md in this directory (audit of the 0.3.0 APK);
owner decisions from the grill-with-docs round, 2026-12-11.

## Problem Statement

PocketLibrary's release APK is 148.3 MB, of which roughly three quarters is two
ONNX model bundles (spine art generation and narration alignment) plus a
duplicated copy of the ONNX Runtime library. Every user downloads those bytes
on every install and upgrade even if they never generate a spine or pair
narration, and a fresh install's footprint is 232 MB before any model cache is
counted. The models are pinned, versioned bundles: the user should only pay
for them once, on demand, and never again across upgrades.

## Solution

Shrink the base APK in two moves. First remove in-place waste (the duplicate
ONNX Runtime asset and an unstripped C++ runtime library): 148.3 MB → 132.6 MB.
Then move each model bundle out of the APK into a downloadable **pack** — a
content-addressed, hash-pinned archive hosted by this project on GitHub
Releases, fetched once on first use, verified, and cached in app-private
storage where it survives APK upgrades: align pack out → 71.7 MB, spine pack
out → 35.3 MB base APK. On first launch (and whenever a pinned pack is
missing) the user meets a dedicated Assets screen — mandatory and
game-style (owner reversal, ticket 10): it explains each missing pack in
plain language with its exact size, auto-starts the downloads on an
unmetered connection under one overall loading bar (sized tap on
metered), keeps downloading in the background via a foreground service,
and only opens the library once every pack is ready.

## User Stories

1. As a new user, I want a small first download (~35 MB), so that installing the app is fast and cheap on data.
2. As a new user, I want to be told exactly what the model downloads are and exactly how big each one is, so that I know what my first launch is fetching.
3. As a user on a metered connection, I want nothing to download without my tap, and the button to show the exact megabytes, so that I never spend mobile data by surprise.
4. As a user, I want to start a pack download and leave the Assets screen (or background the app), so that the download continues with a progress notification I can pause or cancel.
5. As a user who loses connectivity mid-download, I want the download to resume from where it stopped — across network loss, app death, and app upgrades — so that I never restart a 61 MB fetch from zero.
6. As a user, I want a failed or interrupted pack download to keep its partial bytes (except on hash mismatch, which retries once), so that retrying is cheap.
7. As a user upgrading the app, I want already-downloaded packs to survive the upgrade untouched — no re-download, no Assets screen — so that upgrades stay small and instant.
8. As a user, I want a half-installed or corrupted pack never to replace a working one, so that a failed update can't break spine generation or alignment that works today.
9. As a new user, I want downloads to start automatically on first launch under one overall progress bar, so that the app is ready to use with no hunting through settings (owner reversal: mandatory, game-style — supersedes the original skip story).
10. As a reader, I want spine generation to queue while the spine pack is missing and to fire automatically when it arrives — without relaunching the app — so that my shelf fills in on its own.
11. As a reader, I want Follow narration alignment to stay honestly off until the align pack arrives, instead of failing obscurely, so that I know what to download to enable it.
12. As a user pairing narration for the first time, I want the existing alignment status to offer the pack download in place, so that I don't have to hunt for the Assets screen.
13. As a user low on storage, I want downloads refused up front when there isn't room for the pack plus its working space, with a clear message, so that I never fill the disk with a doomed download.
14. As a user, I want pack progress visible from the Assets screen and Settings after returning from the background, so that completion and failure are never silent.
15. As a returning user whose pack was wiped (uninstall / clear storage), I want the Assets screen to offer the same downloads again by bundle, so that recovery is one tap per pack.
16. As a sideloading user with no store account, I want packs served from the project's own releases under immutable content-addressed names, so that an upstream re-publish can never silently change what my app installs (the Hugging Face incident).

## Implementation Decisions

- **Pack vs bundle.** A *pack* is the downloadable content-addressed archive
  (`<bundle-id>-<sha256[:16]>.zst`); a *bundle* is the installed, verified
  model set on disk, keyed by bundle id. Bundle ids (`spine-v1`,
  `align-wav2vec2-base960h-int8-en-v1`) and pinned bytes do not change in this
  migration — packs decompress to exactly today's models.
- **Hosting.** Project-hosted GitHub Release assets only, never a third-party
  upstream URL. URLs are derived in code from bundle id + compiled-in packed
  SHA-256 (hashes stay compiled in). Packs attach to the app release tag that
  introduces their pins. Release tooling refuses to overwrite an existing
  content-addressed pack name; packs are never clobbered.
- **Storage and upgrade survival.** Packs install under the app-data
  directory (app-private internal storage, beside the library database),
  keyed by bundle-id directory + `verified.json`. Never the cache directory
  (the OS purges it). Unchanged bundle id on upgrade ⇒ the existing verified
  install passes with zero network. Uninstall / clear-storage wipes packs
  (accepted); clear-cache does not touch them.
- **Atomic install and GC.** Verify in a content-hash staging directory
  (staging/`.part` names include the pack hash, so resume offsets only match
  identical bytes) → write `verified.json` → rename; the old install is
  replaced only on success. GC rules: never delete the running app's pinned
  bundle; delete a superseded bundle only after its replacement is verified;
  keep the active bundle+hash `.part` across upgrades/restarts; GC is scoped
  to pack roots only and never traverses the spine-art cache or model dirs;
  deletions inside pack trees happen only within the install itself. A
  startup sweep recovers half-renamed `.<tag>.old-<pid>` backups after
  process death mid-rename.
- **Generalized pack module.** One shared module owns the Range-resume
  fetcher (`.part` retention, cancel + progress, storage guard with headroom
  for part+installed bytes coexisting), content-hash staging, the generalized
  atomic install + `verified.json` write (today duplicated for spine and
  align), GC, and the recovery sweep. One download at a time per pack root.
  Range resume is verified against GitHub Release assets (Phase 0 spike,
  `phase0-range.md`: HTTP 206, `accept-ranges: bytes`); the fetcher still
  tolerates Range-ignoring servers by restarting.
- **Tap-first downloads.** Nothing auto-starts or auto-resumes on metered
  connections; the override button shows the exact MB. Default is
  unmetered/Wi-Fi only. Connectivity state (metered/unmetered, lost/regained)
  is bridged from the platform network callback into the pack supervisor,
  which pauses to a "Waiting for Wi-Fi" state and resumes on unmetered
  networks for downloads the user explicitly started.
- **Foreground service.** Started downloads continue in a foreground service
  (dataSync type, not stopped with the task) modeled on the existing download
  service: a progress notification with Pause/Cancel, derived from pack
  state; the service is a view of that state and outlives the activity.
  Downloads only ever start from a visible user tap, satisfying platform
  FGS-start rules. Notification permission denial still runs the service; the
  Assets screen remains the progress surface.
- **Assets screen (mandatory, game-style; owner reversal 2026-12-11,
  ticket 10).** Shown on first launch with a ready library whenever a
  pinned pack is missing, and it stays until every pack is ready — there
  is no skip/continue. Missing-ness is re-derived from a status command,
  not persisted flags. On an unmetered connection the downloads auto-start
  (queued one at a time by the supervisor) under one overall loading bar;
  on a metered connection the sized tap starts them. The page itself is
  bar + status + at most one action — no per-pack rows or download options
  (owner, ticket 10 follow-up); per-pack detail and controls live in
  Settings and the pairing-time alignment status, which drive the same
  pack commands.
  Strings disclose exact MB, especially on metered override.
- **Before packs land the app is gated; after they land everything
  works.** The spine queue still waits (persisted across relaunch) and
  does not start until *every* pack has arrived (owner, ticket 10): the
  spine pack landing alone never starts generation while another pack is
  still downloading behind the gate. Follow stays off with existing honest
  copy until the align pack lands.
- **Slot invalidation.** Spine status becomes read-only: it no
  longer triggers model installation as a side effect. Cached model-load
  results keep successes only and are invalidated on pack install; a
  missing-model error is re-checked against the filesystem. Once every
  pack is in, the spine queue is kicked and the UI re-queries spine
  status — spines must generate without relaunch after a background
  download (this is the #1 risk and gets an explicit test).
- **Decoupled ONNX Runtime init.** Splitting the runtime-location step out
  of spine extraction so alignment can initialise the runtime independently
  of the spine status call. The runtime itself stays in the base APK's
  native-libs slot permanently (the platform forbids loading it from
  app-private storage) — no runtime pack, no split APKs.
- **Phase 1 removals.** The duplicate runtime asset copy is removed together
  with its fallback-extraction code path; an absent native runtime becomes a
  hard, user-safe error visible in diagnostics. The C++ runtime library ships
  stripped via a build mechanism that survives the patch-reapplying Android
  build (mechanism identified by the Phase 0 libc++ spike).
- **Delivery shape.** Packs only — no full bundled APK alongside the small
  base in this spec (hybrid decision deferred until after the spine-pack
  device pass). No manual pack import. Dictionaries stay bundled per ADR
  0015. Sideload-only distribution stays.
- **Documentation.** A new ADR supersedes the vendoring passages of the
  alignment ADR (immutable self-hosting instead), the spine-engine ADR's
  delivery note is updated, and build/device-checklist docs describe the new
  staging, APK-content assertions, and upgrade-survival checks.

## Testing Decisions

Good tests verify external behavior through public seams, not internals;
expected values come from independent sources (pinned hashes/sizes from the
audit), never recomputed the way the code computes them.

Confirmed seams (owner-approved):

1. **Rust resolver/install seams** — the existing injected-resolver test
   seams for spine and align bundles, adapted: verified-cache hit (zero
   network), `.part` resume by hash, hash-mismatch delete-and-retry-once,
   storage guard, atomic install leaving the old bundle untouched on
   failure, GC rules R1–R5, startup recovery sweep, slot invalidation after
   install, read-only status. Prior art: the current spine/align asset unit
   tests.
2. **Platform wire contract + browser mock + e2e** — Assets screen gating
   (ready library + missing pack), per-pack sizes, tap-first metered copy,
   skip path, completion re-querying spine status. Mock mirrors the wire
   contract per repo rule.
3. **APK/script assertions** — Android build + release checks assert the
   duplicate runtime asset and model assets are absent, the native runtime
   slot copy matches its pin, and pack publishing refuses clobber. Prior art:
   existing APK-content assertions in the build/release scripts.
4. **Device checklist (manual, owner's phone)** — fresh install → Assets
   screen → Wi-Fi download continues in background with Pause → complete →
   Follow works; metered → "Waiting for Wi-Fi" + sized override; kill
   mid-download → relaunch resumes on the mandatory page; spine pack
   completing generates queued spines without relaunch (pause the other
   pack to stage it); align works without any spine status call;
   **upgrade over a pack-installed build → no Assets
   screen, no network**. The one gate is `./scripts/check.sh` before code
   changes; Android build is the supported APK path.

## Out of Scope

- Dictionary pack (ADR 0015: bundled, hard offline requirement).
- ONNX Runtime pack and any split-APK / store delivery.
- Third-party pack hosting, signed packs manifest (optional later).
- Bundle-id, pin, weight, or model-export changes during migration.
- Manual pack import via the library folder (stretch, owner-declined here).
- Full bundled APK alongside the small base (deferred decision).
- Rejected size ideas from the audit: spine zstd-in-APK, `panic="abort"`,
  ABI splits, pdf.js trimming, `opt-level="z"` (separate spike if ever).

## Further Notes

- **Rebase + assets-v1 + dictionary pack (2026-12-11, ticket 11):** the
  branch was rebased onto `origin/master` (0.4.4) before ticket 11.
  Owner decisions then amended this spec: (1) pack hosting moved from the
  per-version app release tag to one stable **`assets-v1`** GitHub release
  (content-addressed names carry the pin, so one tag serves every build;
  `assets-v1` must never become GitHub's Latest release — the app release
  owns Latest so `/releases/latest/download/latest.json` resolves, after
  creating `assets-v1` once displaced it and broke the updater endpoint);
  the app APK/`latest.json` still publish to `v<version>`. (2) The
  dictionary became a downloadable pack (raw SQLite, byte-identical to
  master's bundled DB, 26,046,464 bytes), superseding ADR 0015's bundled
  rule and the "Dictionary pack" Out-of-Scope line above; it is the third
  mandatory-gate catalog entry, and its installed DB stays writable
  (online cache, never re-hashed). Pack editing/publishing procedure:
  `docs/asset-packs.md`.
- **Owner deviation (2026-12-11):** the verify-before-removing `spine.log`
  phone check for the ORT fallback is waived by explicit owner decision
  ("skip check, proceed"), overriding the handoff's escalate-if-firing rule.
  Mitigation retained: the absent-runtime case becomes a hard, intelligible
  diagnostics error after removal.
- **Owner reversal (2026-12-11, ticket 10):** the optional/skip design is
  replaced by mandatory game-style first-launch downloads with an overall
  loading bar. Metered tap-first with exact MB is retained; unmetered
  auto-starts. This supersedes the "Continue without downloading" and
  usable-before-packs decisions above wherever they conflict.
- **Sequencing:** whole plan in one run (`implement-spec`): spec + tickets
  on this branch, implementer subagents per ticket on the task graph,
  integrator merges. Repo parallel-work rules apply: one worktree per
  agent, ownership table before parallel edits, single integrator runs the
  gate and commits. This session is the integrator; work happens in the
  `feat/app-size-packs` worktree off `master`.
- Phase 0 spikes are complete. Range: HTTP 206 + `accept-ranges: bytes`
  on GitHub Release assets (`phase0-range.md`). libc++: the library is
  force-symlinked into jniLibs by the Tauri CLI's cargo-mobile2 on every
  build, and AGP's strip task silently copies it verbatim because a
  mis-scoped template debug-symbols exemption resolves globally
  (upstream tauri#15884). The durable fix deletes that exemption in the
  Android patch applier (keeping an exemption for the pinned ONNX Runtime
  library only, whose byte-identical packaging a release check asserts);
  AGP then strips with `--strip-unneeded` → 1,253,544 bytes (the audit's
  1,253,080 was `--strip-all`; compressed size is ~0.39 MB either way).
  Full evidence: `phase0-libcpp.md`.
- Numbers: today 148.3 MB → Phase 1: 132.6 MB → align pack out: 71.7 MB →
  spine pack out: 35.3 MB base. Pack wire sizes from today's exact files:
  align 60.95 MB, spine 36.21 MB.
- **Baseline gate (clean `master`, 2026-12-11):** `./scripts/check.sh`
  failed on two pre-existing environment/code issues, neither from this
  spec: the TypeScript stage could not find `tsc` (fresh worktree had no
  `node_modules`; fixed by `npm ci`), and core Rust test
  `spine_width::tests::widths_match_the_typescript_spine_style` fails
  deterministically (band height 165.6 vs expected 207.0 for
  `shelf-lean-824`), verified by isolated rerun. Integration verification
  compares against this baseline instead of owning the fix.
