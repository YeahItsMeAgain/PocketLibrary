# PocketLibrary APK size audit

Date: 2026-12-11. Read-only investigation; no app code changed, no builds run.
Primary sample: `pocketlibrary-shelf-scenes-0.3.0-2026-12-11-d19bf01.apk`
(the `aca1a1d` sibling differs by 9 KB in the Rust `.so`; every conclusion is
the same for both). All sizes below are decimal MB unless marked MiB.
Compression figures were measured on this host from the staged files and from
a stripped copy of `libc++_shared.so` in `/tmp/opencode/sizeaudit/` — not from
release builds, per the build policy in `docs/build.md` §0.

> **Owner decisions recorded (second pass, 2026-12-11).** (1) **Packs must
> survive APK upgrades** — a hard constraint: already-downloaded
> content-addressed packs must not be re-downloaded or wiped by an app
> upgrade. §3(b) item 4 spells out the guarantees and the lifecycle points
> that would break them. (2) **First install gets a dedicated "downloading
> assets" page that can be backgrounded** — the user can leave it (continue
> into the app and/or let the download continue behind them) instead of
> being blocked. §3(b) item 5 is rewritten around this. (3) **Dictionary:
> no change** — bundled per ADR 0015's hard-offline decision; the pack
> option remains the noted deferred alternative unless the owner revisits
> it. (4) ORT-fallback removal (F1) **approved by the owner
> (2026-12-11: "ok drop it if it's low")** on the low-risk recommendation
> in F1. The `spine.log` no-firing check specified there is a
> verify-before-removing step, not a blocker to the decision — but if the
> check unexpectedly shows the fallback firing, removing it stops and
> escalates back to the owner instead of proceeding silently.

## 0. Verification of the numbers handed to this audit

The main session's figures are correct in substance but mix units. The file is
**148,295,476 bytes = 148.30 MB = 141.43 MiB**, with 227.3 MB (216.8 MiB)
uncompressed across 773 entries. The "142 MB / 216.8 MB" pair is the MiB
reading of the same bytes. Entry-level checks (compressed size in the APK):

| Entry | Compressed | Raw | Note |
|---|---|---|---|
| `assets/align/model.onnx.zst` | 60.95 MB (stored) | 60.95 MB | 58.1 MiB; decompresses to 95.29 MB |
| `lib/arm64-v8a/libpocketlibrary_scaffold_lib.so` | 18.12 MB | 38.45 MB (36.7 MiB) | Rust + embedded web UI |
| `lib/arm64-v8a/libonnxruntime.so` | 13.74 MB | 36.31 MB (34.6 MiB) | the real load path |
| `assets/spine/libonnxruntime.so` | 13.74 MB | 36.31 MB | **byte-identical duplicate** (same SHA-256 `cdb41e8b…`) |
| `assets/spine/migan_pipeline_v2.onnx` | 24.54 MB | 28.08 MB | |
| `assets/spine/rec.onnx` | 9.57 MB | 10.69 MB | |
| `lib/arm64-v8a/libc++_shared.so` | 2.30 MB | 9.24 MB | **unstripped** (see F2) |
| `classes.dex` | 1.55 MB | 3.11 MB | |
| `assets/spine/det.onnx` | 2.22 MB | 2.43 MB | |

Everything else in the APK is under 0.7 MB per entry.

### Category breakdown (compressed, = what the user downloads)

| Category | Entries | Compressed | Raw |
|---|---|---|---|
| `assets/align/` | 4 | 60.95 MB (41%) | 60.95 MB |
| `assets/spine/` models | 5 | 50.09 MB (34%) | 77.54 MB |
| `lib/arm64-v8a/` | 3 | 34.17 MB (23%) | 83.99 MB |
| `classes.dex` | 1 | 1.55 MB | 3.11 MB |
| `res/` + `resources.arsc` | 680 | ~1.4 MB | ~1.7 MB |
| META-INF, kotlin, misc | ~80 | ~0.7 MB | ~0.75 MB |
| **Total payload** | 773 | **148.19 MB** | **227.3 MB** |

Zip/signing overhead over the payload is 102 KB — irrelevant.

### On-device footprint is larger than the APK

Legacy packaging (`useLegacyPackaging = true`, `extractNativeLibs=true`)
extracts the native libs, and both model bundles are copied *out* of the APK
into app-private cache on first use. After a user has used both features once:

- APK on disk: 148.3 MB
- extracted native libs: 83.99 MB (Rust 38.45 + ORT 36.31 + libc++ 9.24)
- spine model cache: 41.23 MB (`<data>/spine/models/spine-v1/`)
- align model cache: 95.29 MB (`<data>/align/models/align-…-v1/`, decompressed)

**≈ 368.8 MB total**, for an app whose download is 148.3 MB. This
double-counting (bytes in the APK *and* extracted copies) is inherent to the
current design and is what downloadable packs mostly fix: a pack's bytes exist
once on the wire and once installed, never also inside the APK.

## 1. Findings: duplicated, dead, compressible

### F1 — `libonnxruntime.so` ships twice; the assets copy is a legacy fallback that modern Android cannot use (−13.74 MB)

Evidence:

- Both copies are byte-identical (SHA-256 `cdb41e8b…dcb1bb`, verified from the
  APK entries and the staged files).
- The `lib/arm64-v8a/` copy is the real one: `scripts/stage-spine-android-assets.sh`
  extracts it from the ONNX Runtime 1.32.0 AAR into `jniLibs`, and
  `src-tauri/src/spine_assets.rs` loads it from
  `ApplicationInfo.nativeLibraryDir` via `ORT_DYLIB_PATH`. The build forces
  this with `useLegacyPackaging = true` so Android extracts it at install.
- The `assets/spine/` copy exists only for `ensure_ort_from_assets()`, which
  runs only if the `nativeLibraryDir` file is absent, and extracts the `.so`
  into `<data>/spine/runtime/spine-ort-v2/` to `dlopen` it from there.
