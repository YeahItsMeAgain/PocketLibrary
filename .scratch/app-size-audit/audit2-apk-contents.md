# Audit 2 — what remains in the 35.2 MB release APK, entry by entry

Date: 2026-12-11. Read-only; no app code changed, no builds run. Everything
below was measured on this host from the APK itself (`unzip -lv`, `zipinfo`,
`aapt2`, `zipalign`, `llvm-readelf`/`llvm-strip` on extracted copies,
SHA-256) — evidence, not estimates, except where a line is explicitly marked
*unmeasured (spike needed)*.

## Sample identification

- APK: `src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk`
  (in the sister worktree `/mnt/ssd2/Projects/PocketLibrary-app-size`)
- Size: **35,166,999 B (35.167 MB)**; SHA-256
  `73decc520789bede6dc5ee122c3dc9a7464288e0033ca0cc84666b702a76d999`
- `aapt2 dump badging`: `package: name='app.pocketlibrary' versionCode='4004' versionName='0.4.4'`,
  `minSdkVersion:'24'`, `targetSdkVersion:'36'`, `native-code: 'arm64-v8a'` (single ABI).
- Signer: `CN=PocketLibrary, O=Personal, C=US` (SHA-256 digest
  `f2167c3918933cd2fe247fb5748e7b699f925d8f6f716eec04da9f862d1dcbdb`).
