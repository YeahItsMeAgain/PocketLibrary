# Phase 0 spike 2 — who creates `libc++_shared.so`, why AGP doesn't strip it, and the durable fix

Date: 2026-12-11. Investigation only; no app code changed, no release build run.
This worktree (`feat/app-size-packs`) has no `jniLibs` yet (fresh tree, gitignored);
build-artifact evidence below is from the sibling main worktree
(`/mnt/ssd2/Projects/PocketLibrary`, same template/AGP/NDK, already built),
plus a configure-only Gradle `--dry-run` dump there (no tracked file modified).

## TL;DR

- **Creator:** the Tauri CLI's `android-studio-script`, via `cargo-mobile2`
  (`Target::build` → `symlink_libs`), invoked from Gradle by `BuildTask.kt`.
  It symlinks the NDK sysroot `libc++_shared.so` into
  `app/src/main/jniLibs/arm64-v8a/` whenever the Rust `.so` `NEEDED`s it.
  Not RustPlugin, not AGP, not any repo script.
- **Why unstripped:** the upstream Tauri template puts a `packaging { jniLibs.keepDebugSymbols }`
  block inside `getByName("debug")`. `ApplicationBuildType` has **no `packaging`
  property** in AGP 9.3, so Kotlin resolves it against the outer `android {}`
  extension — the globs become global and match the **release** strip task too.
  AGP's `StripDebugSymbolsTask` then silently copies every `.so` verbatim
  (`justCopyInput` path, no warning). Verified on this project, AGP 9.3.1:
  `:app:stripUniversalReleaseDebugSymbols.keepDebugSymbols = [*/arm64-v8a/*.so, …]`.
- **Fix (Phase 1):** in `scripts/android-patches/apply.py::patch_build_gradle()`,
  delete that mis-scoped block (keeping only an ORT pin exemption, see below).
  AGP's own strip task then runs `llvm-strip --strip-unneeded` after merge and
  before packaging. No custom task needed. Expected stripped `libc++_shared.so`:
  **1,253,544 bytes** (AGP `--strip-unneeded`), not the audit's 1,253,080
  (`--strip-all` copy) — a 464-byte difference, same ~0.39 MB compressed.
- **Latent second cause:** AGP finds its strip tool via `ndkPath` / `ndk.dir` /
  its default NDK version — never `NDK_HOME`. On this host the AGP 9.3.1 default
  (28.2.13676358) is exactly the installed/pinned NDK, so the tool *is* found and
  fixing the globs suffices here. Pinning `ndkPath`/`ndkVersion` from `NDK_HOME`
  in the same patch is recommended belt-and-braces for any future NDK bump.

## 1. Who creates the symlink

Chain, Gradle → npm → Tauri CLI → cargo-mobile2:

1. `scripts/android-build.sh:90` runs `npm run tauri android build -- --apk --target aarch64 --ci`.
2. Gradle task graph (flavor dimension `abi`/`universal` from `RustPlugin.kt:28-47`):
   `RustPlugin.kt:49-82` registers `rustBuild<Arch><Profile>` (BuildTask) and wires
   it as a dependency of `merge<Arch><Profile>JniLibFolders` and
   `mergeUniversal<Profile>JniLibFolders` — i.e. the Rust build runs *inside*
   every Gradle build, before jniLibs merge.
3. `src-tauri/gen/android/buildSrc/.../BuildTask.kt:54-73` (`runTauriCli`) execs
   `npm run -- tauri android android-studio-script [--release] --target <t>`.
4. Tauri CLI 2.12.6 (sibling tree's `node_modules/@tauri-apps/cli` is 2.12.6; its
   binary embeds cargo-mobile2 0.22.5) —
   `crates/tauri-cli/.../android_studio_script.rs` calls `target.build(...)` per target.
5. cargo-mobile2 `android/target.rs` — `Target::build()` = `compile_lib()` (cargo)
   then `symlink_libs()`:
   - `JniLibs::create` → `app/src/main/jniLibs/<abi>` (`android/jnilibs.rs::path`);
   - `symlink_lib(<built Rust .so>)` via `os::ln::force_symlink` (`jnilibs.rs::symlink_lib`);
   - `ndk.required_libs()` runs NDK `readelf -d` and collects `NEEDED` entries;
     if it contains `libc++_shared.so`, `ndk.libcxx_shared_path(target)` resolves
     `$NDK_HOME/toolchains/llvm/prebuilt/<host>/sysroot/usr/lib/<triple>/libc++_shared.so`
     (NDK ≥ 22 branch; `armv7` maps to `arm-linux-androideabi`) and `symlink_lib`
     force-symlinks it into the same jniLibs dir.