- The repo's own comments say this cannot work on modern Android:
  "Android 10+ W^X rules make app-private storage an unsupported place to
  dlopen a shared library" (stage script; `spine_assets.rs:10-16,333-335`).
  The fallback can therefore only ever have helped pre-Android-10 devices
  (minSdk is 24, but the fallback path extracts to a location the loader
  rejects on any current OS). ADR 0009 already records the cost with open
  eyes: "the app ships it twice, so the APK grows 14.9 MB" (the 1.32 runtime
  upgrade, 2026-12-02).

Verdict: **eliminable — approved by the owner 2026-12-11 ("ok drop it if
it's low")** on the low-risk recommendation below. The one specified
pre-drop check (owner's phone `PocketLibrary-logs/spine.log` showing no
fallback firing) is a verify-before-removing step, not a blocker to the
decision; if it unexpectedly shows firings, stop and escalate. The
`jniLibs` copy is guaranteed by the build's own assertions
(`scripts/android-build.sh` checks `extractNativeLibs=true` and the `lib/`
entry). Removing the assets copy requires: stop copying it in the stage
script, delete/retire `ensure_ort_from_assets`, drop the
`assets/spine/libonnxruntime.so` assertion from `android-build.sh`, and
update `scripts/release-check.sh`'s expected-hash map and `docs/build.md`.
If dropped, a missing `nativeLibraryDir` library becomes a clear, honest
error ("ONNX Runtime is not available in this install") instead of a
fallback attempt.

#### F1 in plain language: the spare copy of the ONNX Runtime engine

*What the duplicate file is.* PocketLibrary runs its AI models (spine art,
narration alignment) using a third-party engine library called ONNX Runtime
— a single file, `libonnxruntime.so`, 36 MB on disk, i.e. the program that
actually executes the `.onnx` model files. Android apps normally carry such
engine files in a special system-managed slot (`lib/arm64-v8a/`, the
"native library directory"), from where the phone's installer copies them
out when the app is installed. That's copy #1, in the slot — it's the one
actually used, every run, on every device. Copy #2 is the *same file again*,
byte for byte, packed in the app's ordinary asset storage
(`assets/spine/libonnxruntime.so`, 13.7 MB of the download). It is never
used in normal operation. It costs every downloader 13.7 MB, and Android
additionally installs a 36 MB extracted copy of copy #1 on the device.

*Why it was added.* The code history answers this precisely. Both copies
arrived together in the very first spine-engine commit (`556c27b`,
2026-11-27 00:15). At that moment the primary load path (the system slot)
was brand new and unproven on a real phone; the asset copy was a
belt-and-braces fallback written at the same time, with comments calling it
"legacy" from day one. Nine minutes later (`4e1ec96`, 00:24) the build was
fixed to force Android to extract the system-slot copy at install time
(`useLegacyPackaging = true`) — the change that makes the primary path
reliable. In other words: the spare was insurance written *while the real
path was being debugged*, and the main path was fixed the same night. It
was never a response to a reported failure. ADR 0009 later noticed the cost
of carrying both ("the app ships it twice, so the APK grows 14.9 MB" when
upgrading the runtime) and accepted it as a product decision at the time.

*Which devices/situations it would rescue.* Only one scenario: a phone
where the system-slot copy is missing or can't be found at runtime, on an
Android version old enough to still let an app load a library file out of
its own private storage. Android 10 (2019) closed that door for apps
targeting modern Android versions — the system's security rules (W^X)
reject loading executable code from writable app storage, and this app
targets Android 16 (API 36). So on any current phone the fallback extracts
the spare copy into storage and the loader then refuses it anyway: the
rescue cannot succeed. On a pre-Android-10 phone (Android 7–9, 2016–2019)
it plausibly could — `minSdk 24` technically allows those.

*What concretely breaks if it's dropped.* On a normal, correctly-built
install: nothing — copy #1 in the system slot is always there (the build
script asserts both its presence in the APK and `extractNativeLibs=true`,
and Android extracts it at install). The only breakage is in the
hypothetical case above: a pre-Android-10 device, or a future packaging
mistake that omits the library from the slot. In that case spine art (and
alignment, which shares the same engine) would report "models unavailable"
instead of silently recovering. Note the fallback as written would *also*
fail in the second case on a modern phone — so what you'd actually lose is
only the pre-Android-10 rescue.

*Evidence on whether anything still needs it.*

