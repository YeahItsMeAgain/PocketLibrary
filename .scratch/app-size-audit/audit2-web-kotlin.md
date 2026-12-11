# Audit 2 — Web bundle + Kotlin/dex contribution to the ~35.2 MB APK

Date: 2026-12-11. Read-only; no code changed, no builds run. Companion to
`.scratch/app-size-audit/report.md` (the 148 MB audit, whose packs have since
shipped — the current APK carries no model bundles, per ADR 0016 /
`docs/build.md` §3). Sizes are decimal MB unless marked. "Compressed in APK"
for web items = per-file gzip-9 sum measured on `dist/` (the files are
embedded inside the Rust `.so`, which is deflated as one ELF, so the split
inside the `.so` is an estimate — flagged where used).

**Identity of the sample.** Worktree
`/mnt/ssd2/Projects/PocketLibrary-app-size-audit-web`, branch `audit/web`,
HEAD `1beef217c2e323bc76c7de4f20db0758b19fef60` (confirmed via
`git rev-parse HEAD`). APK:
`src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk`
= **35,166,999 bytes (35.17 MB / 33.54 MiB)**, 764 entries, compressed-payload
sum 35.07 MB. Web build output measured at
`/mnt/ssd2/Projects/PocketLibrary-app-size/dist` (built 2026-12-11 19:09,
`package.json` version 0.4.4 in both worktrees; not regenerated here).

**APK context (compressed, ZIP listing):**

| Entry | Compressed | Raw | Share of APK file |
|---|---|---|---|
| `lib/arm64-v8a/libpocketlibrary_scaffold_lib.so` | 17.94 MB | 38.22 MB | 51.0% |
| `lib/arm64-v8a/libonnxruntime.so` | 13.74 MB | 36.31 MB | 39.1% |
| `classes.dex` | 1.55 MB | 3.12 MB | 4.4% |
| `res/` (680 entries) + `resources.arsc` | 0.71 + 0.69 MB | 0.96 + 0.69 MB | 4.0% |
| `lib/arm64-v8a/libc++_shared.so` | 0.40 MB | 1.25 MB | 1.1% |
| everything else (META-INF, kotlin builtins, manifest, assets/) | ~0.03 MB | — | 0.1% |

So on this side of the app: **web ≈ 3.05 MB (inside the Rust `.so`, §1),
Kotlin/dex 1.55 MB (§2), resources 1.40 MB (§3)** — together ~6.0 MB of the
35.17 MB, and most of that is already compressed/minified. Both native-libs
and the model packs are other lanes' territory.

## 1. Web bundle anatomy

`dist/` = **239 files, 7.240 MB raw, 3.050 MB summed per-file gzip-9**
(measured with `gzip -9` per file over the whole tree). Ranked groups:

| Group | Files | Raw | gzip-9 sum |
|---|---|---|---|
| pdf.js support: `cmaps/` | 169 | 1.168 MB | 0.980 MB |
| pdf.js support: `wasm/` | 15 | 1.388 MB | 0.507 MB |
| pdf.js support: `standard_fonts/` | 16 | 0.798 MB | 0.545 MB |
| `assets/pdf.worker-*.mjs` | 1 | 2.249 MB | 0.478 MB |
| `assets/*.js` (23 chunks incl. PdfReader) | 23 | 1.367 MB | 0.421 MB |
| `assets/*.css` | 4 | 0.183 MB | 0.037 MB |
| reader fonts `*.woff2` | 3 | 0.064 MB | 0.064 MB |
| `test-assets/` (sample epub/pdf) | 4 | 0.008 MB | 0.006 MB |
| root (`index.html`, `tauri.svg`, `vite.svg`) | 3 | 0.005 MB | 0.003 MB |
| `assets/noise-*.webp` | 1 | 0.009 MB | 0.009 MB |