Observed in the sibling tree (built 2026-12-11):

```
$ ls -l src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a/
lrwxrwxrwx libc++_shared.so -> /home/mark/Android/Sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so
lrwxrwxrwx libpocketlibrary_scaffold_lib.so -> …/src-tauri/target/aarch64-linux-android/release/libpocketlibrary_scaffold_lib.so
-rw-rw-r-- libonnxruntime.so   (real file, staged by scripts/stage-spine-android-assets.sh)
```

- All of {NDK sysroot file, jniLibs link target, `merged_jni_libs/…/libc++_shared.so`,
  `merged_native_libs/…/libc++_shared.so`, `stripped_native_libs/…/libc++_shared.so`}
  are 9,236,352 bytes, SHA-256 `ab4e6c71…47910f2`.
- The Rust `.so` does `NEEDED libc++_shared.so` (verified with NDK `llvm-readelf -d`;
  also needs libdl/libandroid/liblog/libOpenSLES/libm/libc), which is what triggers
  the extra symlink.
- `force_symlink` recreates/overwrites on every build, so **any manual swap of the
  symlink target is lost** at the next `./scripts/android-build.sh`. The jniLibs
  dir is gitignored (`.gitignore:65`, `app/.gitignore:2`); nothing in the repo
  writes `libc++_shared.so`.

## 2. Why `stripReleaseDebugSymbols` leaves it untouched

Two independent silent-copy paths exist in AGP's `StripDebugSymbolsTask`
(`--strip-unneeded -o <out> <in>` is the strip command when it runs):

1. **Exclude match → copy, no warning.** Task inputs populated from the DSL's
   `packaging.jniLibs.keepDebugSymbols` (legacy `doNotStrip`). Matching files are
   copied verbatim; this path logs nothing.
2. **Strip tool not found → copy, with warning** ("Unable to strip the following
   libraries, packaging them as they are: …"). `SymbolStripExecutableFinder`
   returns an empty map when AGP has no configured NDK platform.

For this project, path 1 is the active cause:

- Template block, `src-tauri/gen/android/app/build.gradle.kts:65-70`, inside
  `buildTypes { getByName("debug") { … } }`:
  `jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")` (+ armeabi-v7a/x86/x86_64).
- AGP 9.3.1 API check (local jar, `javap` on
  `~/.gradle/caches/…/gradle-api-9.3.1.jar`): `com.android.build.api.dsl.BuildType`
  and `ApplicationBuildType` have **no `getPackaging()`**; `ApplicationExtension`
  does. So inside the debug lambda, `packaging {}` resolves to the outer
  `android {}` receiver and the set is global to all variants.
- Configure-only dump on this exact project (AGP 9.3.1, sibling tree,
  init-script printing task properties at graph-ready, `--dry-run`):

  ```
  SPIKE_TASK=:app:stripUniversalReleaseDebugSymbols
  SPIKE_PROP keepDebugSymbols=[*/arm64-v8a/*.so, */armeabi-v7a/*.so, */x86/*.so, */x86_64/*.so]
  ```

  (Same value on the debug task — as intended there.)
- `*/arm64-v8a/*.so` matches `lib/arm64-v8a/libc++_shared.so`, so release copies
  it (and the Rust `.so` and ORT) byte-for-byte. The other two libs hide the bug:
  the Rust `.so` is already cargo-stripped (`strip = true`, report F3) and the
  AAR's ORT arrives pre-stripped, so only libc++ (NDK sysroot file carrying
  `.debug_*` ≈ 7.5 MB, `.symtab` 233 KB) shows the symptom.
- This is upstream Tauri issue **tauri-apps/tauri#15884** (template
  `app/build.gradle.kts` in both tauri-cli and cargo-mobile2 templates; verified
  there on AGP 8.11, evidently still true on 9.3.1 per the dump above).

