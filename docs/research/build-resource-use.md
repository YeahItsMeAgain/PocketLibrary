# Build, test and APK resource use

Measured 2026-11-28 on this checkout: 6 vCPU, 24 GiB, swap already full.
Another agent ran the verification gate for part of the window; load is noted
where it matters.

**Status:** recommendations 1 and 2 below are applied: each crate's
`[profile.dev]` sets `debug = "line-tables-only"`, so a bare `cargo test` stops
paying for full DWARF, and `scripts/check.sh` gives each group a share of the
cores. The workspace question (3) is open: it changes `panic`/`lto` semantics
and therefore needs a release decision, not a build tweak.

## 1. What this repo does today

Three manifests, no workspace: `core/`, `spine/` and `src-tauri/` each own a
lockfile and a `target/`. No manifest declares `[profile.dev]`, so all three use
Cargo's defaults: `opt-level = 0`, `debug = true` (full DWARF),
`incremental = true`, 256 codegen units. Release profiles apply only when the
crate is the root: `src-tauri` fat LTO / 1 CGU / `strip` / `panic = unwind`;
`spine` thin LTO / 1 CGU / `panic = abort`; `core` Cargo defaults.

Graphs: `core` 267 crates, `spine` 57, `src-tauri` 466. All 267 of core's crates
are also in `src-tauri`; 40 of spine's 57 are in core.

| Path | Size |
|---|---|
| `core/target` | 8.5 GB (5.2 GB is 22 artifacts over 50 MB) |
| `spine/target` | 8.3 GB (the same core test binaries are here too) |
| `src-tauri/target` | 21 GB (13 GB `aarch64-linux-android`) |
| `node_modules` | 186 MB |
| whole checkout | 43 GB (88% build output) |

Core's 17 integration-test files each become a ~300 MB binary (18 test
binaries with the lib test), each statically linking the whole graph with full
debuginfo. `btls-sys` (BoringSSL, via `wreq`) leaves 120–160 MB of C++ objects
in every target dir that builds it.

| Stage | Wall | Peak RSS (group) | Where it goes |
|---|---|---|---|
| `cargo test -p core`, 6 stale crates incl. `btls-sys` | 333 s\* | 8,123 MiB | ~275 s compiling/relinking 18 binaries (`rust-lld` alone peaked at 1,364 MiB), 57 s testing |
| `cargo test -p core`, fully warm | 58.4 s | 293 MiB | 56.6 s inside 18 binaries, run one after another |
| `cargo build -p spine`, warm | 0.7 s | 27 MiB | no-op |
| `npx tsc --noEmit` | 5.0 s | 490 MiB | 398 MiB in one Node process |
| `npm run build` (`tsc && vite build`) | 5.7 s | 489 MiB | ~5 s `tsc`, ~0.7 s Vite |
| one Playwright spec, `--workers=1` | 12.1 s | 436 MiB | preview server reused, so no rebuild |
| release APK | not rebuilt (>3 min budget) | — | existing artifact 68.2 MB |

\* taken above load 8 (external load passed 20); the peak RSS in that row is
unaffected by contention.

## 2. Where the cost actually is

1. **Debuginfo in every dev artifact.** The dev profile is untouched, so each
   test binary carries DWARF for the whole graph: 22 artifacts over 50 MB, 5.2
   GB. Any dependency change relinks all 18, at 1.36 GiB in `rust-lld` each
   time. The Android debug `.so` proves the ratio: 168,607,040 bytes debug vs
   32,178,000 bytes release-stripped.
2. **`btls-sys`/BoringSSL.** One lockfile change re-ran it; that plus five
   dependants and the relinks was ~275 s of the 333 s run. It is built
   separately in `core/target`, `src-tauri/target` and `aarch64-linux-android`.
3. **Three dependency graphs.** 267 crates compile at least twice, 40 of them
   three times. The 43 GB checkout is the receipt.
4. **Unbounded parallelism.** `check.sh` starts web, core and spine groups
   together and each Cargo invocation takes all 6 jobs. One group alone peaked
   at 8.1 GiB, so three are designed to exceed this host. Load hit 32; the
   15-minute average sat at 22–23.