Top individual files (raw / gzip-9): `pdf.worker-CORpI1nH.mjs` 2.249/0.478 MB;
`index-CNpc86Iv.js` 0.551/0.169; `pdfjs/wasm/quickjs-eval.wasm`
0.469/0.217; `PdfReader-ZdM_TGNF.js` 0.458/0.136; `openjpeg_nowasm_fallback.js`
0.338/0.090; `openjpeg.wasm` 0.221/0.071; `index-*.css` 0.167/0.033;
LiberationSans TTFs 0.124–0.162 raw each (0.083–0.098 gzip). Largest cmaps are
~0.05 MB raw / ~0.045 gzip each (UniCNS/UniGB/UniJIS families).

**pdf.js total (re-measured):** support payload (cmaps + standard fonts +
wasm) = **3.354 MB raw / 2.032 MB gzip** — byte-for-byte the same totals as
report.md F6 measured on the old APK (3.35 / 2.03), so the earlier rejection
of trimming stands unchanged on current numbers. Including the worker and
the PdfReader viewer chunk, pdf.js is **6.06 MB raw / 2.65 MB gzip = 87% of
the entire web gzip payload**. Sub-parts of the support payload: cmaps
0.980 MB gzip (by language family: Japan/JIS 0.338, GB/Simplified-Chinese
0.244, CNS/Taiwan-HK 0.234, Korea/KS 0.129, other 0.034); standard fonts
0.545 (LiberationSans TTFs 0.355 of it, Foxit `.pfb` 0.172, license texts
0.009); wasm 0.507 (quickjs-eval 0.217, openjpeg 0.071 + fallback JS 0.090,
jbig2 0.041 + fallback 0.042, qcms 0.035, licenses ~0.011). How it ships:
`scripts/sync-pdfjs-assets.mjs` copies `cmaps/standard_fonts/wasm` from
`node_modules/pdfjs-dist` (pinned `6.5.438`) into `public/pdfjs/` on every
build (`prebuild`/`predev`); Vite copies `public/` to `dist/`; at runtime
`src/reader/pdf.ts:24-27` points pdf.js at `/pdfjs/cmaps/`,
`/pdfjs/standard_fonts/`, `/pdfjs/wasm/` with `cMapPacked: true`, and pdf.js
fetches individual files lazily per document (a cmap only for CJK/CID fonts,
a standard font only when the PDF doesn't embed one, a wasm decoder only for
JBIG2/JPEG2000/colour-profile content). The worker is a Vite `?url` asset
(`pdf.ts:16`), code-split and loaded only when a PDF is opened; the
PdfReader chunk likewise loads on demand. Lazy at runtime, but all inside
the APK.

**Embedded vs APK assets:** Tauri embeds `dist/` once into the Rust binary
(`frontendDist: "../dist"` in `tauri.conf.json`). Verified on the APK ZIP
listing: **zero** `.js`/`.mjs`/`.css`/`.html`/`.bcmap`/`.woff*`/`pdfjs`
entries in the APK outside the `.so`. The `public/` → `dist/` copy is a
build-tree duplication only, not APK weight. Web's contribution to the APK
is therefore the web share of `libpocketlibrary_scaffold_lib.so`'s
17.94 MB compressed size: per-file gzip sum says **≈3.05 MB (~17% of the
`.so` compressed, ~8.7% of the APK file)** — estimate, since the `.so` is
deflated as a whole.

**Other checks:**

- **Sourcemaps:** none. Zero `.map` files in `dist/`; `vite.config.ts` sets
  no `build.sourcemap` (Vite prod default is off). Nothing to strip.