Path 2 (latent, upstream **tauri-apps/tauri#16173**): AGP ignores `NDK_HOME` /
`ANDROID_NDK_HOME`; it uses `ndkPath`, `ndk.dir` in `local.properties` (this
project has none), or `$ANDROID_HOME/ndk/<AGP default>`. AGP 9.3.1's default is
28.2.13676358 (#16173), which is exactly what's installed here
(`scripts/android-env.sh:19`, `docs/build.md:75`, CI `check.yml:110`), and
`android-build.sh` sources that env before Gradle. So the strip tool
(`…/ndk/28.2.13676358/…/bin/llvm-strip`) **is** found on this host/CI. On a
machine with only a non-default NDK installed, path 2 would copy too — pinning
the path (below) removes that fragility. Note #16173's "each bug alone stops the
strip" applies to their non-default-NDK repro; here only bug 1 bites.

Measurement (copies in `/tmp/opencode/spike2/`, NDK 28.2 `llvm-strip`):

| File | Raw | zlib-9 |
|---|---|---|
| NDK `libc++_shared.so` (as shipped) | 9,236,352 | 2,280,206 |
| `llvm-strip --strip-unneeded` (AGP's mode) | **1,253,544** | 394,342 |
| `llvm-strip --strip-all` (audit's copy) | 1,253,080 | 394,067 |

Saving ≈ 1.89 MB compressed either way. Also measured: `--strip-unneeded` on the
Rust `.so` = −8 bytes; on ORT = −8 bytes (compressed size unchanged). The ORT
8 bytes matter for pins, see §3.

## 3. The durable mechanism (Phase 1 A2)

**Hook: delete the mis-scoped `keepDebugSymbols` block so AGP's existing strip
task does the work.** Task chain (flavor `universal`):
`rustBuildArm64Release → mergeUniversalReleaseJniLibFolders → mergeUniversalReleaseNativeLibs → stripUniversalReleaseDebugSymbols → package…`.
Note merge *follows* the symlink (merged output is a regular 9,236,352-byte file,
§1), so the strip task's input is a real file — stripping happens after merge,
before packaging, which is exactly where it needs to be. There is no
`strippedNativeLibs` DSL in AGP 9.3 (`JniLibsPackaging` = excludes /
keepDebugSymbols / pickFirsts / testOnly / useLegacyPackaging only);
`stripped_native_libs/` is just the intermediate dir name.

Survival: `./scripts/android-build.sh:81-82` re-applies
`scripts/android-patch.sh apply` → `scripts/android-patches/apply.py` before
every build, and `./scripts/check.sh:187` runs `android-patch.sh check` as a
gate. So the edit must live in `apply.py` (source of truth), with the generated
file updated by running the applier — gen/ alone is lost on `tauri android init`
regeneration (apply.py docstring, lines 2-13).

### Exact changes

1. **`scripts/android-patches/apply.py`, `patch_build_gradle()` (lines 219-269)** —
   add, in the existing substring-guard style:
   - a `MISSCOPED_KEEP_DEBUG_SYMBOLS` constant holding the exact 6-line block
     (gen lines 65-70) and: `if MISSCOPED_KEEP_DEBUG_SYMBOLS in text: text = text.replace(MISSCOPED_KEEP_DEBUG_SYMBOLS, "", 1)`;
   - extend the existing `PACKAGING` constant (lines 68-78; applied at 251-252)
     with a correctly-scoped, global exemption for ORT only:
     `keepDebugSymbols.add("**/libonnxruntime.so")` inside `jniLibs { }`, with the
     comment that the ORT pin (below) requires byte-identical packaging and
     AGP-stripping it gains 0 compressed bytes. For trees where `PACKAGING` was
     already inserted without the line, guard on
     `'keepDebugSymbols.add("**/libonnxruntime.so")' not in text` and splice
     after `useLegacyPackaging = true`;
   - update the `write_text` detail string (lines 264-269) to mention it;
   - *(recommended)* NDK pinning in the `SIGNING_PRELUDE` style (lines 34-54):
     top-level vals reading `$NDK_HOME/source.properties` → `Pkg.Revision`, then
     inside `android {}`: `ndkPath = …; ndkVersion = …`, only when `NDK_HOME`
     is set and readable (no-op for Android Studio sync). This is #16173's fix.
2. **`src-tauri/gen/android/app/build.gradle.kts`** (tracked) — produced by
   `./scripts/android-patch.sh apply`: delete lines 65-70; the `packaging` block
   at lines 87-96 gains the ORT keep line. Commit both files together;
   `android-patch.sh check` must pass clean.
3. **`docs/build.md`** — §2 table (after line 145) and the re-apply list
   (~line 359): add the strip fix + ORT exemption. Header comment in apply.py
   PACKAGING too.
4. **Optional regression assert in `scripts/android-build.sh`** after the
   existing APK checks (lines 110-142): fail if `unzip -lv` shows
   `lib/arm64-v8a/libc++_shared.so` compressed > ~500 KB, or assert the
   stripped intermediate size. Cheap and catches template-regen regressions
   even if the patch check is bypassed.

Why the ORT exemption: `scripts/release-check.sh:232-244` hashes the APK's
`lib/arm64-v8a/libonnxruntime.so` and expects the AAR pin `cdb41e8b…`
(stage script `MANIFEST_SHA256`, `spine_assets.rs:76-80` `ORT_DYLIB`).
AGP-stripping ORT changes it (−8 raw bytes, SHA `580c8a2e…` with NDK 28.2's
stripper) for zero compressed gain. Runtime itself only checks `is_file()`
for the nativeLibraryDir copy (`spine_assets.rs:336-341`), so this is a
release-gate pin, not a runtime break — but keeping the pin byte-stable is
free. (If Phase 1 prefers, the alternative is updating release-check's
expected APK-side ORT hash to the stripped value; that couples the pin to the
stripper version. Not recommended.)

Optional, not recommended for Phase 1: restoring debug-only keeps via the
variant API (`androidComponents { onVariants(selector().withBuildType("debug")) { variant.packaging.jniLibs.keepDebugSymbols.add(…) } }`,
the #15884 suggested fix) to preserve LLDB symbol intent. The project has no
emulator/LLDB workflow; debug builds stripping symtabs is acceptable
(`--strip-unneeded` keeps `.debug_*` anyway). Add only if someone actually
debuggable-builds natively.

### Rejected alternatives

- **Custom copy/strip Gradle task before merge** (e.g. wired after
  `rustBuildArm64Release`, before `mergeUniversalReleaseJniLibFolders`,
  replacing the symlink with a stripped copy in `src/main/jniLibs`): would
  work, but reinvents AGP badly — flavor-specific task names from
  `RustPlugin.kt`, debug+release variants, Gradle up-to-date/cache semantics
  around a symlink whose target content changes, and a gitignored generated
  file that must be recreated every build. The post-merge strip task already
  receives a regular file; pre-merge stripping adds risk for identical output.
- **Manual symlink→stripped-copy swap before building:** overwritten by
  cargo-mobile2's `force_symlink` on every build (§1).
- **Stripping the NDK sysroot file in place:** shared/toolchain file; never.
- **`packaging.jniLibs.useLegacyPackaging`:** unrelated to stripping — it
  controls APK compression/extraction (already `true` via apply.py:68-78,
  required for ORT `dlopen` from `nativeLibraryDir`). Changing it strips nothing.

## 4. Verification (Phase 1, after implementing)

1. `./scripts/android-patch.sh check` clean; `./scripts/check.sh` gate.
2. `./scripts/android-build.sh` (signed release). Build log must **not** contain
   `Unable to strip the following libraries` (that warning = path 2, NDK finder
   failed — fix the ndkPath pin, not the globs).
3. Stripped intermediate (the handoff's criterion, corrected for AGP's mode):
   `stat -c %s app/build/intermediates/stripped_native_libs/universalRelease/stripUniversalReleaseDebugSymbols/out/lib/arm64-v8a/libc++_shared.so`
   == **1,253,544** (SHA-256 `cd617628…` with NDK 28.2 stripper), while
   `merged_native_libs/…/libc++_shared.so` stays 9,236,352. (1,253,080 is the
   `--strip-all` number; do not assert it against AGP output.)
4. Final APK: `unzip -lv <apk> | grep libc++_shared` compressed ≈ 394 KB
   (vs 2.30 MB today); `lib/arm64-v8a/libonnxruntime.so` SHA-256 still
   `cdb41e8b…dcb1bb` (ORT exemption); `extractNativeLibs=true` unchanged.
5. `scripts/release-check.sh` passes (ORT pin above is the tripwire).
6. Device launch per `docs/device-checklist.md` — stripped libc++ is what
   normal apps ship; risk low, but it's the real proof.

## 5. Sources

- This repo: `RustPlugin.kt:28-82`, `BuildTask.kt:54-73`,
  `app/build.gradle.kts:59-96,117-119,134`, `scripts/android-patches/apply.py:34-78,219-269`,
  `scripts/android-build.sh:81-90,110-142`, `scripts/check.sh:187`,
  `spine_assets.rs:76-80,336-341`, `release-check.sh:232-244`, `docs/build.md:145,359`.
- Sibling-tree artifacts: jniLibs symlinks, `merged_*`/`stripped_native_libs`
  intermediates (hashes/sizes §1), AGP 9.3.1 `gradle-api` jar `javap`,
  configure-only `--dry-run` task-property dump (§2).
- Upstream: cargo-mobile2 `src/android/{target,jnilibs,ndk}.rs`
  (`symlink_libs`, `symlink_lib`, `libcxx_shared_path`), tauri-cli
  `android_studio_script.rs`; AGP `StripDebugSymbolsTask` /
  `SymbolStripExecutableFinder` (googlesource `platform/tools/base`);
  tauri-apps/tauri#15884 (mis-scoped keepDebugSymbols), #16173 (NDK path).