- Audit worktree: branch `audit/apk`, HEAD
  `1beef217c2e323bc76c7de4f20db0758b19fef60` ("merge: on-top objects ride
  host book turn instead of sliding") — confirmed by `git rev-parse HEAD`.
- **Slide-fix delta:** the APK's mtime is 2026-12-11 19:04; the slide-fix
  commit `acfdf23` landed 19:09. The slide fix touches only TS shelf-paint
  code (`src/library/{DecoratePlacement,LibraryWall,Shelf,ShelfObjects,
  StackLayer,objectPreview,shelfObjectAnchor,stackPose}` + `src/platform/types.ts`,
  10 files, +418/−13). It therefore changes only the JS embedded in the Rust
  `.so`'s `.rodata` (§2.1) by a small amount; it does not change any native
  library, the dex, resources, or pack status. No pre-slide APK was available
  to diff against, so every number below describes the 19:04 binary; a
  rebuild with the slide fix would move the Rust `.so`'s compressed size by
  roughly the compressed size of that TS delta only.

## 1. Full entry inventory, compressed size (what the user downloads)

`zipinfo -h` / `unzip -lv` footer, verbatim key lines:

```
Zip file size: 35166999 bytes, number of entries: 764
80655364         35066165  57%                            764 files
```

764 entries; 80,655,364 B raw; 35,066,165 B summed compressed payload.
600 entries are deflated; 164 are stored (details §3.1).

### Top entries, ranked by compressed size (`unzip -lv` order by Size column)

| # | Compressed (B) | Raw (B) | Method | Entry |
|---|---|---|---|---|
| 1 | 17,941,819 | 38,224,104 | Defl:N | `lib/arm64-v8a/libpocketlibrary_scaffold_lib.so` |
| 2 | 13,739,663 | 36,307,784 | Defl:N | `lib/arm64-v8a/libonnxruntime.so` |
| 3 | 1,552,480 | 3,117,020 | Defl:N | `classes.dex` |
| 4 | 688,832 | 688,832 | Stored | `resources.arsc` |
| 5 | 397,503 | 1,253,544 | Defl:N | `lib/arm64-v8a/libc++_shared.so` |
| 6 | 158,077 | 158,077 | Stored | `res/as.png` (launcher foreground xxxhdpi, 432×432) |
| 7 | 101,366 | 101,366 | Stored | `res/Lf.png` (launcher foreground xxhdpi, 324×324) |
| 8 | 52,953 | 52,953 | Stored | `res/Em.png` (launcher foreground xhdpi, 216×216) |
| 9 | 43,618 | 43,618 | Stored | `res/o-.png` (launcher xxxhdpi, 192×192) |
| 10 | 33,007 | 33,007 | Stored | `res/zr.png` (launcher foreground hdpi, 162×162) |
| 11 | 27,113 | 27,113 | Stored | `res/RJ.png` (launcher xxhdpi, 144×144) |
| 12 | 16,447 | 16,447 | Stored | `res/QZ.png` (launcher foreground mdpi, 108×108) |
| 13 | 13,335 | 13,335 | Stored | `res/FS.png` (launcher xhdpi, 96×96) |
| 14 | 8,085 | 8,085 | Stored | `res/yn.png` (launcher hdpi, 72×72) |
| 15 | 5,342 | 29,399 | Defl:N | `kotlin/kotlin.kotlin_builtins` |
| 16 | 3,949 | 11,358 | Defl:N | `META-INF/FastDoubleParser-LICENSE` |

Everything below entry #14 is under 5.4 KB compressed. Launcher identities
above are from `aapt2 dump resources` (`mipmap/ic_launcher_foreground` →
`res/QZ,zr,Em,Lf,as.png`; `mipmap/ic_launcher` → `res/9w,yn,FS,RJ,o-.png` +
adaptive `res/BW.xml`).

### Category totals (compressed = in-APK cost; raw = extracted size)

| Category | Entries | Compressed (B) | MB | % of payload | Raw (B) |
|---|---|---|---|---|---|
| Rust `.so` (`libpocketlibrary_scaffold_lib.so`) | 1 | 17,941,819 | 17.942 | 51.17% | 38,224,104 |
| ONNX Runtime (`libonnxruntime.so`) | 1 | 13,739,663 | 13.740 | 39.18% | 36,307,784 |
| `libc++_shared.so` | 1 | 397,503 | 0.398 | 1.13% | 1,253,544 |
| `classes.dex` | 1 | 1,552,480 | 1.552 | 4.43% | 3,117,020 |
| `res/` | 680 | 713,185 | 0.713 | 2.03% | 959,636 |
| `resources.arsc` | 1 | 688,832 | 0.689 | 1.96% | 688,832 |
| `META-INF/` | 65 | 13,108 | 0.013 | 0.04% | 35,199 |
| `kotlin/` builtins | 8 | 12,053 | 0.012 | 0.03% | 51,125 |
| Root files (`AndroidManifest.xml` 2,843 C / 10,620 R; `DebugProbesKt.bin` 777/1,728; `kotlin-tooling-metadata.json` 285/628) | 3 | 3,905 | 0.004 | 0.01% | 12,976 |
| `assets/` (3 entries, below) | 3 | 3,617 | 0.004 | 0.01% | 5,144 |
| **Payload total** | **764** | **35,066,165** | **35.066** | 100% | **80,655,364** |
| Zip/signing overhead (below) | — | 100,834 | 0.101 | — | — |
| **APK file size** | | **35,166,999** | **35.167** | | |

Overhead reconciles exactly, measured from the file structure:
35,166,999 − 35,066,165 = 100,834 = local file headers 40,323
(30 B fixed × 764 = 22,920 + entry names 17,153 + extra fields 250)
+ APK signing block 8,192 (size field 8,184 + 8, at
`APK Sig Block 42`) + central directory 52,297 + end-of-central-directory 22.

### What `assets/` contains now (all of it)

Exactly three entries, 3,617 B compressed total. There are **no**
`assets/spine/`, `assets/align/` or `assets/dictionary/` entries and no
duplicate `assets/spine/libonnxruntime.so` (counted: 0 matches):

```
1835  Stored     1835  assets/dexopt/baseline.prof
 296  Stored      296  assets/dexopt/baseline.profm
3013  Defl:N     1486  assets/tauri.conf.json
```

- `assets/tauri.conf.json` — generated into the Android project by the Tauri
  CLI (gitignored there: `app/.gitignore: /src/main/assets/tauri.conf.json`)
  and read by the Tauri runtime at startup. No app Rust code opens it
  (grep for `assets/` open paths in `src-tauri/src` finds only pack-file
  opens under app-data). Required by the framework; 1,486 B.
- `assets/dexopt/baseline.prof[.m]` — AGP-generated baseline profile, 2,131 B
  stored. Startup optimisation only; keep.

### On-device footprint now

`extractNativeLibs="true"` (asserted by `scripts/android-build.sh:162` and
`scripts/release-check.sh:176`; `useLegacyPackaging = true` in
`src-tauri/gen/android/app/build.gradle.kts:105`) means the installer
extracts the three `.so`s at install: 38,224,104 + 36,307,784 + 1,253,544 =
75,785,432 B raw, on top of the 35,166,999 B APK file = **110,952,431 B
fresh-install footprint** before any pack. With all three packs eventually
installed (spine 41,229,063 + align 95,286,046 + dictionary 26,046,464 =
162,561,573 B; `docs/asset-packs.md:15-17`), the total is **273,514,004 B**,
versus ≈368.8 MB in the original 148 MB audit.

## 2. Verdict per category over ~200 KB compressed

### 2.1 Rust `.so` — 17,941,819 B compressed (51.17%) — **keep in APK**

What it is: the whole Rust side (Tauri shell + `core/` + `spine/` + plugins)
as one `cdylib`, loaded by Android's `System.loadLibrary` path via the Tauri
Android runtime. It must sit in `jniLibs` and be extracted to
`nativeLibraryDir` at install (`useLegacyPackaging = true`), exactly like
ORT — it is not readable as an asset and cannot be a download extracted to
app-private storage and `dlopen`ed (Android 10+ W^X, ADR 0016:118-120;
the same constraint the repo already applies to ORT in
`src-tauri/src/spine_assets/ort.rs:11-18`).

Measured anatomy of the extracted entry (SHA-256
`edb7a6efb9e8ca41caf574e287f84a80a3de8d8be656303aab9aea72c08c32a2`):

- `file`: "ELF 64-bit LSB shared object, ARM aarch64 … stripped".
  `llvm-nm` finds **0 symbols**; 279 dynamic symbols (the JNI/Tauri export
  surface). Re-running `llvm-strip --strip-all` on a copy: 38,224,104 →
  38,223,600 B raw (−504 B), zlib-9 17,902,781 → 17,902,430 B. **Already
  stripped; no strip win remains** (confirms original F3).
- Sections (raw): `.text` 22,157,760 · `.rodata` 7,689,916 · `.eh_frame`
  2,297,764 · `.rela.dyn` 2,110,728 · `.data.rel.ro` 1,700,296 ·
  `.gcc_except_table` 1,267,980 · `.eh_frame_hdr` 328,996.
- `src-tauri/Cargo.toml:52-59` already: `lto = true` (fat),
  `codegen-units = 1`, `opt-level = 3`, `strip = true`, `panic = "unwind"`.

Inside `.rodata` rides the **embedded web UI**: Tauri embeds `dist/`
(`frontendDist`) once into this binary. Measured on the sister worktree's
`dist/` (the build tree that produced this APK lineage; the audit worktree
itself has no `dist/` — it is a build artifact): 239 files, 7,239,781 B raw,
3,047,363 B summed zlib-9 (≈3.05 MB of the 17.94 MB compressed `.so`).
Breakdown (§4): pdf.js payload ≈2.51 MB zlib-9 (worker 478,318 + cmaps
977,771 + standard fonts 544,447 + wasm 507,153), app JS/CSS/fonts
≈0.53 MB. Also embedded via `include_bytes!`: the spine fallback renderer's
DejaVu Serif TTFs (`spine/src/fallback.rs:10-11`) — 380,660 + 356,668 =
737,328 B raw, 407,353 B summed zlib-9 standalone (212,238 + 195,115).

Verdict detail:

- **Strip-or-shrink in place:** stripping is exhausted (above).
  `panic = "abort"` upper bound re-measured on this binary: the three
  unwind sections standalone zlib-9 sum to 554,379 (`.eh_frame`) + 607,849
  (`.gcc_except_table`) + 180,447 (`.eh_frame_hdr`) = **1,342,675 B** — the
  same ≈1.35 MB upper bound as original F3. Still rejected: `catch_unwind`
  guards are load-bearing in more places now than in the original audit
  (`spine_assets/ort.rs:35`, `asset_copy.rs:218`, `spine_assets/resolver.rs:52`,
  `pack_service/mod.rs:756,825`, `download_service.rs:591,689`,
  `align_queue/worker.rs:81`, `audio/mod.rs:252,327`). Removing unwind
  breaks the "missing NDK context becomes a normal error" design
  (`Cargo.toml:56-58`).
- `opt-level = "z"`/`"s"` and dependency feature-pruning (`core/Cargo.toml`
  pulls hayro, librqbit, wreq, rusqlite-bundled, scraper, image jpeg/png/webp,
  symphonia aac/isomp4/mp3/pcm/wav in `spine/Cargo.toml:38`): **unmeasured**
  — this audit ran no builds. They trade CPU-bound reader speed for an
  unknown saving; only worth a measured spike (release build + `cargo bloat`
  style attribution) if the base is still too big after the cheap items.
- **Pack-out:** the binary itself cannot be packed out (§above). The only
  packable slice inside it is the pdf.js payload (≈2.51 MB, §4) — the app UI
  itself cannot move: the mandatory first-launch Assets gate (ADR 0016) is
  rendered by this embedded JS, so the embedded frontend must exist before
  any pack can land. Verdict: **keep**.

### 2.2 ONNX Runtime — 13,739,663 B compressed (39.18%) — **keep in `jniLibs`, permanently**

What it is: `libonnxruntime.so` from the pinned ONNX Runtime 1.32.0 AAR,
staged into `jniLibs/arm64-v8a/` by `scripts/stage-spine-android-assets.sh`.
Extracted entry SHA-256 `cdb41e8b7d0e3cb5e000c705e9904979c3b11de6e4614d2e4398e04ae8dcb1bb`
— byte-identical to the pin in `spine_assets/ort.rs:15-18` and to the staged
`jniLibs` file. Single copy now; the duplicate `assets/spine/` copy and its
fallback are gone (original F1, done).

Why it cannot move: `ort/src/spine_assets/ort.rs:29-56` resolves
`ApplicationInfo.nativeLibraryDir` via JNI and points `ORT_DYLIB_PATH` at
`<nativeLibraryDir>/libonnxruntime.so`; the `ort` crate's `load-dynamic`
mode then `dlopen`s that path. With `useLegacyPackaging = false` the file
would stay compressed inside the APK and that directory would not contain
it (comment at `build.gradle.kts:100-104`). Downloading it to app-private
storage and `dlopen`ing from there is rejected by Android 10+ W^X rules —
ADR 0016:116-123 is explicit ("there is no runtime pack and no split APK"),
and `docs/build.md:146` keeps `keepDebugSymbols.add("**/libonnxruntime.so")`
as the only strip exemption so the pin stays byte-identical.

Measured state: `file` says "stripped" (no `.debug_*`/`.symtab` sections);
the AGP stripped intermediate in the build tree is the full 36,307,784 B
(exempted), and `llvm-strip --strip-all` on a copy changes it by −280 B raw
/ −219 B zlib-9. **No strip win** (confirms `docs/build.md:146`: "AGP-stripping
it gains 0 compressed bytes").

The one real lever, **unmeasured**: every production session requests the
CPU execution provider only (`spine/src/detect.rs:40`, `ocr.rs:27`,
`migan.rs:39`, `align.rs:267` — all `ort::ep::CPU`), and XNNPACK appears
only behind the host-only `bench-xnnpack` feature (`spine/Cargo.toml:34`,
`align/bench.rs:108-122`). Yet the AAR `.so` contains NNAPI and XNNPACK
provider code (strings/symbols for `AddNnapi*`, `XnnpackExecutionProvider`,
etc. present in the extracted binary; `.text` 25,571,088 B raw). A custom
CPU-only ORT build could plausibly save multiple MB, but the saving cannot
be quantified from the stripped binary — it needs an ORT source-build spike
and a deliberate pin change across `ort.rs`, the stage script and
`release-check.sh`. High effort/risk; not a pack-out (it would still live in
`jniLibs`). Ranked as a spike in §5, not as a booked saving.

### 2.3 `classes.dex` — 1,552,480 B compressed (4.43%) — **keep**

What it is: all Kotlin/Java — Tauri Android runtime + plugins, the app's own
Kotlin (`AudioService`, `DownloadService`, `AlignService`, `PackService`,
`UpdatesPlugin`, …), AndroidX and Media3. R8 optimisation is on
(`build.gradle.kts:87-89`, `optimization { enable = true }`).

Measured: `dexdump -f` header — DEX 037, file_size 3,117,020,
**3,086 class defs, 23,239 method ids, 16,761 strings**. Mapping the
obfuscated descriptors back through the build's R8 `mapping.txt` gives class
counts by origin (counts, not bytes): `androidx.media3` 971, Jackson 449,
kotlin/coroutines 223, `androidx.appcompat` 200, `androidx.core` 197,
`com.google.*` 155, Tauri 152, Material only **42**, `app.pocketlibrary` 12
named (+ obfuscated synthetics; 510 of 3,086 descriptors have no mapping
entry). Media3 is the audio-playback core (no shrink without losing
playback); Jackson is Tauri's Android JSON bridge. No material classes are
imported by app Kotlin (grep: no `com.google.android.material` imports —
only AppCompatActivity bases and the Material3 *theme parent*, §2.4).

No measured dex saving is available without a build experiment (dependency
removal). Verdict: **keep**; any dex win rides along with the §2.4 theme
spike, not a standalone item.

### 2.4 `res/` + `resources.arsc` — 713,185 + 688,832 = 1,402,017 B (4.00%) — **keep; one measured trim**

What they are: compiled Android resources for the app + its libraries
(Media3 session UI, AppCompat, Material3 theme, FileProvider paths) plus the
single `resources.arsc` table (stored, §3.1). `aapt2 dump resources` type
counts: 824 attr, 744 style, 514 color, 512 dimen, 465 id, 260 drawable,
86 string entries, 40 layout, 2 mipmap, 1 xml (`file_paths`). `res/` by
extension: 161 PNGs 530,392 B stored + 519 XMLs 182,793 B compressed /
429,244 B raw.

The single largest res item is the **launcher icon set**: the 10 density
PNGs for `ic_launcher` + `ic_launcher_foreground` total 457,935 B stored
(96,085 + 361,850; entries #6–#14 above plus `res/9w.png` 3,934). Measured
re-encode of those exact APK entries (PIL/libwebp, method 6):

| Encoding | Total (B) | Saving vs PNG (B) |
|---|---|---|
| PNG (as shipped) | 457,935 | — |
| WebP lossless | 336,662 | **121,273** |
| WebP lossy q90 | ≈47,700 (per-entry 24,266+15,262+8,158+6,780+5,086+4,166+2,744+2,248+1,414+826 = 47,950) | ≈409,985 |

Lossless WebP is the safe recommendation (pixel-identical; WebP drawables
are supported at minSdk 24). Lossy q90 would save ≈0.41 MB but needs a
visual check of the artwork before it is defensible. Either way this is the
largest *measured* remaining in-place trim.

Locale/`resources.arsc` shrink, revisited: the arsc is the same 688,832 B
as the original audit's 0.69 MB (F8). It holds 86 string entries × **85
locale configurations** (3,937 string values; the app's own `strings.xml`
defines only `app_name`/`main_activity_title` = "PocketLibrary" in every
locale — the localisations are AppCompat/Material library strings, and the
app UI strings live in JS). A `resConfigs("en")` restriction would cut most
of those values, but the saving is **unmeasured** (needs a link experiment
or a rebuild) and bounded above by the whole 688,832 B arsc; the original
audit's "a few hundred KB at most" still stands. Similarly, the app theme's
parent is `Theme.Material3.DayNight.NoActionBar` (`values/themes.xml:4`)
with no Material widgets used in Kotlin — swapping to an AppCompat/platform
parent could shrink both this category and a little dex, also unmeasured.
Verdict: **keep now**; both are one-build-spike candidates (§5), worth at
most a few hundred KB combined.

Note on `ic_launcher_round.png`: the patch overlay ships round-icon PNGs
byte-identical to `ic_launcher.png` at each density (121,855 B raw across
5 densities in source), but the manifest sets no `roundIcon` and `aapt2 dump
resources` contains **0** `ic_launcher_round` entries — they cost **0 B in
the APK**. Source hygiene only, not a size item.

### 2.5 `libc++_shared.so` — 397,503 B compressed (1.13%) — **keep (F2 already done)**

Measured: entry compressed 397,503 B / raw 1,253,544 B, SHA-256
`cd61762848882a16c8244c964a6f396c0caa0b440588a210ce9cc4ab0e6d9f0c`;
`file` reports it stripped, ELF for Android 21, NDK r27-beta1. The AGP stripped intermediate is exactly 1,253,544 B raw. This
is original finding F2 **implemented**: untouched NDK file was 9.24 MB raw /
2.30 MB compressed; shipped now is 0.398 MB compressed (−1.90 MB realised).
zlib-9 headroom over the shipped deflate is 3,161 B (§3.2). Required at
runtime by the Rust `.so`s (C++ standard library); must stay in `jniLibs`.
Verdict: **keep**.

### 2.6 Everything under 200 KB — keep, do not touch

| Category | Compressed | Why it stays |
|---|---|---|
| `META-INF/` (65 entries) | 13,108 B | Library `.version` stamps (∼9 B each) + licence texts: FastDoubleParser LICENSE 3,949 + NOTICE 741, Apache licence ×2 (annotation + lifecycle-common, byte-identical, 3,563 B each = 7,126 B total), bigint LICENSE 674. Deduping the identical Apache text saves 3,563 B — not worth stripping legally-conventional notices for 0.004 MB. |
| `kotlin/` builtins (8) + `kotlin-tooling-metadata.json` | 12,053 + 285 B | Kotlin runtime metadata (`kotlin.kotlin_builtins` 5,342 C / 29,399 R is the largest). Removing risks reflection/coroutine behaviour for 0.012 MB. |
| Root: `AndroidManifest.xml`, `DebugProbesKt.bin` | 2,843 + 777 B | Manifest is mandatory; DebugProbes is coroutines debug metadata. |
| `assets/` | 3,617 B | §1: Tauri config + baseline profiles. |

## 3. Compression anomalies

### 3.1 Stored vs deflated

Measured split: **600 deflated entries (33,844,810 B compressed / 79,434,009 B
raw) and 164 stored entries (1,221,355 B = raw)**. Stored = `resources.arsc`
688,832 + `res/` PNGs 530,392 + baseline profiles 2,131.

- PNGs are already compressed formats: re-deflating every stored `res/` PNG
  at zlib-9 gives 524,723 B total vs 530,392 B stored — a saving of only
  **5,669 B**. (Largest single checks: `res/as.png` 158,077 stored vs
  158,133 zlib-9 — deflating *loses* 56 B.) No anomaly.
- `resources.arsc` at zlib-9 would be 145,111 B (−543,721 B), but the arsc
  must remain **stored**: Android memory-maps it from the APK (it is
  4-byte-aligned for exactly this; `zipalign -c -v 4` passes). Deflating it
  is not an available saving. No anomaly — this is standard APK layout.
- No uncompressed-but-compressible assets remain: there are no model assets
  left at all (§1), and the one retained config `noCompress.add("zst")`
  (`build.gradle.kts:109-113`, comment still describes the vendored align
  model) now matches **zero** entries. Dead config, 0 B; harmless to leave,
  trivial to delete.

### 3.2 Deflate level headroom: 71,974 B total — not worth plumbing

Re-compressing each big deflated entry at zlib-9 vs the shipped Defl:N:

| Entry | Shipped compressed | zlib-9 | Δ (saving) |
|---|---|---|---|
| Rust `.so` | 17,941,819 | 17,902,781 | 39,038 B |
| ORT `.so` | 13,739,663 | 13,713,453 | 26,210 B |
| `libc++_shared.so` | 397,503 | 394,342 | 3,161 B |
| `classes.dex` | 1,552,480 | 1,548,915 | 3,565 B |
| **Total** | | | **71,974 B (0.072 MB)** |

AGP already deflates at effectively level 6 (3,117,020 B dex → zlib-6
1,552,486 vs shipped 1,552,480). Chasing level 9 would need build plumbing
plus re-align/re-sign for 0.072 MB. Rejected.

### 3.3 zstd on the `.so`s would save 3.19 + 3.58 MB — and is not available

Measured with `zstd -19 -c` on the extracted entries:

```
libpocketlibrary_scaffold_lib.so  zstd-19: 14,751,070   (APK deflate: 17,941,819; Δ 3,190,749)
libonnxruntime.so                 zstd-19: 10,160,791   (APK deflate: 13,739,663; Δ 3,578,872)
```

This looks tempting and is exactly why it must be named: APK zip entries
can only be stored or deflated for the package installer to extract/map.
The app never reads-and-decompresses its own `.so`s — Android extracts them
(`extractNativeLibs=true`) and the loader needs real ELF files at real
paths in `nativeLibraryDir`. A zstd-compressed `.so` entry inside the zip
cannot be installed by the platform, and decompressing to app-private
storage then `dlopen`ing it is the W^X-forbidden shape (§2.2). zstd-in-APK
worked for the old align *asset* because app code decompressed it; it does
not transfer to native libraries. **Rejected, with measurement.**

### 3.4 Alignment padding waste: ~0 B

`zipalign -c -v 4` → "Verification successful", every entry OK. Extra-field
bytes across all 764 local headers sum to **250 B**; total local-header
overhead is 40,323 B (§1) and is almost entirely fixed 30 B headers + entry
names — there is no padding waste to reclaim. (At `-v 4096` the three
compressed `.so`s and dex report "OK - compressed" and `resources.arsc`
reports BAD at offset 3064 mod 4096 — irrelevant: compressed entries are
extracted, not page-mapped in place, and 4-byte arsc alignment is the
standard requirement.)

### 3.5 Duplicate resources: 4,064 B total

Content-hash (SHA-256) scan of `res/**/*.png` found exactly one duplicate
group: three identical 167 B 9-patches (`res/ej.9.png`, `res/hZ.9.png`,
`res/jS1.9.png`) = 334 B wasted. CRC scan of all entries found one further
duplicate group >5 KB combined: the two identical Apache licence texts in
`META-INF` (3,563 B compressed each; §2.6). Total duplicate waste ≈3.9 KB.
The round-icon source duplicates cost 0 B in-APK (§2.4). **No duplicate
native library or model remains** — the former 13.74 MB ORT duplicate (F1)
is gone; exactly one copy of each `.so` exists.

## 4. Rejected items from the 148 MB audit, revisited with new measurement

Only items whose numbers could have changed now that the models are out were
re-measured; the rest (F4 spine-zstd-in-APK, F5 align form, F7 ABI splits)
are moot or unchanged: the APK is still arm64-only (`native-code:
'arm64-v8a'`), so `--split-per-abi` still saves 0 MB.

| Original item | Original verdict | New measurement on this APK | Revisit verdict |
|---|---|---|---|
| F2 strip `libc++_shared.so` (−1.91 MB) | Recommended | **Done.** Entry now 397,503 B C / 1,253,544 B R, stripped intermediate exactly 1,253,544 B (§2.5) | Closed; realised −1.90 MB |
| F1 dedupe ORT asset copy (−13.74 MB) | Approved, done | One copy, hash = pin `cdb41e8b…dcb1bb` (§2.2); zero `assets/spine/*` entries | Closed; realised −13.74 MB |
| F3 `panic = "abort"` (≤−1.35 MB) | Rejected (breaks `catch_unwind`) | Upper bound re-measured: **1,342,675 B** standalone zlib-9 for `.eh_frame`+`.gcc_except_table`+`.eh_frame_hdr` (§2.1). Absolute saving unchanged; it is now 3.8% of a 35 MB APK instead of 0.9% of 148 MB, but the guard sites have *grown* (8 `catch_unwind` sites listed in §2.1) | **Still rejected** — proportion grew, correctness cost grew too |
| F6 pdf.js trim (≤~1.5 MB) | Rejected (breaks CJK/unembedded-font PDFs) | Current `dist/` proxy: cmaps 169 files 977,771 B zlib-9 + standard fonts 544,447 B = **1,522,218 B** — unchanged from the original ≈1.5 MB. Loads from `/pdfjs/cmaps/`, `/pdfjs/standard_fonts/`, `/pdfjs/wasm/` in `src/reader/pdf.ts:24-27` | **Still rejected as a trim.** As a *pack* it is the only remaining pack-out candidate >200 KB: cmaps+fonts+wasm+worker = 2,507,689 B zlib-9 proxy. But it would need the Tauri asset protocol to serve pack files, a worker-URL change, and it trades the fully-offline PDF promise (working the moment the library opens, no gate dependency) for 2.5 MB. Not recommended; listed in §5 for completeness |
| F6 DejaVu subsetting (few hundred KB raw) | Not worth a ticket | Re-measured: 737,328 B raw / 407,353 B zlib-9 standalone for the two TTFs (§2.1). Subsetting to used glyphs saves at most a few hundred KB compressed and risks spine-fallback titles in scripts outside the subset | **Still rejected** |
| F8 res/arsc shrink ("few hundred KB at most") | Dismissed as small fry | Category is now precisely 1,402,017 B C (was ~1.4 MB), and `resources.arsc` is byte-for-byte the same size class (688,832 B). Absolute saving unchanged; share grew from ~0.95% to 4.00% of the APK. The one piece now *measured* is launcher WebP lossless: **121,273 B** (§2.4) | **Partly revisited:** WebP conversion is a real, measured 0.12 MB. Locale/Material-theme shrink remains unmeasured and bounded by a few hundred KB |
| F3 `opt-level="z"`, dep pruning | Unmeasured spike | Still unmeasured (this audit ran no builds, per read-only brief) | Unchanged: spike only, no number claimed |

**Other hard-offline payloads check** (ADR 0015's question, as amended by
0016 ticket 11): the dictionary, spine and align bundles are packs behind
the mandatory first-launch gate — offline-*after-install* is the operative
requirement and all three satisfy it. The remaining in-APK payloads that
would break a first-launch promise if packed out are: the embedded web UI
(needed to render the gate itself, §2.1), the Rust/ORT/`libc++` native libs
(platform-extracted, §2.1–2.2, §2.5), and the dex/resources (framework
runtime). The pdf.js payload (§4, F6 row) is the sole borderline case: PDF
reading is a core offline feature, and packing pdf.js behind the gate would
work only because the gate is mandatory and unskippable — it is the weakest
"offline-first" link left if moved, for 2.5 MB. The licence texts in
`META-INF` (13,108 B category total) are conventional attribution notices;
removing them is not recommended regardless of the 0.013 MB at stake.

## 5. Ranked recommendations

Measured items first (MB = compressed, in-APK saving), then unmeasured
spikes. "MB" for rejected-but-measured items is the measured upper bound.

| # | Item | MB saved | Action | Risk / effort |
|---|---|---|---|---|
| 1 | pdf.js payload (cmaps+fonts+wasm+worker) as a 4th pack | ≈2.51 (measured proxy on `dist/`, §4) | **keep in APK** (pack-out possible but not recommended) | High effort (asset-protocol + worker URL), weakens offline PDF |
| 2 | `panic = "abort"` in the Rust profile (upper bound) | ≤1.343 (measured, standalone zlib-9 sum) | **keep — rejected**: breaks 8 `catch_unwind` guards (§2.1) | High risk; only with a guard redesign |
| 3 | Launcher icons PNG → WebP lossless | **0.121 (measured)** | **strip/shrink in place** | Low; verify adaptive icon on a stock launcher once |
| 4 | Re-deflate big entries at zlib-9 | 0.072 (measured) | keep — not worth rezip/re-sign plumbing | Low risk, pointless effort |
| 5 | Dedupe identical `META-INF` Apache licence text | 0.004 (measured) | keep (attribution notices) | Trivial saving, wrong direction legally |
| 6 | Custom CPU-only ONNX Runtime build (drop NNAPI/XNNPACK from the AAR `.so`) | **unmeasured** — needs an ORT source-build spike; production code uses CPU EP only (§2.2) | spike, then decide | High effort (ORT build hours, deliberate pin change in `ort.rs`/stage script/`release-check.sh`, model re-validation) |
| 7 | `opt-level="z"` / Rust dep feature-pruning (symphonia/image/librqbit/wreq surface) | **unmeasured** | spike only if a smaller base is still wanted | Medium; trades reader CPU speed |
| 8 | `resConfigs("en")` + drop Material3 theme parent for AppCompat/platform | **unmeasured**, bounded by the 1.402 MB res+arsc category; original audit bounded it at a few hundred KB | spike (one build) | Low-medium; loses library-string localisation (app strings are JS-side English) and needs a theme visual pass |

### Bottom line

Nothing else pack-out-able remains above 200 KB except the pdf.js payload
(≈2.51 MB), and packing it is not recommended. The three native libraries
(32.079 MB compressed, 91.5% of the payload) must stay in `jniLibs` —
ORT by the ADR 0016 dlopen decision, the Rust `.so` because the platform
loader needs it there and it carries the gate UI itself, `libc++` as its
runtime dependency. The only remaining *measured* in-place saving worth
taking is the launcher-icon WebP conversion (0.121 MB, lossless). Everything
larger is either rejected on correctness grounds with the measurement now
in hand (pdf.js pack-out ≈2.51 MB; `panic=abort` ≤1.343 MB), or unmeasured
until someone runs a build spike (custom CPU-only ORT; Rust
profile/dependency pruning; locale/theme resource shrink). At 35.167 MB the
base APK is within ~0.13 MB of the original audit's predicted post-packs
size (§3b: ≈35.3 MB).

## Appendix — method

- Inventory/categories: `unzip -lv` + Python `zipfile` over the APK
  (entry name/compress_size/file_size/compress_type/CRC; summed to
  35,066,165 C / 80,655,364 R; overhead split from EOCD/signing-block parse).
- Identity: `sha256sum` of the APK; `aapt2 dump badging|resources`;
  `apksigner verify --print-certs` (JDK 21 on PATH); `zipalign -c -v 4`
  and `-v 4096`.
- Native libs: extracted to `/tmp/opencode/apk-audit2/extract/`;
  `llvm-readelf -S -W` section tables; `llvm-nm` (0 symtab symbols, 279
  dynamic for Rust); `llvm-strip --strip-all` on copies; `zstd -19/-3 -c`
  size checks; `strings` provider scan.
- Dex: `dexdump -f` header (3,086 classes / 23,239 methods / 16,761
  strings); class-origin counts via the build's R8 `mapping.txt`
  (counts approximate: 510 synthetic descriptors unmapped).
- Frontend proxy: `dist/` in the sister worktree (239 files; per-file
  zlib-9 sums) — the audit worktree has no `dist/`; the embedded copy in
  the Rust `.so` cannot be split back into files. Slide-fix delta §"Sample
  identification" applies to this proxy.
- Code references: `src-tauri/src/spine_assets/ort.rs`,
  `src-tauri/gen/android/app/build.gradle.kts`,
  `src-tauri/Cargo.toml`, `core/Cargo.toml`, `spine/Cargo.toml`,
  `spine/src/fallback.rs`, `src/reader/pdf.ts`,
  `scripts/android-patches/overlay/src/main/res/values/themes.xml`,
  `docs/adr/0016-downloadable-model-packs.md`, `docs/asset-packs.md`,
  `docs/build.md` §2–§3, `.scratch/app-size-audit/report.md` (F1–F8).