- **Duplicated/heavy JS deps:** none found. `package.json` runtime deps are
  only `@tauri-apps/api`, `@tauri-apps/plugin-opener`, `pdfjs-dist` (pinned),
  `react`/`react-dom` ^19.1, `tauri-plugin-android-fs-api`. No
  moment/lodash-class dependency exists to grep for (absent from
  `package.json` and from every `src/` import). React-dom appears once, in
  the main `index` chunk (0.551 MB raw / 0.169 gzip, shared with the app
  shell); the separate `jsx-runtime-*.js` (8.9 KB raw) is Vite's shared
  runtime chunk, not a second React. The tree is already aggressively
  code-split: 23 JS chunks, with the reader chunks lazy
  (`PdfReader` 0.458 MB raw, `EpubReader` 0.076, `SearchView`, `zip`, …).
  App JS excluding the two pdf.js code chunks = 0.909 MB raw / 0.284 MB gzip.
- **Fonts:** reader fonts are 3 subset woff2 (`EBGaramond`, `Literata`,
  `SourceSerif4`, ~20–24 KB each, 0.064 MB total, incompressible — already
  subset-sized). The only other fonts in `dist/` are pdf.js's standard
  fonts (accounted above). No `.ttf` anywhere else in `dist/`.
- **Images/icons:** `noise-*.webp` 9 KB; `vite.svg`/`tauri.svg` ~4 KB total
  (template leftovers in `dist/` root, trivial). No image pack exists.
- **`test-assets/`** (8.4 KB raw / 6 KB gzip, from `public/test-assets/`)
  rides into the embedded bundle via Vite's `public/` copy. Excluding it
  from production builds is possible but saves ~0.006 MB — listed in the
  table for completeness, not recommended as a ticket.

## 2. Kotlin / dex

**Single dex:** `classes.dex` only (no `classes2.dex`), **1.552 MB
compressed / 3.117 MB raw** (ZIP listing). 3,086 class defs, 16,761 strings.

**R8 / shrink: ON — the "if off" finding does not apply here.**
`src-tauri/gen/android/app/build.gradle.kts:83-96` sets release
`optimization { enable = true }` (AGP 9.3.1 DSL: R8 minify/optimize +
resource shrinking) with the `**/*.pro` files wired in
(`proguard-rules.pro` is still the commented template;
`proguard-tauri.pro` keeps `TauriActivity.getPluginManager()`). Corroborated
in the build tree of the main worktree:
`app/build/outputs/mapping/universalRelease/` contains `mapping.txt`,
`seeds.txt`, `usage.txt`, `resources.txt` (4,967 reachable-resource lines)
and `intermediates/shrunk_resources_*` exist. `usage.txt` shows **51,541
removed class/member/field entries** — largest removed groups:
`com.google.android.*` 8,717, `com.fasterxml.jackson` 5,793,
`com.google.common` 3,889, `androidx.media3.exoplayer` 3,812,
`media3.session` 2,399, `media3.common` 2,132. Debug is
`isMinifyEnabled = false`, as expected. Estimated additional dex saving from
minification: **0 — already spent** (same conclusion as report.md F8).

**Declared dependencies** (`app/build.gradle.kts:133-144`; there is no
version catalog — `gradle/libs.versions.toml` does not exist, versions are
inline; root `build.gradle.kts` only pins AGP 9.3.1 / Kotlin 2.2.10
classpaths):

```
androidx.webkit:webkit:1.14.0
androidx.appcompat:appcompat:1.7.1
androidx.activity:activity-ktx:1.10.1
com.google.android.material:material:1.12.0
androidx.lifecycle:lifecycle-process:2.10.0
androidx.media3:media3-exoplayer:1.11.1
androidx.media3:media3-session:1.11.1
(+ junit/espresso test-only)
```