- **History:** born as bring-up insurance in the first spine commit;
  never tied to a bug report or a device incident in any commit, ADR, or
  issue. The spine engine's own issue ticket (`.scratch/spine-engine/
  issues/01`) designs the downloader future and never mentions the spare.
- **Repo logs/telemetry:** none. The fallback's firing is logged to the
  on-device `spine.log` ("ort: … falling back to assets" /
  "ort: extracting runtime from APK assets"), which is mirrored to the
  phone's Download folder (`PocketLibrary-logs/`) — but no such log exists
  in the repo, and no diagnostics export, commit, or doc records it ever
  firing. Absence of evidence in the repo, with a definitive check
  available on the owner's phone (Phase 0 below).
- **Version facts:** `minSdkVersion 24` (Android 7.0, 2016) is a floor the
  template set, not a statement that anyone runs Android 7–9. Such devices
  have received no security updates for years; their WebViews stopped
  updating in 2025-era Chrome lifecycles; a sideloaded GitHub-release app
  in 2026 will not realistically be installed on one. The app targets
  API 36, squarely in the regime where the fallback is inert.
- **Asymmetry:** the spare costs *every* user 13.7 MB of download (and
  contributes to a 36 MB installed copy of something already installed),
  to rescue a scenario that (a) the build assertions already rule out and
  (b) modern Android blocks anyway.

*Risk-rated recommendation:* **Low risk — drop it.** **Owner decision
(2026-12-11): approved** ("ok drop it if it's low"). The check below is a
verify-before-removing step, not a blocker to that decision: (1) open
`PocketLibrary-logs/spine.log` on the owner's phone and confirm no
"falling back to assets" / "extracting runtime from APK assets" lines in
the recorded history. If the check unexpectedly shows firings, stop and
escalate to the owner rather than removing it silently. (The owner's
approval also settles checkpoint (2) from the first pass: approval was
given on the "low" rating, whose basis includes that no pre-Android-10
device is a realistic target for this sideloaded app — the practical
floor is Android 10+, whatever `minSdk` says.)
Residual risk if the check is clean: **low** — the realistic failure mode is a
future packaging regression silently dropping the slot copy, which the
existing build assertions catch at build time long before a user sees it.
If the owner prefers belt-and-braces, the middle option is to keep the
fallback *code* but remove the asset copy anyway: the code then fails
honestly with a clear error instead of extracting an unloadable file —
same saving, slightly better diagnostics. What is *not* recommended is
keeping the 13.7 MB asset "just in case": on every Android version that
matters it cannot be executed.

### F2 — `libc++_shared.so` ships unstripped (−~1.9 MB compressed)

The `jniLibs` entry is a symlink to the NDK sysroot file. That file carries
~7.5 MB of `.debug_*` sections (`.debug_info` 2.80 MB, `.debug_loc` 2.21 MB,
`.debug_str` 1.05 MB, …). Measured on a copy: `llvm-strip --strip-all` takes
it from 9.24 MB raw to **1.25 MB raw**, and its zlib-9 size from 2.30 MB
(the shipped compressed size) to **0.39 MB**. AGP's own
`stripReleaseDebugSymbols` intermediate is byte-identical to the unstripped
file, so the strip step is not doing this for this library (likely because
the Tauri Rust build symlinks it into `jniLibs` — `RustPlugin.kt` only wires
the cargo build; the symlink is created by the Tauri CLI invocation inside
the Gradle build). Fix route needs a small spike (replace the symlink with a
stripped copy before merge, or a Gradle task tweak in the patch overlay),
then verify the merged/stripped intermediates and a device launch. Stripped
`libc++_shared.so` is what normal apps ship; risk is low.

### F3 — The Rust `.so` is already stripped and profile-maxed; remaining ideas are unmeasured or rejected

- `file` reports the 38.45 MB `libpocketlibrary_scaffold_lib.so` as
  **stripped**; `llvm-nm` finds 0 symbols (41 dynamic symbols remain, as
  required). `src-tauri/Cargo.toml` already sets `lto = true` (fat),
  `codegen-units = 1`, `opt-level = 3`, `strip = true`. There is no easy
  strip win here — the "symbol stripping for the 36.7 MB .so" hypothesis is
  already spent.
- Section anatomy (raw): `.text` 22.39 MB · `.rodata` 7.67 MB (contains the
  embedded web UI, see F6) · `.eh_frame` 2.33 MB · `.rela.dyn` 2.11 MB ·
  `.data.rel.ro` 1.70 MB · `.gcc_except_table` 1.24 MB · `.eh_frame_hdr`
  0.33 MB.
- `panic = "abort"` would remove the unwind tables. Compressing those three
  sections standalone gives an upper bound of **≈1.35 MB** of the APK's
  18.12 MB compressed size for the `.so`. It is deliberately not done:
  `Cargo.toml` keeps `panic = "unwind"` so `catch_unwind` can turn a missing
  NDK context into a normal error (`asset_copy::android_context`,
  `spine_assets::ensure_models`). Taking this saving means redesigning those
  guards. **Rejected unless that redesign happens anyway.**
- `opt-level = "z"`/`"s"` is unmeasured (this audit ran no release builds,
  per constraints). It trades runtime speed on a CPU-bound reader app for an
  unknown size win. Only worth a spike if the base APK is still too big after
  packs; the fast-build script already shows the profile knobs exist.
- Dependency feature-pruning (symphonia/image/hayro/librqbit/wreq surface)
  is likewise unmeasured; no per-crate size attribution was attempted because
  it needs a bloat-style analysis build. Flagged as a possible Phase 0 spike,
  not a number.

### F4 — Packing the spine `.onnx` files with zstd inside the APK saves 0.15 MB. Rejected (already measured twice)

Measured here from the staged files: zstd-19 totals 36.18 MB
(det 2.220 + rec 9.427 + migan 24.534 MB) against the APK's own deflate
total of 36.35 MB — a 0.17 MB difference. This matches the repo's own
measurement (".scratch/align/README.md": "save only 134 KB in total, which
does not justify a second path"; `docs/build.md` §3). The spine models are
already effectively optimally compressed *for APK purposes*. (For a
downloadable pack the same zstd files are still the right wire format — see
§3 — because the pack is not deflated again.)

### F5 — The align model is already in its best in-APK form

The 60.95 MB `.zst` frame is stored uncompressed (`noCompress "zst"`);
deflating the raw 95.29 MB model would give 62.51 MB in the APK
(`.scratch/align/README.md` table). The frame saves only 1.56 MB inside the
APK but 34 MB on the wire/repository. No further in-place win.

### F6 — Web assets: no duplication inside the APK; ~3 MB of the Rust `.so` is web UI

- `public/` (3.37 MB of pdf.js support files) is copied to `dist/` by Vite,
  and Tauri embeds `dist/` **once** into the Rust binary (`frontendDist` in
  `tauri.conf.json`). There are no `.html`/`.js`/font entries in the APK at
  all. The public→dist duplication is a build-tree artifact, not APK weight.
- `dist/` measures 7.21 MB raw / 3.04 MB zlib-9 summed per-file, i.e. roughly
  3 MB of the Rust `.so`'s 18.12 MB compressed size is frontend. Breakdown:
  pdf.js payload 3.35 MB raw / 2.03 MB compressed (cmaps 169 files ≈ 0.98 MB
  compressed; standard fonts 0.54 MB; wasm 0.51 MB), app JS/CSS/fonts
  ≈ 1.0 MB compressed. The single largest web file, `pdf.worker-*.mjs`
  (2.25 MB raw), is already code-split and loads only when a PDF is opened —
  but it is still inside the APK.
- Trimming pdf.js cmaps/fonts would save at most ~1.5 MB compressed and
  breaks CJK PDFs / unembedded-font PDFs. Not recommended as a size move.
- Reader fonts are trivial (3 × ~20–24 KB woff2). The spine fallback
  renderer's DejaVu Serif TTFs (721 KB raw, `include_bytes!` in
  `spine/src/fallback.rs`) ride inside the Rust `.so`; subsetting them is a
  possible few-hundred-KB raw saving, not worth a ticket on its own.

### F7 — ABI splits save nothing: the APK is already arm64-only

`scripts/android-build.sh` builds `--target aarch64` only;
`aapt2 dump badging` reports `native-code: 'arm64-v8a'`. There is one ABI in
the APK, so `--split-per-abi` would produce the same single arm64 file.
(Conversely: an arm64-only APK is itself a distribution constraint — no
x86 emulator or 32-bit installs — but that is pre-existing and out of scope.)

### F8 — Small fry, checked and dismissed

- `resources.arsc` 0.69 MB stored + 680 `res/` entries ≈ 1.4 MB compressed
  total; locale-shrinking could recover a few hundred KB at most.
- `classes.dex` 1.55 MB compressed with R8 optimization already on.
- Signing/zip overhead: 102 KB.
- `assets/tauri.conf.json` + baseline profiles: ~4 KB.

## 2. Existing mechanisms a pack system can reuse

### Model bundles today (spine)

- Location: APK `assets/spine/` → extracted once into
  `<app_data>/spine/models/spine-v1/` (`MODEL_DIR_NAME`), verified file-by-file
  against **SHA-256 pins compiled into Rust** (`spine_assets.rs` `SPINE_MODELS`,
  mirrored in the stage script and `v8-models/MANIFEST.json`; three copies
  cross-checked by `scripts/release-check.sh`).
- Cache validation: `verified.json` (schema 1, exact document match) + file
  sizes on the fast path; hashes are checked during extraction only
  (`cache_valid`). A version bump is a new directory name (`spine-v2`) — but
  note: nothing deletes the old directory, so a bump orphans the previous
  41 MB forever (see Risks).
- **No download path exists.** Host builds read `SPINE_MODELS_DIR`/`SPINE_MIGAN`
  env vars. ADR 0005 already designed the missing piece: *"The intended
  production delivery downloads it automatically on first run, resumable,
  SHA-256 verified against hashes compiled into the app, installed atomically
  and cached; the download is always visible and cancellable."* It was
  deferred ("the downloader ships in a later ticket").
- UX seams already exist for the missing state: `SpineStatus.models` is
  `"ready" | "bundled" | "missing" | "error"` (Android success is literally
  called `"bundled"`), the shelf paints typographic Cloth spines without the
  bundle, and the spine queue **waits** when models aren't ready instead of
  dropping jobs (`spine_queue.rs:530`). One wrinkle: `spine_service::status()`
  currently *triggers extraction* as a side effect — that must be split into
  a read-only status check vs an explicit ensure/download step.

### Model bundles today (align)

- Location: APK `assets/align/model.onnx.zst` → decompressed into
  `<app_data>/align/models/align-wav2vec2-base960h-int8-en-v1/` with the same
  `verified.json` pattern; bundle id is load-bearing (alignment artifacts are
  keyed by it, ADR 0009).
- Resolution order (`ensure_bundle_with`): verified cache → APK asset →
  **network download**. The download path is fully built: per-file HTTP Range
  resume into `.part` files kept across cancels, progress atomic, cancel flag,
  storage guard (bundle bytes + 64 MB headroom via `statvfs`), 600 s timeout,
  per-file SHA-256 verification against compiled-in pins, atomic
  staging-directory rename (`install_dir`). UI for "downloading / missing /
  error" already exists (`AlignStatus`, `AlignActivityChip`, `follow.ts`
  strings).
- Two caveats: (1) it downloads the **raw 95.29 MB** model file-by-file from
  Hugging Face — an artifact of its origins, not a design choice for packs;
  (2) it is now only a fallback for builds lacking the asset, because on
  2026-11-30 upstream republished the model and the pinned hash stopped
  matching on every device — the incident that got the bundle vendored into
  the APK (`.scratch/align/README.md`). **Any pack system must host its own
  immutable copies; a third-party upstream URL is a proven breakage mode.**

### Updater (app-update channel)

- `latest.json` on GitHub Releases (`releases/latest/download/latest.json`),
  fetched from a compiled-in endpoint + compiled-in minisign public key
  (`tauri.conf.json`). `core/src/updates.rs` validates the manifest and
  streams size + SHA-256 + minisign verification (`verify_apk`); the
  signature's trusted comment must name the manifest version.
- The shell downloader (`src-tauri/src/updates/mod.rs`) is explicit-tap only,
  writes `cacheDir/updates/download.part`, emits progress events — **but has
  no resume**: it deletes `.part` at start and after any failure. The align
  downloader is the better template for packs.
- Hosting is one script: `scripts/release.sh` builds, names the asset
  `PocketLibrary-<version>.apk`, signs `latest.json`, tags `v<version>`,
  creates the GitHub release and verifies the public URLs. `--reupload`
  exists and *clobbers* same-tag assets — packs must be treated as immutable
  (content-addressed names, below), never clobbered.

### Storage and permissions

- Packs belong in **app-private data** (`<app_data>/spine/models/…`,
  `<app_data>/align/models/…`), exactly where extracted bundles already live.
  The SAF library folder holds the user's books (`docs/adr/0002`); models
  never go there. App-data caches survive APK updates (same guarantee the
  updater's device checklist relies on for the DB/SAF grant), so packs are
  fetched once per bundle id, not once per app release — **provided the
  bundle id doesn't change**.
- `INTERNET` permission is already declared. No new permission is needed to
  download packs.
- Hard constraint: `libonnxruntime.so` **cannot** be a downloadable pack
  extracted to app-private storage — the repo treats `dlopen` from there as
  unsupported on Android 10+ (`spine_assets.rs`, stage script, `docs/build.md`
  §2). ORT must stay in the base APK's `jniLibs` (13.74 MB compressed) as
  long as spine/align run on-device. A split-APK-via-PackageInstaller route
  exists in theory but is a different installer architecture and is not
  recommended here.

### The future dictionary pack

No dictionary feature exists in the tree yet (only incidental uses of the
word in `core`), but an untracked ADR draft appeared in this worktree during
the audit: `docs/adr/0015-offline-dictionary.md`. It records the owner making
"offline" a hard requirement, decides to **bundle** a trimmed WordNet +
Simple English Wiktionary SQLite (≤ ~18 MB added to the APK, staged like the
align bundle, with an online fallback whose hits cache into the writable app
copy), and explicitly defers the pack alternative: *"Downloadable dictionary
pack instead of bundling: deferred… the separate app-size audit may revisit
pack delivery for the dictionary together with the spine/align models."*
This report is that revisit. The dictionary fits the same pack shape
(bundle id, compiled-in SHA-256, `verified.json`, app-private cache dir) —
but packing it would need to override ADR 0015's hard-offline decision, so
Phase 3 below is framed as a decision to revisit, not a recommendation to
just pack it. Note also that ADR 0015's design already includes a writable
app-private copy for cached online hits: packs would sit naturally beside
that.

## 3. Options ranked

### (a) Shrink in place — no behaviour change

| # | Change | APK saving | Cost/risk |
|---|---|---|---|
| A1 | Remove duplicate `assets/spine/libonnxruntime.so` (F1) — **approved by owner 2026-12-11** ("ok drop it if it's low"; analysis in F1) | **−13.74 MB** | Small. Touches stage script, one fallback fn, two build assertions, docs. Verify-before-removing: Phase 0 `spine.log` no-firing check (not a blocker; escalate if it shows firings). Device-check that `nativeLibraryDir` copy loads (it must; build already asserts it). |
| A2 | Ship stripped `libc++_shared.so` (F2) | **−1.91 MB** | Small-medium. Needs a spike to find where the symlink is created and how to strip pre-merge; then device launch check. |
| A3 | zstd-pack spine `.onnx` in APK | −0.15 MB | **Rejected** — measured not worth a second code path (F4). |
| A4 | `panic = "abort"` | ≤ −1.35 MB | **Rejected** — breaks deliberate `catch_unwind` guards (F3). |
| A5 | `opt-level = "z"`, dep pruning, pdf.js trim, resource shrink | unmeasured / ≤ ~2 MB combined | Only as a measured spike if wanted; each trades capability or speed. |

Phase (a) total (A1+A2): **148.30 → 132.65 MB (−15.65 MB)**. The app remains
fully self-contained offline. This is worth doing regardless of the pack
decision — A1/A2 savings apply to any future base APK too.

### (b) Small base APK + downloadable packs

Packs (wire size measured from the exact files the app ships today):

| Pack | Bundle id | Wire (download) | Installed | Peak during install |
|---|---|---|---|---|
| Align | `align-wav2vec2-base960h-int8-en-v1` | **60.95 MB** (the existing `.zst` + 3 tiny JSONs) | 95.29 MB | part 61 MB + staged 95 MB coexist ⇒ guard must allow ~156 MB + workspace (existing guard logic already computes this) |
| Spine | `spine-v1` | **36.21 MB** (zstd-19: det 2.220 + rec 9.427 + migan 24.534 + keys) | 41.23 MB | part 36 MB + staged 41 MB ⇒ ~77 MB |
| Dictionary (future) | TBD | 12–18 MB (gzipped, per brief) | TBD (SQLite) | similar pattern |
| ONNX Runtime | — | **not viable** as app-private pack (dlopen constraint, §2) | stays in base | — |

Resulting base APK: after (a) + both packs, **≈35.3 MB**
(Rust `.so` 18.12 with embedded web UI + ORT jniLibs 13.74 + stripped libc++
0.39 + dex/res/misc ~3.0). Keeping one pack bundled is also possible:
align-out-only → 71.7 MB; spine-out-only → 96.3 MB.

#### Pack design (sketch, reusing what exists)

1. **Hosting / naming.** Attach packs to GitHub Releases under
   **content-addressed, immutable** names, e.g.
   `spine-v1-<first16 of sha256>.zst` / `align-…-v1-<sha16>.zst` on a stable
   tag or on the app-release tag. Content addressing means an old app
   version's URL keeps working forever (release assets persist by tag URL
   even after newer releases), a re-upload can never silently change bytes,
   and the URL can be *derived* in code from bundle id + pinned hash — no
   manifest trust required. `release.sh` gains a step that uploads the pack
   files for every bundle id whose pins changed, and fails if a
   content-addressed asset name already exists with different bytes.
   (Verify at implementation time: GitHub's per-file size limit is not a
   constraint at these sizes; resumability needs HTTP Range support from the
   release CDN — a Phase 0 spike item, see §4.)
2. **Integrity.** Hashes remain **compiled into the app** (the ADR 0005
   sentence, the align/spine precedent, and the HF-incident lesson). The
   downloader verifies size + SHA-256 of the downloaded pack, then verifies
   each installed file again after decompression, exactly as
   `asset_copy::install_assets` does for APK assets. HTTPS + GitHub is the
   transport; the compiled-in pin is the trust anchor. A signed packs
   manifest (reusing the updater minisign key and `core::updates` verify
   helpers) is *optional* flexibility for pointing at a replacement URL —
   only add it if a real need appears; it is not needed for correctness.
3. **Download.** Generalize the align downloader (Range resume, `.part`
   kept on cancel, progress + cancel atomics, storage guard, timeout) into a
   shared pack fetcher; the updater's no-resume downloader is the wrong
   template. Spine needs the snippet align already has; align needs its
   source changed from HF-per-file-raw (95.29 MB) to the project-hosted
   `.zst` pack (60.95 MB, −34 MB on the wire vs today's fallback). The
   fetcher must also satisfy the spine issue-01 acceptance criteria already
   written in `.scratch/spine-engine/issues/01-model-bundle-and-loader.md`:
   cancel keeps partial bytes and resumes from them; a corrupted/wrong-sized
   file fails verification, is deleted, retried once, then surfaces a
   retryable error; starting refuses below ~2× bundle free space and leaves
   any existing install untouched; only one pack download runs at a time.
   Who *drives* the fetcher (foreground service, pause/resume, metered
   policy) is item 5 below.
4. **Install / invalidation — and the hard constraint that packs survive
   APK upgrades.** Owner decision: an already-downloaded pack must never be
   re-downloaded or wiped because the APK was upgraded. The design
   guarantees this at four levels:

   - **Storage location.** Packs install under Tauri's `app_data_dir()` —
     on Android that resolves through `Context.getDataDir()` into the app's
     **private internal storage**, the same area that already holds
     `library.db` and today's extracted bundles
     (`<data>/spine/models/spine-v1/`, `<data>/align/models/align-…-v1/`).
     It is deliberately *not* `app_cache_dir()` (where the updater puts its
     APKs): Android may purge cache directories at any time under storage
     pressure, and Settings → Clear cache deletes them — neither touches
     private internal files. A PackageInstaller in-place upgrade replaces
     the APK and native libraries and leaves private files untouched (the
     same guarantee the updater's device checklist already relies on for
     the database and SAF grant). Uninstall / Clear storage *does* wipe
     them — unavoidable and acceptable: the assets page simply shows the
     packs as missing again and refetches by content-addressed URL.
     Auto Backup is not relied on (the manifest sets no
     `allowBackup`/extraction rules, and backup quotas/exclusions are not
     a place for 36–95 MB model files); packs are treated as safely
     re-downloadable cache, which content addressing makes harmless.
   - **Keying.** Installed packs live in a directory named by
     **bundle id** and carry `verified.json` pinning the exact file list,
     sizes and SHA-256s. An upgrade that doesn't change the model doesn't
     change the bundle id or the pins, so on first launch after upgrade
     the existing `cache_valid` check (verified.json exact match + sizes)
     passes and **zero network traffic occurs** — the pack is reused as-is.
     A pin change without a bundle-id bump is forbidden by design (and by
     the existing three-way pin cross-check in `release-check.sh`): it
     must ship as a new bundle id, which is also what invalidates spine
     art / alignment artifacts honestly (both already keyed by bundle id).
   - **Atomic install, upgrade-proof staging.** Downloads land in a
     staging directory whose name includes the pack's content hash
     (`.<bundle-id>-<sha16>.download/`), so a resume offset is only ever
     trusted against identical bytes, and an upgrade mid-download simply
     resumes the same `.part` afterwards. Install reuses the existing
     verify-then-rename pattern: `verified.json` is written inside staging
     *before* the rename, and `install_dir` moves the old directory aside
     only to swap in the fully-verified new one, deleting the backup only
     after the swap succeeds. No half-installed bundle is ever loadable.
     One gap to close in the pack rewrite: if the process dies *between*
     the two renames, the old bundle sits in `.<tag>.old-<pid>/` and
     today's code would report "missing" despite a good backup existing.
     Add a startup recovery sweep: if the bundle dir is missing/invalid
     but a `.old-*` sibling validates, rename it back before declaring
     the pack missing. (Tiny window today; with background downloads and
     upgrades racing installs, worth closing.)
   - **GC rules that cannot delete the active pack.** (R1) The directory
     for the *currently compiled* bundle id is never GC'd on upgrade,
     full stop — GC only ever removes directories whose bundle id ≠ the
     running app's pinned id. (R2) A superseded bundle (`spine-v1` after
     shipping `spine-v2`) is deleted only *after* its replacement is
     verified and installed; if the new download fails, the old pack
     stays put (today's code orphans it forever — 41–95 MB leak per bump;
     the fix deletes it at the safe moment, not before). (R3) `.part`
     files for the active bundle+hash are retained across upgrades and
     restarts indefinitely (that's the resume); `.part`/staging of
     superseded hashes are GC'd under the same after-success rule.
     (R4) GC is scoped to the pack roots and their staging siblings only —
     in particular the spine-art 200 MB LRU (`core/src/spine_cache.rs`,
     scoped to `spine/books/`) must never traverse `spine/models/` or
     `align/models/`. (R5) Wipe paths stay as they are: the only
     `remove_dir_all` sites touching these trees are staging/backup
     cleanup inside the install itself.

   **Current lifecycle points that would break survival today** (all must
   be handled in the pack rewrite; none exist in the bundled design
   because nothing arrives after launch):
   - *Stale in-memory status.* `SpineService` caches its model resolution
     in a `Mutex<Option<Result<…>>>` slot on first use — including
     `Some(Err)` — and `status()`/`models_ready()` never re-check the
     filesystem for the life of the process. `App.tsx` likewise calls
     `spineStatus()` exactly once (`spineStatusStarted` ref). So a pack
     that finishes downloading mid-session would still report "missing"
     and the spine queue would keep waiting until relaunch, unless pack
     install invalidates the slot and re-kicks the queue (a `kick()`
     seam already exists) and the web layer re-queries status. Fix:
     status becomes a read-only cache check; the slot caches only
     successes; install clears it.
   - *ORT setup is coupled to spine extraction.* `ORT_DYLIB_PATH` is set
     only as a side effect of `spine_assets::ensure_models`, after model
     extraction succeeds; align works today only because `App.tsx`
     happens to call `spineStatus()` at library-ready. In a pack world
     where the spine pack may be absent while align is present, that
     coupling breaks alignment. Fix: split out `ensure_ort_dylib()`
     (nativeLibraryDir lookup only) and call it independently from both
     resolvers — also the natural place for F1's hard error if the
     slot copy is ever missing.
   - *Downgrades* cannot occur through the updater (monotonic
     `versionCode`), and an adb-forced downgrade simply ignores the newer
     pack's directory (different bundle-dir name) — harmless. ORT version
     is app-coupled: an upgrade that changes ONNX Runtime major version
     must bump bundle ids if model loading is affected; encode that in
     the release checklist.

5. **First-install "downloading assets" page — dedicated but
   backgroundable (owner decision).** This replaces the earlier sketch
   ("automatic download on first run" per ADR 0005; align downloads at
   pairing time):

   - **Page flow.** On fresh install (or whenever a pinned pack is
     missing: after Clear storage, or after a bundle bump), the first
     launch with a ready library routes to a dedicated Assets screen
     instead of a blocking splash. It lists each missing pack in plain
     terms with its exact size — "Spine art models · 36 MB",
     "Narration alignment model · 61 MB" (97 MB total) — and per-pack
     state: *Not downloaded / Downloading… 42% (15 of 36 MB) / Waiting
     for Wi-Fi / Installed / Failed — reason*. Actions: **Download**
     (per pack and Download all), and **Continue without downloading**
     (Skip). Skipping is a first-class path: the same screen is
     reachable later from Settings (the existing SpineStatusPanel and
     align status rows gain "model not downloaded — Download" entries).
     The page is shown only while something is missing; after an APK
     upgrade with packs intact it never appears (item 4).
   - **Backgrounding mechanics.** Leaving the page (Continue, or pressing
     Home / swiping to Recents) does not stop a started download. The
     mechanism already exists in this app, twice: `DownloadService`
     (`dataSync` foreground service with notification, wake lock,
     `stopWithTask=false`, notification Pause/Cancel buttons back through
     a Kotlin↔Rust bridge, and a supervisor thread that derives the
     notification from queue state) and `AlignService` (`specialUse`).
     Packs follow the DownloadService pattern: a small dedicated
     foreground service whose notification is a *view* of pack state —
     "Downloading spine models · 42%" with Pause/Cancel actions — while
     the Rust side owns the state machine and the `.part` file. The
     service outlives the WebView; returning to the app re-derives page
     state from commands/filesystem, so nothing depends on the page
     staying alive. Notification permission is requested contextually at
     first download start (the `DownloadPlugin.kt`/`AlignPlugin.kt`
     pattern); the `FOREGROUND_SERVICE_DATA_SYNC` + `POST_NOTIFICATIONS`
     permissions are already declared. (Android 15's daily `dataSync`
     quota is hours-scale; a 97 MB download is minutes — non-issue.)
   - **Pause/resume and network changes.** Progress is derived from the
     `.part` size + a small persisted pack state, so pause, network loss,
     process death, and even an APK upgrade mid-download all resume by
     HTTP Range from the same bytes. There is **no** connectivity
     awareness in the app today (no metered/network-type checks anywhere;
     `ACCESS_NETWORK_STATE` is declared but unused by our code), so this
     is new Kotlin glue: a `ConnectivityManager` callback bridge that
     (a) auto-resumes when a usable network returns, with modest backoff
     rather than a busy retry loop, and (b) implements the metered
     policy below.
   - **Metered connections (the 61 MB align pack especially).** On a
     metered connection nothing auto-starts or auto-resumes. The page
     and the notification say so plainly — "Waiting for Wi-Fi · 61 MB —
     tap Download anyway" — with the exact size on the override button.
     Default is Wi-Fi/unmetered-only for both packs (36 MB spine
     included, for consistency); the user's "download anyway" choice
     applies to that attempt. No silent mobile-data spend, matching the
     updater's explicit-tap precedent.
   - **Usable before packs arrive.** Everything except the two model
     features: library, shelf (spines paint as typographic Cloth —
     ADR 0005's designed fallback), reading (EPUB/PDF), audiobook
     playback, acquisition/downloads, Settings, dictionary (bundled,
     ADR 0015 unchanged). Spine jobs queue and *wait* (existing
     `mark_waiting` behaviour; they fire automatically when the pack
     lands and the slot is invalidated per item 4). Follow stays off
     with the existing honest copy ("the alignment model is not
     installed"); if a user who skipped the assets page then pairs
     narration, the align status surface offers the same pack download
     on demand — the page and the pairing-time trigger share one
     fetcher/service.
   - **Completion/failure when the user returns.** Completion: the FGS
     notification becomes "Spine models ready" (tap → app → assets page
     shows Installed; shelf spines start appearing via the queue kick;
     Follow chip clears its missing state) — and if the user is in-app,
     the page/chips update live from the same state. Failure: a
     "download failed — tap to retry" notification; the page shows the
     reason (network / storage / verification). Hash-mismatch handling
     follows issue 01: delete the bad `.part`, retry once automatically,
     then surface a retryable error. Nothing failed is ever half-usable:
     until `verified.json` + rename, the pack reports *missing*, never
     *ready-but-broken*.
   - **Revisions to the earlier sketch (and costs).** ADR 0005's
     "automatic download on first run" becomes "dedicated page, explicit
     Download (or Skip), backgroundable" — auto-starting on unmetered
     wifi without a tap remains possible but is *not* the recommended
     default under the updater's tap-first precedent. Align's
     pairing-time download is demoted to a fallback trigger; the assets
     page is the primary path. Engineering cost rises accordingly (§4):
     the page (new route + platform commands/state + mock), the pack
     foreground service (new Kotlin service on the DownloadService seam),
     the connectivity bridge, and the slot-invalidation/ORT-decoupling
     fixes from item 4. APK-size numbers are unchanged.
6. **Failure modes.** Offline fresh install (features degrade as above, app
   still fully usable for reading/library); download interrupted (resume
   from `.part`, or restart if server ignores Range — align code already
   handles both); pack host/GitHub outage (features unavailable, nothing
   breaks; retry later); corrupted pack (hash mismatch → delete `.part`,
   error state, never adopted — existing semantics); low storage (guard
   refuses with an honest message before downloading); app update with
   unchanged bundle id (packs survive in app data — no re-download); bundle
   bump (new pack fetched, old cache GC'd); user sideloads APK from a file
   manager/USB with no network ever (the offline-first promise weakens —
   see hybrid option below).

### (c) Hybrid

Phase (a) now; then packs; **and** publish the full bundled APK alongside
the small one on each GitHub release for manual/sideload installs (the
updater keeps pointing at the small base + packs). Cost: release.sh builds
and QA's two variants (roughly double build time; the assets are already
staged by the same scripts, so the deltas are build-script flags and
assertions), and users face a choice on the release page. Benefit: the
USB/self-hosted offline install story survives intact. This is a product
call, not an engineering recommendation — see Q1.

## 4. Recommendation: phased plan

| Phase | Content | APK after | Saving vs today | Eng. cost |
|---|---|---|---|---|
| 0 | Spikes: (i) confirm HTTP Range resume works on GitHub release assets with `wreq`; (ii) find where the `libc++_shared.so` symlink is created and the cleanest pre-merge strip; (iii) check the owner's phone `PocketLibrary-logs/spine.log` for any evidence the assets-ORT fallback ever fires (verify-before-removing for the owner-approved A1; stop + escalate only if it shows firings) | 148.3 MB | 0 | ~0.5–1 day total |
| 1 | A1 dedupe ORT assets copy (**approved by owner 2026-12-11**, "ok drop it if it's low" — F1 plain-language analysis; run the `spine.log` check before removing, escalate only if it shows firings); A2 stripped libc++ | **132.6 MB** | **−15.7 MB** | Small (~1–2 days incl. device pass + docs/gate updates) |
| 2a | Pack infrastructure + align pack first: generalized fetcher (Range resume, content-addressed staging, issue-01 criteria), project-hosted `.zst` pack (URL derived from pins), stop staging align assets, **assets page + pack foreground service + connectivity/metered bridge** built generically here (align is the first pack plugged in), survival/GC rules (§3b.4), new ADR superseding the vendoring decision (citing the HF incident and immutable hosting) | **71.7 MB** | −76.6 MB cumulative | Medium-large (~3–5 days; align downloader/status UI/tests mostly exist, but the FGS + page + connectivity glue is new) |
| 2b | Spine pack on the same infrastructure: spine fetcher wiring, read-only status split, slot invalidation on install, ORT-setup decoupling, queue-kick on arrival (vertical slice: platform types, mock, commands, UI), stale-bundle GC | **35.3 MB** | −113.0 MB cumulative | Medium-large (~4–7 days incl. device pass; the page/FGS/connectivity costs moved into 2a) |
| 3 | **Decision point:** dictionary as pack on the same infrastructure (vs bundled per ADR 0015's hard-offline decision) | stays 35.3 MB (vs 47–53 MB if bundled) | avoids +12–18 MB | Small increment once 2a/2b land — but it overrides the owner's recorded hard-offline requirement, so only with an explicit decision (see Q1) |
| opt | Full bundled APK published alongside (hybrid (c)) | small stays 35.3 MB | preserves offline sideload | Medium (release pipeline ×2 variants) |

On-device totals at Phase 2 (both packs eventually downloaded): **247.9 MB**
vs 368.8 MB today; fresh-install footprint before any pack download:
**111.3 MB** vs 232.3 MB today.

Explicitly not recommended: spine zstd-in-APK (−0.15 MB, F4), `panic=abort`
(≤−1.35 MB, breaks guards, F3), ABI splits (0 MB, F7), ONNX Runtime as a
downloadable pack (dlopen constraint, §2), pdf.js trimming (~1.5 MB at the
cost of CJK/unembedded-font PDFs, F6).

## 5. Risks / questions — status after owner decisions (second pass)

1. **Is one network fetch per feature acceptable? — Mostly settled for
   spine/align; dictionary explicitly unchanged.** The owner's assets-page
   and upgrade-survival decisions (§3b items 4–5) proceed on the pack
   design for spine/align, which aligns with ADR 0005's original intent
   and ADR 0009's pre-vendoring design, with the Hugging Face breakage
   lesson applied (own immutable, content-addressed packs; never a
   third-party URL). What remains open: whether to *also* publish the
   full bundled APK alongside (§3c hybrid, double release QA) to preserve
   the never-online/USB sideload story, and which install paths real users
   actually use. **Dictionary: no change** — bundled per ADR 0015's hard
   offline requirement; the pack alternative stays the noted deferred
   option unless the owner revisits it.
2. **Drop the legacy ORT assets fallback? — Decided: approved.**
   Owner, 2026-12-11: "ok drop it if it's low." Plain-language analysis
   and history evidence are in F1; the rating was **low risk**. The
   `spine.log` no-firing check is a verify-before-removing step, not a
   blocker — if it unexpectedly shows firings, stop and escalate. The
   13.7 MB Phase 1 saving is now booked (Phase 1 → 132.6 MB).
3. **First-run behaviour — decided.** Dedicated backgroundable assets
   page, explicit Download/Skip, Wi-Fi-only default with sized override
   on metered connections, foreground-service continuation (§3b item 5).
   One residual choice inside that design: auto-start downloads when
   unmetered wifi is present vs always requiring the tap (recommended:
   tap-first, matching the updater precedent). Related unverified infra
   item: GitHub Releases as pack CDN (Range/resume, fair-use) — expected
   fine, Phase 0 spike.

Secondary risks worth knowing: stale bundle directories are never cleaned
today (41–95 MB orphaned per bundle bump; fixed by the GC rules in
§3b.4); pack `.part` retention follows rule R3 there;
`scripts/release.sh --reupload` clobbers same-tag assets, so pack
publishing must refuse to overwrite a content-addressed name; the
rename-window recovery sweep (§3b.4) and the slot-invalidation /
ORT-decoupling fixes are prerequisites for background completion to
surface correctly in-app.

## Appendix — method and key references

- Measured with `zipfile` listings of both root APKs (entry compressed/raw
  sizes, SHA-256 of both ORT copies), `du`/`find` over `dist/`, `public/`,
  staged assets; `zstd`/`zlib` re-compression of the spine models and ORT
  `.so`; `llvm-readelf`/`llvm-size`/`llvm-nm` section anatomy of the Rust
  `.so` and both native libs; `llvm-strip` on a *copy* of `libc++_shared.so`
  in `/tmp`.
- Load/install code: `src-tauri/src/spine_assets.rs`,
  `src-tauri/src/align_assets.rs`, `src-tauri/src/asset_copy.rs`.
- Download/updater code: `src-tauri/src/align_assets.rs` (`download_bundle`,
  `download_file`), `src-tauri/src/updates/mod.rs`, `core/src/updates.rs`.
- Build/release: `scripts/android-build.sh`, `scripts/android-build-fast.sh`,
  `scripts/stage-spine-android-assets.sh`, `scripts/stage-align-android-assets.sh`,
  `scripts/release.sh`, `scripts/release-check.sh`,
  `scripts/android-patches/` (source of `build.gradle.kts` patches),
  `docs/build.md`, `docs/updates.md`.
- Decisions/history: `docs/adr/0005-on-device-spine-engine.md` (intended
  downloadable spine bundle), `docs/adr/0009-on-device-alignment.md`
  (duplicate-ORT cost, bundle-id keying), `.scratch/align/README.md`
  (vendoring after the 2026-11-30 upstream hash break; zstd measurements).
- Stale-doc note: `docs/build.md` §0/§4 still cite a ~133 MB / 132,622,416-byte
  APK from version 0.1.27; the current 0.3.0 APK is 148.3 MB.