5. **Duplicated frontend.** Three `tsc` runs and two Vite builds per gate
   (`tsc --noEmit`, `npm run build`, then Playwright's preview `webServer`
   rebuilding again), plus two `sync:pdfjs` copies: ~10 s measured.
6. **Playwright workers.** Four workers by default on an already-saturated
   host. A single-worker run cost 436 MiB, so four are est. 1.2–1.7 GiB.

## 3. What comparable projects do

**Dev builds without debuginfo.** Cargo documents `debug = 0` /
`"line-tables-only"` and `split-debuginfo`, and that `debug = true` is the dev
default ([profiles](https://doc.rust-lang.org/cargo/reference/profiles.html#debug)).
rustc defines the levels and warns that stripping symbols damages backtraces and
profiling ([debuginfo](https://doc.rust-lang.org/rustc/codegen-options/index.html#debuginfo),
[strip](https://doc.rust-lang.org/rustc/codegen-options/index.html#strip)).
`debug = 0` is the usual day-to-day trade: no variable inspection, less
file/line detail; `line-tables-only` keeps file:line. Tauri's size guide asks
for `incremental = true` in dev and `strip = true` in release, and does not
change dev debuginfo (<https://v2.tauri.app/concept/size/>). Nothing shipped
would change here.

**One workspace.** A workspace gives members one lockfile, one `target/`, and
profiles from the root manifest
([workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)). That
is the 267-crate duplication. The catch: `panic` and `lto` cannot differ per
member, so spine's `abort`/thin LTO and the shell's `unwind`/fat LTO must be
reconciled — a release change, not a build-only one. Sharing
`CARGO_TARGET_DIR` is cheaper, but separate lockfiles/features still duplicate
artifacts, and `.d` files hold absolute paths
([build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html#dep-info-files)).

**Shared compilation cache.** `sccache` wraps rustc via `RUSTC_WRAPPER`, caches
locally or remotely, and Cargo's book recommends it for sharing dependencies
across workspaces ([sccache](https://github.com/mozilla/sccache#usage),
[Cargo](https://doc.rust-lang.org/cargo/reference/build-cache.html#shared-cache)).
It cannot cache crates that link (`bin`, `dylib`, `cdylib`, proc-macros) or,
by default, incremental crates, and it errors under `CARGO_INCREMENTAL=1`
([caveats](https://github.com/mozilla/sccache#known-caveats)). It would not
help the final links, where this repo waits.

**Faster linkers.** mold reports 4.9× faster than LLVM lld at the median
(August 2026), e.g. a Chromium debug link in 1.65 s vs 16.64 s, and documents
the Rust recipe `-C link-arg=-fuse-ld=/path/to/mold`
([mold](https://github.com/rui314/mold#benchmark),
[link-arg](https://doc.rust-lang.org/rustc/codegen-options/index.html#link-arg)).
rustc already tries `-fuse-ld=lld` on this target
([linker-features](https://doc.rust-lang.org/rustc/codegen-options/index.html#linker-features)).
Host-only; Android links with the NDK driver.

**Test runner.** nextest runs each test in its own process, in parallel, after
a `cargo test --no-run` list phase, and claims up to 3× over `cargo test` —
which runs binaries serially ([how it works](https://nexte.st/docs/design/how-it-works/),
[nextest](https://nexte.st/)). 18 heavy binaries is exactly that long pole;
doctests still need `cargo test --doc`.

**Playwright.** Test files run in parallel worker processes, each with its own
browser; `fullyParallel`, `--shard` and a GitHub Actions matrix + blob-report
merge are documented
([parallelism](https://playwright.dev/docs/test-parallel),
[sharding](https://playwright.dev/docs/test-sharding)). `reuseExistingServer`
reuses a server already on the port and is "commonly set to
`!process.env.CI`" ([webServer](https://playwright.dev/docs/test-webserver)).
Trace modes decide what is kept; `on-first-retry` records only the retry
([recording](https://playwright.dev/docs/test-use-options#recording-options)).
This config already uses `on-first-retry` and `screenshot: off`, and reuses
the preview server locally.

**Android/Gradle.** The tracked `gradle.properties` already enables the build
cache, configuration cache and `org.gradle.parallel` — the recommended levers
([Gradle](https://docs.gradle.org/current/userguide/performance.html),
[Android](https://developer.android.com/build/optimize-your-build#use-the-configuration-cache)).
`-Xmx2048m` is the template value; Android suggests 4–8 GB only when GC
exceeds 15% of build time. `android-build-fast.sh`'s Gradle block is thus a
no-op. R8 is for release only — "you probably don't want to enable it for tests or
libraries" ([shrink code](https://developer.android.com/build/shrink-code)) —
so `isMinifyEnabled = false` in debug is correct.

**CI caching.** `Swatinem/rust-cache` caches `~/.cargo` plus `./target`
dependency artifacts, keys on job id, toolchain and manifests, drops
incremental artifacts and sets `CARGO_INCREMENTAL=0`
([README](https://github.com/Swatinem/rust-cache#cache-details)). GitHub allows
10 GB per repo, evicting entries unused for 7 days
([limits](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#usage-limits-and-eviction-policy)).
The workflow caches `core`+`spine` for the fast job and `src-tauri` only for
the manual APK job, which matches each job's work.

## 4. Recommendations, ranked

| # | Change | Effect | Effort | Risk | Reversible |
|---|---|---|---|---|---|
| 1 | `[profile.dev] debug = "line-tables-only"` (or `0`) in all three manifests | ~300 MB binaries → est. 60–90 MB; 5.2 GB → est. 1.5 GB; much less for `rust-lld` to write. Basis: DWARF dominates debug binaries; measured 5.2× debug/release `.so` ratio. | S | Backtraces lose variables; shipped artefact unchanged | Yes |
| 2 | `CARGO_BUILD_JOBS=3` per group; `PLAYWRIGHT_WORKERS=2` on ≤8 cores | One group measured 8.1 GiB; three at 6 jobs can ask ~24 GiB. Keeps the gate in RAM and may be faster without swap thrash. | S | Slower on a large runner unless sized from `nproc` | Yes |
| 3 | Build the frontend once: drop `tsc --noEmit`, let Playwright reuse the existing `dist/` build | Removes 2 of 3 type-checks and 1 of 2 Vite builds: ~10 s/gate locally, more on 4 cores. | S | Stale `dist/` risk; needs a guard | Yes |
| 4 | One Cargo workspace | One `target/`: est. 10–15 GB less disk, 267 crates compiled once, `btls-sys` once per target. Basis: graph overlap 267/267, 40/57. | M | **Unifies release profiles** (`panic`, `lto`); pin the shell's values | Yes, but a build-contract change |
| 5 | `cargo nextest` for core and spine | 18 serial binaries (56.6 s of 58.4 s warm) → est. 25–40 s. | S | RAM rises (~229 MiB/test binary); doctests need `cargo test --doc` | Yes |
| 6 | mold for host links | Shortens the link half of the 275 s rebuild; expect less than 4.9× because rustc already uses lld. | S | Host-only toolchain; not used for Android | Yes |
| 7 | Keep the `--debug` APK for CI content checks only, never for timing | The documented 286 MiB is symbols, not app size (release 68.2 MB). | XS | None | n/a |
| 8 | `sccache` | Helps only after #1 with dependency `incremental = false`; not the final links. | M | Errors under `CARGO_INCREMENTAL=1` | Yes |

Effort: XS < 15 min, S < 1 h, M < half a day. Effect estimates are marked where
they are extrapolations, not measurements.

## 5. What not to do here

- **Do not change `[profile.release]`.** `src-tauri` keeps `panic = "unwind"`
  deliberately (`catch_unwind` around missing `ndk-context`); `strip`, fat LTO
  and 1 CGU are the shipped artefact. A workspace must preserve them exactly.
- **Do not shrink the debug APK** by minifying or compressing native libs: the
  documented 286 MiB is debuginfo plus `useLegacyPackaging = true`, which `dlopen` of
  `libonnxruntime.so` needs.
- **Do not touch signing, the ONNX Runtime AAR or the staged spine models.**
  They are release contract, not build cost.
- **Do not set `panic = "abort"` for tests or the shell.** Tests need
  unwinding; the shell catches panics.
- **Do not ship `android-build-fast.sh` output.** It keeps release signing and
  package id but swaps in `opt-level 2`, no LTO, 16 CGUs, so the APK looks
  shippable and is not the production build.
