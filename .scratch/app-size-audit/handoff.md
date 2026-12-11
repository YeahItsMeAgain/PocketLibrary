# Handoff: shrink the APK, then move spine/align models to downloadable packs

For a fresh agent session with no memory of the audit conversation. Read this
file, then `.scratch/app-size-audit/report.md` (the full audit — section
references like "report §3b.4" point there). No app code has been changed for
this work yet; everything below is to implement.

## 0. Context in 30 seconds

PocketLibrary is a sideloaded Android reading app (Tauri/Rust shell,
arm64-only, **no Google Play** — GitHub Releases + in-app updater only,
`docs/updates.md`, `scripts/release.sh`). It is offline-first ("offline" is a
hard owner requirement, ADR 0015). The release APK is 148.3 MB, of which
~75% is two ONNX model bundles (spine art, narration alignment) plus a
duplicated ONNX Runtime library. The plan, in phases: (1) remove waste
in-place, (2) move the two model bundles out of the APK into downloadable
**packs** — fetched once, cached in app-private storage, surviving app
upgrades — leaving a ~35 MB base APK. The user meets the downloads on a
dedicated first-install "downloading assets" page that can be backgrounded.

**Hard repo constraints** (`AGENTS.md`, `docs/build.md` §0): run
`./scripts/check.sh` before changing code (it is the one gate;
`./scripts/check.sh --help` lists stages). Builds are **release-only** —
never run release builds casually as a substitute for the gate, and
`./scripts/android-build.sh` is the supported APK path (long). There is no
emulator/`adb` device on the build host; on-device verification is the
physical-phone checklist in `docs/device-checklist.md`. Signing/updater keys
come from `scripts/android-env.sh` env, never commit them.

## 1. Headline numbers (measured, decimal MB; sample APK 0.3.0, 148,295,476 B)

| State | APK (download) | Fresh-install footprint¹ | After both features used |
|---|---|---|---|
| Today | 148.3 | 232.3 | 368.8 |
| After Phase 1 (dedupe ORT + strip libc++) | **132.6** | 208.7 | 345.2 |
| After Phase 2a (+ align pack out) | **71.7** | 147.7 (before align download) | — |
| After Phase 2b (+ spine pack out) | **35.3** | 111.3 (before any pack download) | 247.9 |

¹ APK + extracted native libs (today 84.0 MB raw; 76.0 after libc++ strip).
Model caches when installed: spine 41.23 MB, align 95.29 MB.

Pack wire sizes (from the exact files shipped today): **align 60.95 MB**
(the existing `.zst` frame + 3 tiny JSONs; installs to 95.29 MB); **spine
36.21 MB** (zstd-19: det 2.220 + rec 9.427 + migan 24.534 + keys.txt; installs
to 41.23 MB). Base APK floor is set by the Rust `.so` (18.12 MB compressed,
incl. embedded web UI) + ONNX Runtime in `jniLibs` (13.74 MB) + dex/res ~3 MB.
Full derivation: report §0–§1.

## 2. Decisions locked by the owner (do not relitigate)

1. **Packs must survive APK upgrades.** Already-downloaded packs are never
   re-downloaded or wiped by an upgrade. Guarantees (report §3b.4):
   - Store under Tauri `app_data_dir()` (private internal storage, same area
     as `library.db`) — **never** `app_cache_dir()` (Android purges cache).
   - Keyed by **bundle id** directory + `verified.json`; unchanged bundle id
     on upgrade ⇒ existing check passes, zero network.
   - Installs are atomic (verify in staging → write `verified.json` → rename;
     old dir replaced only on success); staging/`.part` names include the
     pack content hash so resume offsets only ever match identical bytes.
   - GC rules: **R1** never delete the running app's pinned bundle dir;
     **R2** delete a superseded bundle only *after* its replacement is
     verified+installed; **R3** keep `.part` for the active bundle+hash
     across upgrades/restarts, GC superseded-hash staging only under R2;
     **R4** GC scoped to pack roots only — the spine-art 200 MB LRU
     (`core/src/spine_cache.rs`, `spine/books/`) must never traverse
     `spine/models/` or `align/models/`; **R5** the only deletions in these
     trees stay inside the install itself.
   - Required fixes called out in the report: startup recovery sweep for
     `.<tag>.old-<pid>` backups (process death mid-rename); `SpineService`
     slot invalidation on pack install (it currently caches `Some(Err)`
     forever per process — `src-tauri/src/spine_service.rs` `models` slot,
     `status()`/`models_ready()`); split `ensure_ort_dylib()` out of spine
     extraction so align can initialise ORT independently.
   - Uninstall / Clear storage **does** wipe packs (accepted; assets page
     refetches). Clear *cache* does not touch them. Do not rely on Auto
     Backup to carry packs (manifest sets no backup rules; quotas exclude
     files this size).