`app/tauri.build.gradle.kts` (Tauri-generated, in the main worktree) adds
`lifecycle-process` again (duplicate declaration, harmless) and the three
project deps `:tauri-android`, `:tauri-plugin-android-fs`,
`:tauri-plugin-opener`. Those crates' own `build.gradle.kts` files
(tauri 2.12.7, fs-api 30.2.0, opener 2.7.3 in the cargo registry) declare:
`core-ktx`, `appcompat`, **`material` 1.7.0**, `jackson-databind` +
`jackson-datatype-json-org` 2.15.3 (tauri-android); `core-ktx`, `appcompat`,
`material` (fs plugin); `core-ktx`, `jackson-databind`, `browser` 1.8.0
(opener). Gradle resolves the newest declared versions, so the app-level
`material:1.12.0` / `appcompat:1.7.1` win over the plugins' older pins.
**There is no coroutines dependency declared anywhere** — kotlinx-coroutines
arrives transitively (lifecycle/media3/tauri).

**What actually survives in the final dex** (R8 `mapping.txt` reversed over
the shipped dex's 3,086 class defs, 3,077 matched; byte share = summed
`code_item` instruction bytes per original package, total ≈1.92 MB of the
3.12 MB raw dex — the rest is string/type/method tables):

| Package (original) | Classes | Code-byte share | Est. compressed* |
|---|---|---|---|
| androidx.media3 (ExoPlayer + session) | 973 (31.5%) | 43.8% | ~0.68 MB |
| com.fasterxml.jackson (databind + json-org) | 623 (20.2%) | 21.4% | ~0.33 MB |
| androidx.appcompat | 217 (7.0%) | 8.7% | ~0.14 MB |
| androidx.core | 204 (6.6%) | 3.7% | ~0.06 MB |
| com.google.guava (transitive, media3) | 155 (5.0%) | 2.9% | ~0.05 MB |
| kotlinx.coroutines (transitive) | 104 (3.4%) | 2.5% | ~0.04 MB |
| app.pocketlibrary (own Kotlin, 17 files) | 92 (3.0%) | 1.9% | ~0.03 MB |
| kotlin stdlib | 119 (3.9%) | 1.9% | ~0.03 MB |
| com.google.android.material | 63 (2.0%) | 1.7% | ~0.03 MB |
| app.tauri + plugin runtime classes | ~152 (~5%) | ~3% | ~0.05 MB |
| androidx.webkit | 17 (0.6%) | 0.8% | ~0.01 MB |
| everything else (activity, lifecycle, fragment, …) | ~360 | ~5% | ~0.08 MB |

\* Estimate = class/code share × 1.552 MB dex compressed; compression is not
uniform across packages, so treat these as ±50% attributions, not savings
promises. Class counts measured directly from the dex via the mapping file.

**Used by our code?** (imports grepped over
`scripts/android-patches/overlay/.../app/pocketlibrary/*.kt` — 13 overlay
files — plus the gen-tree `Align*.kt`, which the overlay patch does not
replace):

- **media3-exoplayer + media3-session: genuinely used, heavily.** All of it
  concentrates in `AudioService.kt` / `AudioPlugin.kt` (ExoPlayer,
  MediaSessionService, MediaController, a custom `Mp3Extractor`-based
  extractors factory, `DefaultMediaSourceFactory`, Guava `ListenableFuture`).
  This is the audiobook playback service — a core feature, not template
  residue. R8 already removed ~10k media3 entries it could; what remains is
  referenced code. Not packable (it's code the app executes; there is no
  lawful "download the player later" for a foreground service), and removing
  it means rewriting audio playback on the framework `MediaPlayer` — out of
  scope for a size audit. Keep.
- **appcompat: used.** `AppCompatActivity` is the base type / cast target in
  `MainActivity.kt` (extends Tauri's activity, which extends AppCompat) and
  every plugin (`AudioPlugin`, `DownloadPlugin`, `PackPlugin`, `AlignPlugin`).
  Also forced by tauri-android/fs. Keep.
- **material: declared, never imported.** Zero `com.google.android.material`
  imports in overlay or gen Kotlin. Its only footprint is the theme parent
  `Theme.Material3.DayNight.NoActionBar` in the 4 overlay `themes.xml`
  files, 63 surviving classes (~0.03 MB est. code) and a share of the kept
  `res/` drawables (§3). But two of the three Tauri subprojects also declare
  material, so deleting the app-level declaration only downgrades
  1.12.0 → 1.7.0; removing material outright needs a theme rework
  (AppCompat/platform theme) plus checking TauriActivity's expectations.
  Bounded upside ≲0.1 MB compressed (estimate). Keep unless a theme cleanup
  happens for other reasons.
- **webkit (androidx.webkit:1.14.0): declared, never imported by app code**
  (only the framework `android.webkit.WebView` in `MainActivity.kt`). 17
  classes survive (~0.01 MB est.). Tauri-android 2.12.7 does not depend on
  androidx.webkit itself, so this declaration may be the sole reason those
  classes are seeded; but at ~10 KB compressed the saving is noise and
  WebViewAssetLoader-adjacent behaviour in the Tauri runtime is risky to
  disturb for it. Keep (or drop opportunistically with a device pass;
  expected saving rounds to zero).
- **activity-ktx**: `enableEdgeToEdge` in `MainActivity.kt` — used. Keep.
- **lifecycle-process**: used (started-state/foreground detection in the
  services; also Tauri's own dep). Keep.
- **jackson** (21.4% of surviving code bytes, second only to media3): not
  declared by the app at all — it is Tauri-android's JSON bridge
  (`JSObject` ↔ JSONObject), kept large because databind works by reflection
  and R8 must retain it. Removing it means forking the Tauri runtime. Keep.
- **Own Kotlin** is 92 classes / 1.9% of code bytes (~0.03 MB est.) — the
  17 Kotlin files (services, plugins, bridges) are not a size problem.

## 3. Resources

**`res/` = 680 entries, 0.713 MB compressed / 0.960 MB raw.** By type:
PNGs 0.530 MB stored uncompressed (`compress_type = 0`, raw = compressed);
XML drawables 0.183 MB compressed / 0.429 MB raw. `resources.arsc` adds
0.689 MB stored. **res/ + arsc total 1.40 MB compressed (4.0% of the APK).**

The large PNGs are **our own launcher icons**, not library residue (names
are R8/AAPT-obfuscated in the APK; densities identified via
`aapt2 dump resources`, sizes matched to source files): the adaptive-icon
foregrounds dominate — xxxhdpi foreground 158 KB in the APK (177,816 B
source), xxhdpi 101 KB (113,149 B), xhdpi 53 KB (58,718 B), then 44/33/27 KB
for the remaining density/variant files. All 15 mipmap PNGs in
`src-tauri/gen/android/app/src/main/res/mipmap-*/` total 648,547 B source
(foregrounds alone 404,837 B). Two measured source-level facts: (a) per
density, `ic_launcher.png` and `ic_launcher_round.png` are **byte-identical**
(md5-verified, all 5 densities) — if AAPT2 has not already deduplicated them
inside the APK (not verified), aliasing the round icon to the same drawable
would save one 122 KB-worth stored copy set; (b) shrink-resources is on
(§2), so the remaining ~0.18 MB of XML drawables are reachable from the
Material3/AppCompat themes, not dead weight that a config change reclaims —
report.md's "locale-shrinking could recover a few hundred KB at most" still
bounds this whole category.

**`assets/` remaining inventory (complete):** `assets/dexopt/baseline.prof`
(1,835 B), `assets/dexopt/baseline.profm` (296 B), `assets/tauri.conf.json`
(1,486 B compressed). Nothing else — no `assets/spine/`, `assets/align/` or
`assets/dictionary/` (asserted absent by the build script, ADR 0016 packs),
no `res/raw/` model/media files. Total assets ≈ 3.6 KB compressed.

## 4. Pack-out candidates on this side — honest verdicts

The asset-pack machinery from ADR 0016 now exists (content-addressed packs,
first-launch Assets page, foreground `PackService`), so "could the
first-launch gate fetch X" is a real question for the pdf.js payload — it
was not, when report.md F6 first rejected trimming. Re-measured against
current numbers, the verdict is still **keep**, for quantified reasons:

- **pdf.js support payload as a pack (cmaps 0.980 + standard fonts 0.545 +
  wasm 0.507 = 2.032 MB gzip-equiv, 5.8% of the APK):** the technically
  easiest pack candidate on the web side, because pdf.js already fetches
  these per-file on demand (`cMapUrl`/`standardFontDataUrl`/`wasmUrl`) — a
  pack fetched at first launch (or, better, on first PDF open that needs a
  cmap/font/decoder) would slot into those lazy seams. But: (1) the saving
  is 2.0 MB on a 35.2 MB APK whose remaining bulk is two native libraries;
  (2) serving downloaded files breaks the current serving model — pdf.ts
  builds URLs under the app origin (`/pdfjs/...`), which Tauri's asset
  protocol serves from the embedded `dist/`; pointing it at app-data files
  needs asset-protocol scope or a custom-protocol change plus path changes
  in `pdf.ts`, i.e. new code in the reader's hot path; (3) the cost is the
  same one named in F6, unchanged: a CJK or unembedded-font PDF opened
  offline on a fresh install (the exact sideload-from-USB scenario the
  hybrid option in report.md §3c exists for) renders with missing glyphs or
  blank text instead of merely lacking spine art. Per-language cmap packs
  (GB 0.244 / CNS 0.234 / JIS 0.338 / KS 0.129 MB gzip) shrink the download
  per user but multiply pack count and code paths for ≤0.34 MB each.
  **Verdict: keep bundled. Revisit only if the base APK target ever gets
  tight enough that 2 MB matters more than offline CJK PDFs.**
- **Trimming (subset LiberationSans, drop Foxit `.pfb`s, drop wasm fallbacks
  or `quickjs-eval`):** upper bounds are the group totals (fonts 0.545,
  wasm 0.507 MB gzip). Subsetting the four Liberation TTFs toward Latin
  would save at most ~0.2 MB gzip (estimate) and breaks the same
  unembedded-font PDFs the fonts exist for; the `.pfb` set and wasm
  decoders are the fallback path for scanned/image PDFs. **Reject, as F6.**
- **pdf.worker (0.478 MB gzip) and PdfReader chunk (0.136 MB):** version-
  locked code, not data. Packing them means executing downloaded code that
  must match the app version exactly, and the reader is unusable without
  them anyway. **Keep.**
- **Reader woff2 fonts (0.064 MB), CSS (0.037), noise webp (0.009),
  test-assets (0.006):** all trivial; test-assets is the only literally
  strippable item and it is 6 KB. **Keep** (stripping test-assets from prod
  `dist/` is optional hygiene, not a size move).
- **Kotlin side:** nothing packable. Dex code must ship with the app;
  media3 (the largest component) is the audiobook player, jackson is
  Tauri's JSON bridge, appcompat is the activity base class. The only
  declaration-level trims (material theme rework ≲0.1 MB est., webkit
  ~0.01 MB est.) are bounded noise with theme/runtime risk. **Keep all.**
- **Launcher icons:** the one measured duplication is `ic_launcher_round`
  == `ic_launcher` byte-identical per density (122 KB of source copies).
  If AAPT2 isn't already collapsing them, an alias saves ≲0.12 MB stored;
  PNG→WebP for the foregrounds might save ~0.1–0.2 MB (estimate, lifespan/
  launcher compatibility to verify). Both are polish, not strategy.
  **Optional strip, low value.**
- **R8/shrink:** already on (§2). **No action.**

Bottom line for this side: web 3.05 MB + dex 1.55 MB + res/arsc 1.40 MB ≈
6.0 MB of 35.17 MB, of which the only pack-shaped bytes are pdf.js's
2.03 MB support payload — explicitly priced and rejected above. The
remaining ~29 MB is the Rust `.so` (incl. the web share) and ONNX Runtime,
which are the other lanes' subjects.

## Ranked table

| # | Item | Compressed MB in APK | Action | Risk | Effort | Measured? |
|---|---|---|---|---|---|---|
| 1 | pdf.js support payload in `.so` (cmaps 0.980 + std fonts 0.545 + wasm 0.507) | 2.032 (gzip sum; est. inside `.so`) | keep bundled (pack rejected: offline CJK/unembedded-font PDFs, §4) | — (packing = medium) | — (pack = medium-high) | y (per-file gzip; in-.so split est.) |
| 2 | `classes.dex` — media3 share (43.8% of code bytes) | ~0.68 of 1.552 (est.) | keep (audiobook player; already R8-pruned) | — | — | y classes/code; compressed split est. |
| 3 | `res/` + `resources.arsc` (launcher PNGs 0.53 stored) | 1.402 | keep (shrink-resources already on); optional: dedupe round icons / WebP foregrounds ≲0.1–0.2 (est.) | low | trivial–small | y (APK listing + source md5) |
| 4 | pdf.js worker + PdfReader chunk in `.so` | 0.614 (gzip sum) | keep (version-locked code) | — | — | y |
| 5 | `classes.dex` — jackson share (21.4% code bytes) | ~0.33 of 1.552 (est.) | keep (Tauri runtime; not app-declared) | — | — | y classes/code; split est. |
| 6 | App JS/CSS/fonts in `.so` (excl. pdf.js code) | 0.389 gzip (JS 0.284 + CSS 0.037 + woff2 0.064 + misc) | keep (already code-split; no moment/lodash/Reacts dup) | — | — | y |
| 7 | `classes.dex` — appcompat/core/activity/lifecycle/coroutines/guava/stdlib/own | ~0.45 of 1.552 (est.) | keep (all used or forced by Tauri) | — | — | y classes/code; split est. |
| 8 | material 1.12.0 declaration (no imports; theme parent only) | ~0.03 code + part of res (est. total ≲0.1) | keep (plugins also declare it; removal = theme rework) | medium if removed | medium | y (imports/code share) |
| 9 | webkit 1.14.0 declaration (no imports) | ~0.01 (est.) | keep (saving rounds to zero) | low | trivial | y |
| 10 | `assets/` remnants (baseline profiles + tauri.conf.json) | 0.004 | keep | — | — | y |
| 11 | `test-assets/` in embedded `dist/` | 0.006 (gzip) | strip optional (6 KB; hygiene only) | low | trivial | y |
| 12 | Sourcemaps | 0 (absent from `dist/`) | — (already off) | — | — | y |

## Method / caveats

- APK anatomy: Python `zipfile` over the release APK (entry
  compressed/raw sizes, `compress_type`); dex package attribution by
  reversing R8 `mapping.txt` (main worktree `universalRelease` mapping,
  30 MB) over the shipped dex's class defs, with per-package code bytes
  summed from `code_item` instruction sizes (header approximated at 16 B,
  try/catch tables excluded — shares, not exact bytes).
- Web anatomy: per-file `gzip.compress(level=9)` sums over
  `/mnt/ssd2/Projects/PocketLibrary-app-size/dist` (239 files). In-`.so`
  compressed contribution is an estimate from that sum; the `.so` itself was
  not rebuilt or re-sectioned here (other lane).
- Dependency usage: `grep '^import'` over overlay Kotlin (13 files) + gen
  `Align*.kt`; subproject dependencies read from the cargo-registry copies
  of tauri 2.12.7 / fs-api 30.2.0 / opener 2.7.3 referenced by
  `tauri.settings.gradle`. No version catalog exists; versions are inline in
  `build.gradle.kts`.
- `dist/` provenance: measured from the main worktree's build output
  (2026-12-11 19:09, v0.4.4), not regenerated in this read-only audit; the
  audit worktree is at the same version/HEAD line (`1beef21`, v0.4.4).