2. **First-install assets page, backgroundable.** After install (and
   whenever a pinned pack is missing), first launch with a ready library
   shows a dedicated Assets screen: per-pack plain-language name + exact
   size, **Download** (per-pack / all) and **Continue without downloading**.
   Started downloads continue in a foreground service when the user leaves
   (pattern: existing `DownloadService`, report §3b.5) with a progress
   notification (Pause/Cancel actions). **Metered connections: tap-first** —
   nothing auto-starts/resumes on metered; the button shows the exact MB
   ("Download anyway · 61 MB"); default is unmetered/Wi-Fi only. Pause/
   resume: Range-resume from `.part` across network loss, process death,
   and upgrades. Completion/failure surface via notification + page/chips
   on return; failed packs keep their `.part` (except hash mismatch:
   delete, retry once, then retryable error).
   - Usable before packs arrive: library, shelf (Cloth typographic spines),
     reading, audiobook playback, acquisition, settings, dictionary
     (bundled). Spine queue waits and fires on arrival; Follow stays off
     with existing honest copy.
3. **ORT fallback drop approved** (2026-12-11, "ok drop it if it's low", on
   the audit's low-risk recommendation — report F1). The duplicate
   `assets/spine/libonnxruntime.so` (byte-identical spare copy of the ONNX
   Runtime engine; the real load path is the `jniLibs` slot copy) is removed
   in Phase 1. **Verify-before-removing (not a blocker):** check the owner's
   phone `PocketLibrary-logs/spine.log` for any "falling back to assets" /
   "extracting runtime from APK assets" lines before deleting the code. If
   firings appear, stop and escalate to the owner; otherwise proceed.
4. **Dictionary stays bundled** per `docs/adr/0015-offline-dictionary.md`
   (owner's hard offline requirement; pack explicitly deferred to this
   audit and not taken up). Do not pack the dictionary unless the owner
   revisits ADR 0015. (As of audit time the dictionary feature itself was
   landing in parallel — `core/src/dictionary.rs` et al.; respect that work.)

**Hosting rules (non-negotiable, from the Hugging Face incident):** packs are
hosted **by this project** on GitHub Releases — never a third-party upstream
URL (upstream republished the align model on 2026-11-30 and broke every
install's pinned hash). Names are **content-addressed and immutable**:
`<bundle-id>-<sha256[:16]>.zst`; URLs are derived in code from bundle id +
compiled-in hash. Never `--clobber` a pack asset; `release.sh` must refuse
to overwrite an existing content-addressed name. Hashes stay compiled into
the app (ADR 0005); a signed packs manifest is optional later, not needed.

## 3. Phased plan

### Phase 0 — spikes (no app code; ~0.5–1 day)

1. **GitHub Range check:** confirm HTTP Range resume works on a GitHub
   Release asset (e.g. `curl -r 0-1023 -L -o /dev/null -w '%{http_code}'`
   against a published asset; expect 206 after redirect). The generalized
   fetcher tolerates Range-ignoring servers by restarting (existing align
   code), so a negative result is a UX cost, not a blocker — record it.
2. **libc++ strip mechanism (needed by Phase 1 A2):** find who creates the
   `jniLibs/arm64-v8a/libc++_shared.so` symlink (NDK-unstripped file,
   9.24 MB raw; stripped copy measures 1.25 MB raw / 0.39 MB compressed vs
   2.30 MB shipped) and why AGP's `stripReleaseDebugSymbols` leaves it
   untouched (its intermediate is byte-identical to the unstripped file).
   Start in `src-tauri/gen/android/buildSrc/.../RustPlugin.kt` +
   `BuildTask.kt` (runs the Tauri CLI rust build) and the Tauri CLI's
   Gradle plugin; the durable fix must survive `./scripts/android-build.sh`,
   which re-applies patches (`scripts/android-patch.sh`) before building —
   i.e. it likely belongs in `scripts/android-patches/apply.py` /
   `src-tauri/gen/android/app/build.gradle.kts` (checked: `apply.py` is the
   patch source of truth for manifest/build edits; the overlay holds Kotlin
   sources). Pick the mechanism that strips *before* merge; verify in
   `app/build/intermediates/stripped_native_libs/...` and the final APK.
3. **Spine.log check (owner's phone):** `Download/PocketLibrary-logs/spine.log`
   — grep for `falling back to assets` / `extracting runtime from APK assets`.
   Clean (expected) ⇒ Phase 1 A1 proceeds. Any hit ⇒ stop, escalate (decision 3).

Record spike outcomes in `.scratch/app-size-audit/` notes (or the Phase 1
commit messages) so Phase 1 doesn't re-derive them.

### Phase 1 — shrink in place: APK 148.3 → 132.6 MB (−15.7 MB)

Governing docs: report F1/F2; `docs/build.md` §3; ADR 0009 (duplicate cost
acknowledged: "the app ships it twice, so the APK grows 14.9 MB").

**A1 — remove the duplicate ORT asset (−13.74 MB):**
- `scripts/stage-spine-android-assets.sh`: stop copying the verified ORT to
  the assets staging dir (the `cp "$ORT_STAGING" "$STAGING_DIR/libonnxruntime.so"`
  line). Keep the AAR extraction + SHA-256 verification + move into
  `jniLibs/arm64-v8a/` exactly as-is. Fix the header comment + echo block.
- `src-tauri/src/spine_assets.rs`: delete `ensure_ort_from_assets()` and
  `ORT_DIR_NAME`; in `android_ensure_models()` the absent-`nativeLibraryDir`
  case becomes a hard, user-safe error (no fallback extract). Update the
  module doc (lines ~10–16, ~74–80) and the `ORT_DYLIB` const comment. Keep
  the pin (size/SHA) — still used for the candidate filename/host paths.
- `scripts/android-build.sh`: drop `libonnxruntime.so` from the required
  `assets/spine/*` loop (the `lib/arm64-v8a/libonnxruntime.so` check and
  `extractNativeLibs=true` check stay).
- `scripts/release-check.sh`: the hash loop already reads ORT from `lib/`
  (special case) — confirm no assertion expects `assets/spine/libonnxruntime.so`;
  adjust comments/map if it does.
- `docs/build.md`: update §3 staging description and any "assets/spine/\*"
  check lists.

**A2 — ship stripped `libc++_shared.so` (−1.91 MB):** implement the Phase 0
finding (gradle/patch mechanism, not a manual file swap — the build recreates
the symlink). Verify: stripped intermediate == 1,253,080 bytes; APK entry
compresses to ~0.39 MB; device launches.

**Gates/tests:** `./scripts/check.sh` (fast gate; includes spine/align asset
unit tests — `spine_assets` host tests must still pass); then
`./scripts/android-build.sh` and assert on the APK: no
`assets/spine/libonnxruntime.so`, `lib/arm64-v8a/libonnxruntime.so` present
with SHA-256 `cdb41e8b…dcb1bb`, `extractNativeLibs=true`. Device pass
(`docs/device-checklist.md`): launch, generate a spine for a book, run an
alignment probe if a paired audiobook is available, grep fresh `spine.log`
for ORT errors.

**Failure modes to watch:** a device/install path where the `jniLibs` copy
genuinely is absent (should be impossible with `useLegacyPackaging = true`;
the new hard error must be intelligible in Settings diagnostics); stripped
libc++ incompatibility (standard practice; device launch catches it);
`release-check.sh` still expecting the asset.

### Phase 2a — pack infrastructure + align pack: APK → 71.7 MB

Governing docs: report §2 (align mechanisms), §3b items 1–6; ADR 0005
(downloadable-bundle intent), ADR 0009 + `.scratch/align/README.md`
(vendoring history — write a new ADR superseding the vendoring passages,
citing immutable self-hosting), ADR 0010/0012 (foreground-service precedents),
issue-01 acceptance criteria in `.scratch/spine-engine/issues/01-*.md`
(resume, corruption retry-once, storage guard ≥ ~2× bundle, one download at
a time, atomic install, existing install untouched). Same bundle id
(`align-wav2vec2-base960h-int8-en-v1`) and same pinned bytes — the pack
decompresses to exactly today's model; **do not change weights or pins in
this migration**.

Files/modules to touch (names indicative; follow repo patterns):
- **New shared pack module** (recommend `src-tauri/src/packs.rs`, or extend
  `asset_copy.rs`): generalize from `align_assets.rs` — Range-resume fetcher
  (`download_bundle`/`download_file` logic incl. `.part` retention, cancel +
  progress atomics, `storage_guard` via `statvfs`), content-hash staging
  dirs (`.<bundle>-<sha16>.download/`), the generalized `install_dir` +
  `verified.json` write (today duplicated in `align_assets.rs` and
  `spine_assets.rs` — unify in `asset_copy.rs`), GC R1–R5, startup
  `.old-<pid>` recovery sweep. One-download-at-a-time lock per pack root.
- `src-tauri/src/align_assets.rs`: replace the Hugging Face per-file raw
  download (`DEFAULT_BASE_URL`, `BundleFile.remote`) with the single
  project-hosted `.zst` pack (URL derived from bundle id + pinned packed
  SHA-256, base const → GitHub Releases); decompress through the existing
  zstd `Asset` path (packed pins already modelled). Keep resolve order:
  verified cache → pack download (the APK-asset step goes away with staging).
  Keep the "corrupted source is an error, never adopted" semantics and
  `ensure_bundle_with` test seams (adapt tests).
- `src-tauri/src/spine_assets.rs`: split out pub(crate) `ensure_ort_dylib()`
  (nativeLibraryDir lookup + set env only); call it from the align resolver
  too, so align no longer depends on `App.tsx` having called `spineStatus()`.
- `scripts/stage-align-android-assets.sh` call in
  `scripts/android-build.sh`: stop staging align assets; remove the align
  APK assertions (presence loop + `Stored` method check). Pack source of
  truth stays `.scratch/align/bundle/` (+ `MANIFEST.json`).
- `scripts/release.sh`: add the pack-publish step — upload
  `align-wav2vec2-base960h-int8-en-v1-<sha16>.zst` to the release, refuse
  overwrite of an existing content-addressed name, verify the public URL
  (reuse the `latest.json` verification pattern). Packs attach to the app
  release tag that introduces the pins (micro-decision, §4).
- **Foreground service (new):** Kotlin `PackPlugin.kt` + `PackService.kt`
  in `scripts/android-patches/overlay/src/main/java/app/pocketlibrary/`
  (model on `DownloadPlugin.kt`/`DownloadService.kt`: notification-permission
  request pattern, Pause/Cancel actions via JNI bridge), service registered
  in the manifest by `scripts/android-patches/apply.py` (patterns at its
  DownloadService/AlignService patches): `foregroundServiceType="dataSync"`,
  `stopWithTask="false"`. Rust supervisor `src-tauri/src/pack_service.rs`
  modeled on `src-tauri/src/download_service.rs` (service is a *view* of
  pack state; notification derived from state; outlives the activity).
  Register commands in `src-tauri/src/lib.rs` invoke handler.
- **Connectivity bridge (new):** Kotlin `ConnectivityManager.NetworkCallback`
  → Rust state (metered/unmetered, network lost/regained): drives
  auto-resume on unmetered and the "Waiting for Wi-Fi" paused state.
  `ACCESS_NETWORK_STATE` already declared; no ours-code usage exists today.
- **Assets page (web):** route gate in `src/App.tsx` (show when library
  ready and any pinned pack missing; dismissal is in-memory per launch —
  re-derive missing-ness from a status command, not persisted flags);
  new page component (follow existing settings/library component patterns);
  platform types in `src/platform/types.ts` + browser mock in
  `src/platform/mock/` (repo rule: mock mirrors the wire contract);
  entry points from Settings (`SpineStatusPanel`, align status) and the
  pairing-time AlignStatus "Download" affordance, all driving the same
  pack commands. Strings must disclose exact MB, esp. on metered override.

**Gates/tests:** `./scripts/check.sh` (adapted align/asset_copy/pack unit
tests; docs checks if release flow text changed); `./scripts/android-build.sh`
assert APK contains **no** `assets/align/*`. Device pass: fresh install →
assets page lists align 61 MB → start on Wi-Fi → Home/background (download
continues, notification progresses, Pause works) → complete → pair narration,
Follow works; metered radio/Wi-Fi-off → "Waiting for Wi-Fi" + sized override;
kill app mid-download → relaunch resumes %; airplane-mode failure → retry.
Also verify: **upgrade over an install that already has the pack → no assets
page, no network** (decision 1 acceptance).

**Failure modes:** GitHub Range unsupported (fetcher restarts from zero —
correct but slow; Phase 0 result tells you which world you're in); FGS start
restrictions (start only from the visible page tap — satisfies Android 12+
rules); notification permission denied (service still runs; page is the
progress surface); hash-mismatch loops (retry-once cap); storage guard
refusing late (check *before* `.part` grows; existing guard reserves
installed+headroom — for packs, part and installed bytes coexist at install
time, keep the ~2× rule from issue 01).

### Phase 2b — spine pack: APK → 35.3 MB

Governing docs: report §2 (spine mechanisms), ADR 0005 (update its delivery
note: downloader shipped, as the backgroundable assets page), issue-01
criteria above. Same bundle id `spine-v1`, same pinned bytes/packs layout
(flat installed dir: det/rec/keys/migan) — no weight changes.

Files/modules:
- `src-tauri/src/spine_assets.rs`: absent-cache path goes through the packs
  module (download → verify → decompress → atomic install) instead of APK
  asset extraction; expose a read-only `cache_ready()` for status. Host env
  path (`SPINE_MODELS_DIR`/`SPINE_MIGAN`) unchanged.
- `src-tauri/src/spine_service.rs`: `status()` becomes read-only (today it
  triggers `ensure_models` as a side effect — that split is the core change);
  models slot caches successes only and is invalidated on pack install;
  `models_ready()` re-checks the filesystem when the slot holds a
  missing-error; keep `BUNDLE_ID` in sync with `MODEL_DIR_NAME` (today two
  constants — consider one source). On pack completion: invalidate slot +
  `SpineQueue::kick()` (seam exists, `spine_queue.rs` `kick()`), and have
  `App.tsx` re-run `spineStatus()` instead of its current once-only ref when
  the assets page reports completion.
- `scripts/stage-spine-android-assets.sh`: stop staging the 4 model files to
  assets; **keep the ORT verification + `jniLibs` extraction untouched**.
  `scripts/android-build.sh`: drop `assets/spine/*` assertions (keep the
  `jniLibs` ORT check). `scripts/release-check.sh`: models cross-checked
  stage-script ↔ v8 `MANIFEST.json` still; APK-entry hash checks for models
  removed (ORT `lib/` check stays).
- `scripts/release.sh`: extend pack publishing with the spine pack
  (zstd-19 of the 4 staged files; build inputs remain the prototype paths
  named in the stage script).
- `docs/build.md` §3 spine paragraph + `docs/device-checklist.md` additions.

**Gates/tests:** as 2a, plus spine-specific unit tests adapted
(`spine_assets` cache/install tests; host-path tests unchanged). Device pass:
fresh install → Skip downloads → shelf paints Cloth, queue waits (persisted
across relaunch) → download spine only → queued spines generate **without
relaunch** (slot invalidation + kick proof); align still works with spine
pack absent (ORT decoupling proof); **upgrade survival**: install 2a build,
download both packs, install 2b build over it → no assets page, no
re-download, both features work.

**Failure modes:** stale `Some(Err)` slot (the #1 risk — test explicitly);
queue not kicked after background completion when the process was killed
(relaunch path must re-derive from filesystem — read-only status covers it);
pack/asset layout mismatch (installed file names/flat layout must match
`paths_in()`); bundle bump mid-migration (forbidden in this work — same ids).

## 4. Open questions still needing the owner

1. **Auto-start on unmetered Wi-Fi vs tap-first.** Recommendation implemented
   in the design above: tap-first (matches updater precedent; metered is
   tap-anyway with exact MB). Auto-start when unmetered would be a small
   change if the owner prefers it.
2. **Full bundled APK published alongside the small base** (hybrid, report
   §3c): preserves never-online/USB installs at ~double release QA. Undecided;
   affects `release.sh` scope. Default until decided: packs only.
3. **Pack hosting tag:** attach packs to the app release tag that introduces
   their pins (recommended) vs a dedicated stable packs tag. Content
   addressing makes either safe; must be immutable either way.
4. **Optional:** manual pack import (user copies a `.zst` pack into the SAF
   library folder; app verifies by hash and installs) for USB/multi-device
   reinstalls. Stretch goal, undecided, not required by any phase.
5. ORT-fallback removal is **decided** (decision 3); the only remnant is the
   verify-before-removing `spine.log` check and its escalate-if-firing rule.

## 5. Explicit non-goals and risks

**Non-goals**
- No dictionary pack (ADR 0015: bundled; revisit only on owner decision).
- No ONNX Runtime pack and no split-APK/Play delivery: ORT **must stay** in
  the base APK's `jniLibs` (Android rejects `dlopen` from app-private
  storage on modern versions; report §2). Sideload-only distribution stays.
- No third-party pack hosting (Hugging Face incident — self-hosted GitHub
  Release assets only, content-addressed, never clobbered).
- No bundle-id/pin changes, weight changes, or model re-exports during the
  migration — packs must reproduce today's exact pinned bytes.
- Rejected size ideas (measured, report §1): spine zstd-in-APK (−0.15 MB),
  `panic="abort"` (≤−1.35 MB, breaks deliberate `catch_unwind` guards),
  ABI splits (0 MB — already arm64-only), pdf.js trimming (~1.5 MB at the
  cost of CJK/unembedded-font PDFs), `opt-level="z"` (unmeasured; only via a
  separate measured spike if ever wanted).

**Risks**
- *Offline-first promise weakens:* a never-online sideload gets Cloth spines,
  no Follow until packs are fetched once (mitigation: hybrid full APK, §4.2;
  every other feature works offline; packs then work offline forever).
- *Stale in-memory state* hiding a freshly downloaded pack (mitigated by the
  slot-invalidation/read-only-status work in 2b — test it explicitly).
- *Foreground-service platform variance* (OEM battery killers; Android 15
  `dataSync` quota is hours-scale vs a minutes-scale download — non-issue,
  but the supervisor/re-arm pattern from `download_service.rs` should be
  copied rather than reinvented).
- *GitHub as a CDN:* Range/fair-use behaviour unverified until Phase 0;
  user base is small; content addressing means any future mirror move is a
  base-URL change, hashes still protect integrity.
- *Upgrade races:* install/rename/GC vs resolvers — single-flight locks +
  atomic rename + the `.old-*` recovery sweep (§2 decision 1) are the
  mitigations; do not simplify them away.

## 6. Reference map

- Full audit (numbers, findings F1–F8, mechanism inventory, pack design):
  `.scratch/app-size-audit/report.md` — start with §0, F1, §2, §3b, §4, §5.
- ADRs: `docs/adr/0005-on-device-spine-engine.md` (spine bundle + intended
  downloader), `0009-on-device-alignment.md` (align bundle-id keying,
  duplicate-ORT cost), `0010`/`0012` (download/alignment foreground-service
  precedents), `0015` (dictionary bundled), `0002` (SAF library folder —
  packs do **not** go there).
- Build/release: `docs/build.md` (release-only, staging, APK checks),
  `docs/updates.md` (GitHub release + updater trust model), `AGENTS.md`.
- History evidence: `.scratch/align/README.md` (vendoring + HF incident +
  zstd measurements), `.scratch/spine-engine/issues/01-model-bundle-and-loader.md`
  (downloader acceptance criteria).
- Key code: `src-tauri/src/spine_assets.rs`, `align_assets.rs`,
  `asset_copy.rs`, `spine_service.rs`, `download_service.rs`,
  `align_foreground/`, `scripts/stage-*.sh`, `scripts/android-*.sh`,
  `scripts/release.sh`, `scripts/release-check.sh`,
  `scripts/android-patches/apply.py` + `overlay/`.
