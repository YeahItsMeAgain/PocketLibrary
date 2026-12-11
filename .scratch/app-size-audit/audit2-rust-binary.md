# Rust binary size audit (second pass) — what makes the `.so` big, what levers remain

Date: 2026-12-11. Read-only audit; no code changed, no profile edited, no
release rebuilt. Scratch work only under `/tmp/opencode/rust-audit/`.
Worktree audited: `/mnt/ssd2/Projects/PocketLibrary-app-size-audit-rust`,
branch `audit/rust`, HEAD `1beef217c2e323bc76c7de4f20db0758b19fef60`
(confirmed; the `1beef21` prefix matches).

Artifacts measured (read-only):

- Rust `.so`, disk: `/mnt/ssd2/Projects/PocketLibrary-app-size/src-tauri/target/aarch64-linux-android/release/libpocketlibrary_scaffold_lib.so`
  — **38,224,112 bytes** (38.224 MB / 36.45 MiB).
- APK: `.../gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk`
  — **35,166,999 bytes** (35.167 MB). Note: this is the post-packs APK
  (spine/align/dictionary are downloadable packs now, ADR 0016, so the
  148 MB figures in the first audit no longer apply). The Rust entry
  `lib/arm64-v8a/libpocketlibrary_scaffold_lib.so` is **17,941,819 bytes
  compressed / 38,224,104 raw** — 51.0% of the whole APK file and the
  largest single entry (next: `libonnxruntime.so` 13.74 MB compressed).
- Integration `dist/` (`/mnt/ssd2/Projects/PocketLibrary-app-size/dist`):
  239 files, **7,239,781 bytes raw**.

All "MB" below are decimal (10⁶ bytes). Every number is labelled
**measured** (tool run on the artifacts above), **measured-simulation**
(whole-file recompression after zeroing a byte range in a copy — a tight
proxy, validated below), or **estimate** (modelled, not built). Nothing in
the ranked table at the end claims a saving that was not either measured
or explicitly marked an estimate.

Proxy validation: the whole disk `.so` recompressed with zlib-6 is
17,941,829 bytes vs the APK entry's 17,941,819 (10 bytes apart), so zlib-6
whole-file recompression tracks the APK's deflate closely. Zeroing deltas
below use that same whole-file method.

---

## 1. The answer in one paragraph

The `.so` is big because it is **three things welded together**: (a) a
large genuine Rust program — 22.16 MB of `.text` (58% of the file): the
app's own code plus Tauri/Wry, `core`'s catalog/download/acquisition
stack, `librqbit` torrenting, `wreq`+BoringSSL HTTPS, two PDF stacks
(`hayro` rendering + `lopdf` metadata), EPUB (`rbook`), images, audio
(`symphonia`), SQLite, and the ONNX Runtime *bindings* (the runtime
itself is the separate 36.3 MB `libonnxruntime.so`); (b) **7.69 MB of
`.rodata`**, of which the embedded web UI is 2.87 MB brotli-compressed
(7.24 MB raw `dist/`) and the rest is static tables (unicode/ICU data,
regex automata tables, brotli dictionaries, embedded CMaps/fonts,
BoringSSL/SHA tables) and the spine fallback fonts; and (c) **~4.7 MB of
unwind/relocation overhead** (`.eh_frame` 2.30 MB + `.gcc_except_table`
1.27 MB + `.eh_frame_hdr` 0.33 MB + a share of `.rela.dyn` 2.11 MB) that
exists only because `panic = "unwind"` is kept deliberately. `strip` is
already spent (below). After strip, LTO, and the packs, the realistic
remaining prize without breaking features is roughly **2–3½ MB off the
35.17 MB APK** (`opt-level="z"` plus small dep/font trims), plus a
measured 1.35 MB for `panic="abort"` that is rejected until the
`catch_unwind` guards are redesigned.

## 2. `.so` anatomy (measured)

`llvm-size -A` / `llvm-readelf -S` on the disk `.so`; per-section zlib-9
standalone sizes are for attribution only (they sum to 17.89 MB, close to
the whole-file figure but not equal to it — boundaries interact).

| Section | Raw bytes | % of file | zlib-9 standalone | Note |
|---|---|---|---|---|
| `.text` | 22,157,760 | 58.0% | 10,575,687 | all executable code |
| `.rodata` | 7,689,916 | 20.1% | 5,437,406 | embedded web UI 2.87 MB + tables/strings/fonts (§3) |
| `.eh_frame` | 2,297,764 | 6.0% | 554,379 | unwind: only needed because `panic="unwind"` (§5) |
| `.rela.dyn` | 2,110,728 | 5.5% | 376,212 | 87,947 relocations: vtables, `data.rel.ro` pointers, eh-frame refs |
| `.data.rel.ro` | 1,700,296 | 4.4% | 158,431 | relocated read-only data (vtable/asset-map tables) |
| `.gcc_except_table` | 1,267,980 | 3.3% | 607,849 | unwind landing-pad tables |
| `.data` | 634,552 | 1.7% | 1,668 | 93% zero bytes (1,472 non-zero) — raw-inflated, ~free compressed |
| `.eh_frame_hdr` | 328,996 | 0.9% | 180,447 | binary-search index over `.eh_frame` |
| everything else | ~35,000 | 0.1% | ~5,000 | `.dynsym` 6,720 B / 279 dynamic symbols, `.dynstr`, PLT, etc. |
| **Total** | **38,224,112** | 100% | whole-file zlib-6: 17,941,829 | `.bss` 30,088 B is NOBITS (not in file) |

Size attribution in APK (compressed) terms, approximately: `.text`
≈10.6 MB of the 17.94 MB entry (59%), `.rodata` ≈5.4 MB (30%, of which
§3's web UI is 2.86 MB), unwind trio ≈1.34 MB (7.5%), relocations +
`data.rel.ro` ≈0.55 MB, rest ≈0.15 MB.

### Stripped vs unstripped — already spent (measured)

- `file` reports the `.so` **stripped**; `llvm-nm` finds no symbols;
  `llvm-readelf -S` shows **no `.debug_*` sections**; 279 dynamic symbols
  remain (JNI entry points + imports, as required).
- `src-tauri/Cargo.toml:52-59` already sets the Tauri size profile:
  `codegen-units = 1`, `lto = true` (fat), `opt-level = 3`,
  `panic = "unwind"` (deliberate, comment lines 56–57), `strip = true`.
- The AGP `stripped_native_libs` intermediate differs from the cargo
  output by **8 bytes total** (649 bytes differ, all in the section-header
  offset/trailing bytes) — AGP's strip step gains nothing here. There is
  no unstripped final `.so` on disk to diff against (every copy in the
  target tree is the stripped one), so the cargo `strip=true` saving
  itself is not directly measurable from surviving artifacts; the
  2026-11-28 research note (`docs/research/build-resource-use.md:56-57`)
  recorded a debug-vs-release-stripped ratio (168.6 MB vs 32.2 MB) for an
  older, larger app — context only, not a current number.
  **Conclusion: no strip lever remains.**

## 3. Embedded web UI inside `.rodata` (measured)

How it gets there: `src-tauri/tauri.conf.json:10` sets
`"frontendDist": "../dist"`, `src-tauri/src/lib.rs:2162` calls
`tauri::generate_context!()`. Tauri codegen **brotli-compresses each
asset at build time** (`tauri-codegen` `embedded_assets.rs`:
`BrotliCompress`) into `target/.../build/pocketlibrary-7993d307315c9b81/out/tauri-codegen-assets/`
(the build unit timestamped 18:59, matching the 19:02 `.so` link), and
`tauri-utils` `EmbeddedAssets` brotli-decompresses on demand at runtime
(the `compression` feature is on in the enabled-features list).

Measured on that snapshot:

- 239 files, **2,866,771 bytes brotli-compressed**, decompressing to
  7,238,467 bytes (current `dist/` is 7,239,781; 222/239 files are
  byte-identical to today's `dist/`, the other 17 are app JS chunks
  rebuilt at 19:09, after the `.so` was linked at 19:02 — same count,
  sizes essentially unchanged).
- **All 239 compressed blobs were found verbatim in the `.so`'s
  `.rodata`** (substring search, 0 misses) → the web UI is
  2,866,771 / 7,689,916 = **37.3% of `.rodata` raw**.
- Zeroing those byte ranges in a copy and recompressing whole-file
  (zlib-6) gives the APK cost directly: **2,863,532 bytes** —
  16.0% of the Rust entry, 8.1% of the APK. (Assets are already
  brotli-optimal, so deflate adds nothing on them; delta ≈ raw bytes.)

Breakdown of the 2.87 MB (compressed / decompressed), and the measured
zeroing delta per category:

| Category | Compressed | Raw (dist) | If removed: APK saving |
|---|---|---|---|
| pdf.js total (matched files) | 1,935,480 | 3,354,280 | — |
| └ `pdfjs/cmaps/` (169 files) | 951,011 | 1,165,667 | **945,861** measured-sim |
| └ `pdfjs/standard_fonts/` (16) | 516,835 | 573,724 | (in fonts row below) |
| └ `pdfjs/wasm/` (15) | 467,634 | 890,182 | 334,749 measured-sim (`.wasm` all) |
| app JS/CSS (`assets/`, incl. 18 rebuilt chunks) | ≈923,000 | ≈3,872,000 | 968,299 measured-sim (`.js/.mjs/.css` all) |
| └ `pdf.worker-*.mjs` alone | 429,783 | 2,248,830 | 428,749 measured-sim |
| fonts (`.ttf/.pfb/.woff2`, pdf.js + reader) | 572,271 | ≈1,165,000 | 569,411 measured-sim |

The rest of `.rodata` (7.690 − 2.867 = **4.823 MB**): ordinary strings
(URLs, error text, SQL), static tables — brotli dictionaries, ICU data
(via `icu_normalizer`/`icu_properties` rodata), `regex_syntax` unicode
tables, `unicode_normalization` tables, `encoding_rs` tables, hayro
embedded CMaps/fonts, SQLite/BoringSSL/zstd tables — and two embedded
fonts found verbatim in `.rodata` that are *not* web assets:
`spine/src/fallback.rs:10-11` `include_bytes!`s DejaVuSerif.ttf
(380,660 B) and DejaVuSerif-Bold.ttf (356,668 B); zeroing each gives
measured-sim deltas of 210,504 and 194,869 bytes (≈**0.41 MB combined**).

There is no second copy of the web UI in the APK (no `.html`/`.js`
entries in the zip — verified in the entry listing), and the brotli
*decompressor* that the embedding requires is already paid for by
`wreq` too, so the compression choice itself is a big net win
(2.87 MB vs 7.24 MB raw). The only embedded-assets levers are therefore
*removing or externalising* specific payloads (§6), each with a
functional cost.

## 4. Dependency weight — method and caveats

There is no unstripped final binary to run `cargo bloat` on (`cargo
bloat` is installed, but on a `strip=true` binary it has no symbols to
attribute; using it would require a from-scratch android release rebuild
— not cheap here, see §5). Instead, attribution was measured on the
**pre-LTO link inputs**: the 1,677 object members of
`deps/libpocketlibrary_scaffold_lib.a` (the staticlib actually linked
into the `.so`, so this is exactly the linked crate set), summing
`llvm-size -A` section sizes per member, grouped by originating crate
(member filename prefix). Native C/C++/asm objects are grouped by their
build-hash prefix.

Caveats, quantified against the final file: pre-LTO totals are
`.text` 33.19 MB / `.rodata` 11.37 MB / `.data*` 2.80 MB /
`.eh_frame` 3.84 MB / `.gcc_except_table` 1.28 MB vs final
22.16 / 7.69 / 2.33 / 2.30 / 1.27 MB. Fat LTO then dead-strips,
cross-crate-inlines and dedups (generic instantiations counted in
several crates pre-LTO collapse to one copy), so pre-LTO sums overstate
every crate by roughly ×1.5 overall (final/pre ≈ 0.67 text, 0.68 rodata,
0.83 data, 0.60 eh_frame, 0.99 gcc_except). Numbers below are pre-LTO
`text+rodata+data` (TRD) unless stated; "est. APK" = pre-LTO × 0.68
(final/raw) × ≈0.47 (whole-file compression ratio) ≈ **×0.32**, rough
to ±30% per crate — a ranking tool, not a promise. `cargo tree
--target aarch64-linux-android` (469 unique name+version crates in the
normal graph; 43 names present in >1 version) confirms presence/feature
claims below.

### Families (pre-LTO, measured on link inputs)

| Family | Pre-LTO TRD | Est. APK share | What it is |
|---|---|---|---|
| own code (`pocketlibrary_scaffold_lib` 7.79 + `core` 2.50 + `spine` 1.37) | 11.65 MB | — (includes 2.87 MB assets in scaffold rodata) | shell commands/JNI bridges; catalog, SQLite service layer, acquisition/download engines; spine/align pipelines |
| `hayro` PDF-render stack + fonts (`hayro*` 2.71 + `read_fonts` 0.84 + `skrifa` 0.40 + `ttf_parser`/`fontdue`/`kurbo`/`vello_*`) | ≈4.05 MB | ≈1.3 MB | PDF rasterisation for cover thumbnails (`core/src/metadata.rs` render path) |
| native crypto, btls/BoringSSL (280 `.cc.o` objects) | 2.08 MB | ≈0.67 MB | `btls-sys` via `wreq` HTTPS client |
| native crypto, AWS-LC (76 hash-prefixed object groups) | 2.52 MB* | linked subset much smaller (see below) | `aws-lc-rs` via librqbit's SHA-1 wrapper |
| `librqbit` (13 crates) | 2.30 MB | ≈0.74 MB | BitTorrent engine (core `download/rqbit_engine.rs`, `rqbit_preview.rs`) |
| Tauri/Wry shell (`tauri`+`tauri_utils`+`wry`+`tao`+plugins) | 2.00 MB | ≈0.64 MB | incl. `tauri_utils` 0.82 MB (config/assets/ACL), `wry` 0.42 MB |
| image stack (`image` 0.82 + `pxfm` 0.89 + `pic_scale` 0.48 + `moxcms` 0.55 + codecs) | 3.37 MB | ≈1.1 MB | JPEG/PNG/WebP decode-encode + Lanczos/Triangle resize + colour |
| SQLite (`sqlite3.o` 1.68 + `rusqlite` 0.05) | 1.73 MB | ≈0.55 MB | bundled amalgamation (`rusqlite` feature `bundled`) |
| EPUB/PDF reading (`rbook` 0.52 + `zip` 0.15 + `lopdf` 1.29) | 1.96 MB | ≈0.63 MB | `rbook` EPUB parse; `lopdf` PDF *metadata only* (§6) |
| brotli (encoder crate 1.28 incl. 1.10 rodata dict. + decompressor 0.49; two versions in graph) | 1.76 MB | linked subset smaller | Tauri asset decompression + HTTP decompression; encoder likely mostly dead-stripped |
| regex stack (`regex_automata` 0.40 + `regex_syntax` 0.58 + `aho-corasick` 0.12 + `regex` 0.03) | 1.15 MB | ≈0.37 MB | transitive only: `librqbit` + `tauri-utils`/`urlpattern` (no direct use in own code — grep: 0 hits) |
| ICU/URL/unicode (`icu_properties` 0.39 + `icu_normalizer` 0.19 + `idna*` 0.27 + `unicode_normalization` 0.16 + `unicode_bidi`/`url`) | 1.23 MB | ≈0.39 MB | URL/IDNA via `url`+`idna_adapter`; `unicode_normalization` is direct (`core/src/acquisition/rank.rs`, `enrichment/matching.rs`) |
| `symphonia` audio (9 crates) | 1.07 MB | ≈0.34 MB | MP3/AAC/WAV/MP4 decode for audiobooks/narration (`default-features=false`, explicit codecs in both shell and `spine`) |
| `wreq` Rust layer (`wreq` 0.77 + `wreq_util` 0.46 + proto/rt/tokio-btls/btls) | 1.43 MB | ≈0.46 MB | HTTPS client (`default-features=false`; core enables gzip/brotli/deflate/charset/stream) |
| `scraper`/HTML stack (+ duplicated `dom_query`/`html5ever`/`cssparser` versions via tauri-utils & wry) | ≈0.9 MB across dupes | ≈0.3 MB | `scraper` used in exactly one module (`core/src/acquisition/audiobookbay/page.rs`) |
| zstd (rust 0.02 + native 0.61) | 0.63 MB | ≈0.20 MB | pack decompression (`zstd` crate) |
| `ort` bindings + `ndarray` | 0.21 MB | ≈0.07 MB | bindings only; runtime is the separate `.so`, `load-dynamic` |

\* AWS-LC pre-LTO archive totals (~2.52 MB across all object groups,
including ML-KEM/ML-DSA and P-384/521 objects) overstate the linked
subset: only 8 distinct `aws-lc/` source paths survive as strings in
the final `.so` (digest, hmac, mem, sha256, sha512, keccak1600, md32 —
vs 226 `boringssl` paths for btls), i.e. the linker pulled essentially
the digest/SHA-1 corner of AWS-LC for librqbit's `sha1-ring` backend
(`librqbit-sha1-wrapper` feature `sha1-ring = ["aws-lc-rs"]`; enabled
from `core/Cargo.toml:30`, with the ADR 0010 rationale in the comment
there: no librqbit feature gives SHA-1 without a reqwest-TLS stack).
Est. linked AWS-LC APK share: **~0.1–0.4 MB, low confidence**.
Similarly the 123 x86/Apple `.S.o` asm objects in the archive (~0.06 MB)
are not linkable into an aarch64 binary at all and contribute 0.

### Candidates interrogated

- **wreq/BoringSSL** — deliberately chosen (ADR 0010: rustls-platform-
  verifier panics on Android). BoringSSL is genuinely linked (226 source
  paths). No saving without replacing the HTTPS client with something
  of similar size. **Keep.**
- **librqbit** — `default-features=false`, only `disable-upload`
  (`core/Cargo.toml:21`); the graph is already pruned to the engine
  core. Its `reqwest` (features `json,socks,stream` only — no TLS
  feature) and `axum` (via `librqbit-dualstack-sockets`) ride along
  (~0.32 MB pre-LTO for `reqwest`). Lever: none within librqbit.
  The AWS-LC-for-SHA-1 corner (§6) is the only crypto side-quest.
- **SQLite** — the amalgamation is one 1.68 MB object; `grep` finds no
  FTS5/virtual-table use in `core/src`, yet FTS5 strings are present in
  the final `.so`. `SQLITE_OMIT_*` compile flags could trim a little
  (§6) — small.
- **EPUB/PDF** — `rbook` is the EPUB reader (used in
  `core/src/metadata.rs`, `align_text.rs`). `lopdf` (1.29 MB pre-LTO,
  the largest single "removable-looking" crate) is used **only** for
  `Document::load_metadata_mem` + custom Info-dict entries
  (`metadata.rs:175,224-229`); all PDF *rendering* is `hayro`. That
  makes lopdf the cleanest dep-elimination candidate (§6).
- **Image codecs** — WebP decode is a real path: `cover/gate.rs`
  accepts `image/webp` declarations (lines 324, 351) and decodes via
  `load_from_memory` format-guessing (lines 223, 276, 367). But
  `image_webp` is only 85 KB pre-LTO (≈0.03 MB est. APK) — removing it
  buys almost nothing and rejects WebP covers. The image weight is in
  `image`+`pxfm`+`pic_scale`+`moxcms` (≈2.5 MB), driven by the
  Lanczos3/Triangle resize and JPEG/PNG encode paths used pervasively
  (cover gate, spine strip). Not separable from the app manifest.
- **Regex/unicode tables** — `regex` is never called from own code; it
  arrives via `librqbit` and `tauri-utils`→`urlpattern`. The app
  cannot feature-prune another crate's dependency choice (features
  unify upward). `unicode_normalization` (157 KB pre-LTO, mostly
  rodata tables) *is* direct and used. ICU data arrives via
  `idna_adapter`/`url`. All ~0.1 MB-class individually; no clean lever.
- **Duplicate versions** — 43 names appear at >1 version (3×
  `html5ever`, 3× `cssparser`/`selectors`/`web_atoms`, 2× `brotli`,
  2× `dom_query` via tauri-utils 0.28 vs wry 0.29, 2× `sha2`, …).
  These are upstream-alignment artefacts (tauri/wry/scraper), not app
  choices; est. combined duplication cost <0.2 MB, no app-side fix
  short of `[patch]`ing tauri-family crates. **Not recommended.**
- **Audio/image/shell feature pruning is already done**: `image`
  `default-features=false` + jpeg/png(+webp in core/spine), `symphonia`
  `default-features=false` + aac/isomp4/mp3/pcm/wav, `zip`
  `default-features=false` + deflate, `ort` `default-features=false` +
  load-dynamic, `wreq` `default-features=false` in both manifests.

## 5. Profile levers

Current effective profile for the APK is the one in
`src-tauri/Cargo.toml` (there is no workspace root manifest; the
`spine/Cargo.toml` profile — thin LTO, `panic="abort"` — applies only
to standalone spine builds and contributes nothing to the APK, though
it is a good reminder of what abort/thin would look like):

| Setting | Current (APK) | Status |
|---|---|---|
| `strip` | `true` | done; no `.debug_*`, no symtab (§2) |
| `lto` | `true` (fat) | already maximal |
| `codegen-units` | `1` | already maximal |
| `opt-level` | `3` | **`"z"`/`"s"` unmeasured — the one open profile lever** |
| `panic` | `"unwind"` (deliberate, Cargo.toml:56-58 comment) | abort measured-sim 1.35 MB, rejected (below) |
| `debug` | unset in release ⇒ `0` | no DWARF in final (measured: zero `.debug_*` sections); `split-debuginfo` therefore irrelevant to the shipped file |
| `incremental` | unset in release ⇒ `false` | nothing to gain |

### `panic = "abort"` — measured-sim 1.35 MB, still rejected

Re-measured on the current `.so`: zeroing `.eh_frame` + `.eh_frame_hdr`
+ `.gcc_except_table` (3,894,740 raw bytes) in a copy and recompressing
whole-file drops zlib-6 from 17,941,829 to 16,592,925 — **Δ = 1,348,904
bytes** (≈1.35 MB, matching the first audit's ≤1.35 MB). An absolute
upper bound that also zeroes all of `.rela.dyn` (2.11 MB raw, most of
which would remain for vtables) is 1.73 MB; the realistic abort saving
is the 1.35 MB figure plus a small slice of eh-frame relocations inside
`.rela.dyn` (already counted in the zeroing delta only insofar as
deflate sees the zeros — a true abort build would also shorten
`.rela.dyn` slightly).

The rejection reason has grown stronger since F3, not weaker:
`catch_unwind` now has **11 call sites** in the shell (grep), all on
JNI/hostile boundaries where a panic must become a logged error, not a
process death: `asset_copy.rs:218` (missing `ndk_context` → error),
`spine_assets/ort.rs:35` and `spine_assets/resolver.rs:52` (model
resolution), `align_queue/worker.rs:81` (decode/inference worker),
`audio/mod.rs:252,327`, `download_service.rs:591,689`,
`pack_service/mod.rs:756,825`, `align_foreground/mod.rs:473`. With
`panic="abort"`, `catch_unwind` aborts on panic by definition, so each
of these would need a redesign (pre-checks instead of catch, or moving
the guarded work behind a thread boundary with its own reporting).
Even `core`'s panic hook is written assuming aborts
(`core/src/diagnostics.rs:583` comment: "Release builds use
`panic = \"abort\"`, so the hook must write synchronously" — stale for
the Android shell build, but it shows the assumption is load-bearing
in places). **Verdict: rejected unless/until those guards are
redesigned for other reasons; then 1.35 MB is there for the taking.**

### `opt-level = "z"` (or `"s"`) — unmeasured, est. 1.1–2.6 MB

Not rebuilt for this audit: a from-scratch aarch64 release build here
means 469 crates, fat LTO at 1 codegen unit, NDK cross-compile of
BoringSSL/SQLite/zstd, and a `dist/` to embed — per `docs/build.md` the
first full APK build is 10–20 minutes and the audit constraints (no
code changes, scratch in `/tmp` only, touch nothing else) make a clean
isolated measurement disproportionate; the first audit reached the
same conclusion. Section-based estimate, labelled as such: opt-z
typically shrinks Rust `.text` by roughly 10–25% versus opt-3 (unverified
range for this codebase — the honest statement is "unmeasured, needs
the spike"). Against the measured `.text` zlib size of 10.58 MB that is
**≈1.1–2.6 MB APK**, plus a proportional shave of the eh tables
(~0.1–0.3 MB) — call it **1.2–2.9 MB total, estimate (n)**. `"s"` would
land lower (roughly half to two-thirds of the z saving, estimate).
Cost/risk: opt-z disables much of the inlining/vectorisation that the
CPU-bound paths rely on (cover-gate Lanczos3 resize, hayro PDF
rasterisation, EPUB parse, symphonia decode); ONNX inference itself is
inside `libonnxruntime.so` and unaffected. This is a *reader-feel*
trade, and the correct way to decide is the spike the first audit
specified: separate `CARGO_TARGET_DIR`, one profile line, build time
recorded, `.so` diffed, resize/render timings on device.

(`scripts/android-build-fast.sh` swaps in opt-2/no-LTO/16-CGU for dev
iteration speed only; its output is explicitly not shippable per
`docs/research/build-resource-use.md:180-182`, and no fast APK survives
on disk to diff against.)

## 6. Non-profile levers, with the actual usage surface

- **`lopdf` → `hayro` metadata (est. ≈0.4 MB APK).** `lopdf` (1.29 MB
  pre-LTO TRD, single direct dependent: `pocketlibrary_core`) is used
  only at `core/src/metadata.rs:175` (`load_metadata_mem`) and
  `custom_entry` (`:224-229`, Info-dict `Publisher/Series/Language/
  Identifier`). `hayro_syntax::Pdf` already exposes
  `metadata() -> &Metadata` (title/author/subject/creation_date/… as
  byte strings) in the version already linked, and the cover render
  path already parses every PDF with hayro. Open questions for a spike:
  custom Info keys (hayro `Metadata` has no obvious `custom` map —
  may need `xref`/trailer access), `page_count`, and behaviour on
  encrypted/malformed PDFs where lopdf currently succeeds but hayro
  rendering fails (or vice versa). Effort: small-medium (one module +
  fixture corpus). Risk: medium (metadata regressions). **Best
  dep-elimination candidate.**
- **Spine fallback font subsetting (est. ≈0.25–0.35 MB APK; fonts
  measured).** The two DejaVu TTFs cost a measured-sim **0.41 MB
  combined** in the APK. Subsetting to the glyphs the fallback renderer
  actually draws (Latin basic + punctuation for spine titles) retains
  the feature and should recover most of that. Risk: low-medium
  (non-Latin titles already fall back poorly in a Latin-only font;
  subset must keep metrics). Effort: small (fonttools subset in the
  spine build, verify fallback renders).
- **pdf.js payload trims (measured sizes; rejected as pure trims).**
  CMaps: **0.95 MB** measured-sim. Standard fonts + wasm + worker:
  ~1.3 MB more (worker alone 0.43 MB). Trimming CMaps breaks CJK PDFs;
  trimming standard fonts breaks PDFs with unembedded fonts; moving
  the worker/wasm to a downloadable pack breaks offline PDF reading
  (the ADR 0015-style hard-offline stance for the dictionary shows the
  owner's preference). Listed for completeness; **not recommended**
  without a product decision to make PDF a pack feature.
- **Pure-Rust SHA-1 instead of AWS-LC (est. ≈0.1–0.4 MB, low
  confidence).** Would remove `aws-lc-rs`/`aws-lc-sys` from the graph
  (currently pulled solely by `librqbit-sha1-wrapper`'s `sha1-ring`
  feature, `core/Cargo.toml:30`). Upstream offers no pure-Rust SHA-1
  feature (`sha1-crypto-hash` links the platform OpenSSL; `sha1-ring`
  *is* aws-lc-rs), so this means patching/vendoring the wrapper crate
  (its whole surface is `Sha1` hashing for torrent piece verification)
  — medium-high effort, medium risk (hash correctness is load-bearing
  for torrent integrity), and the prize is only the small linked
  AWS-LC subset evidenced in §4. **Low priority.**
- **SQLite compile-flag trims (est. ≈0.05–0.15 MB).** `sqlite3.o` is
  one object; unused FTS5/RTREE code is linked in (strings prove
  presence; no FTS use found in `core/src`). `libsqlite3-sys` flags
  (`SQLITE_OMIT_FTS5` etc.) need a build-config spike; rusqlite's
  `bundled` feature does not expose them directly. Small, fiddly.
- **Feature micro-trims — each negligible, listed so they are not
  re-suggested:** drop `zopfli` from zip's deflate backends (50 KB
  pre-LTO; zip *writes* Deflated backups/diagnostics at
  `core/src/backup.rs:356`, `diagnostics.rs:263`, so only the backend
  choice is in play ≈0.02 MB); drop `image/webp` decode (85 KB pre-LTO
  ≈0.03 MB, breaks WebP covers — reject); drop wreq `brotli`/`gzip`
  decompression features (decompressors are shared with Tauri assets
  and zip respectively; net saving ≈0–0.1 MB at the risk of failing
  against gzip/brotli-only servers — reject without a server survey);
  `hayro` `embed-cmaps`/`embed-fonts` (embedded data ≈0.61 MB pre-LTO
  across `hayro_cmap` rodata + `hayro_font` data; disabling breaks
  rendering of PDFs that need those CMaps/fallback fonts — the
  renderer is the feature, reject).
- **Tauri default features** (`tauri = { features = [] }` without
  `default-features = false`): enabled set includes `compression`
  (needed — §3), `wry` runtime, etc. Pruning Tauri defaults is
  high-risk/unknown-gain and upstream-coupled; not recommended without
  a dedicated spike. The duplicated `html5ever`/`dom_query` versions
  (§4) live here too.

## 7. Ranked levers

Saving = estimated (or measured-sim) reduction in the **APK file**,
i.e. in the Rust entry's compressed size. "Measured?" = y only where
the byte delta was produced by a tool run on these artifacts.

| # | Lever | Est. MB saved in APK | Risk | Effort | Measured? |
|---|---|---|---|---|---|
| 1 | `opt-level = "z"` spike (from `"s"`: roughly half) | 1.2–2.9 (est.) | Medium — CPU-bound paths (resize/render/parse) slow down; needs device timing | Small change, medium validation (full release build + device pass) | **n** |
| 2 | Remove/ externalise pdf.js CMaps (0.95) + worker/wasm/fonts (~1.3) | 0.95 / ~1.3 (measured-sim per category) | **High — breaks CJK/unembedded-font PDFs or offline PDF** | Medium (pack plumbing) | y (sim) |
| 3 | `panic = "abort"` (after `catch_unwind` guard redesign) | 1.35 (measured-sim; ≤1.73 upper bound incl. `.rela.dyn`) | **High as-is** — 11 JNI/worker guards become process aborts | Medium-large (guard redesign) | y (sim) |
| 4 | Eliminate `lopdf`, read PDF metadata via already-linked `hayro_syntax` | ≈0.4 (est. from 1.29 MB pre-LTO) | Medium — custom Info keys, page count, malformed/encrypted PDFs | Small-medium (one module + fixtures) | n |
| 5 | Subset spine DejaVu fallback fonts | ≈0.25–0.35 (fonts measured at 0.41 combined) | Low-medium — glyph coverage for fallback titles | Small | partial (fonts y, subset n) |
| 6 | Pure-Rust SHA-1 replacing librqbit's `sha1-ring`/AWS-LC | ≈0.1–0.4 (low confidence) | Medium — torrent hash correctness; vendored patch to maintain | Medium-high | n |
| 7 | SQLite `SQLITE_OMIT_*` (FTS5/RTREE) via bundled-build flags | ≈0.05–0.15 (est.) | Low-medium — confirm no hidden FTS use | Small-medium (build-config spike) | n |
| 8 | Drop `zopfli` zip backend; drop `image/webp`; trim wreq decompression features | ≈0.02 / 0.03 / 0–0.1 (est.) | Low–medium each; webp/wreq variants break real inputs | Small each | n |
| 9 | Dedupe duplicated crate versions (html5ever/cssparser/brotli/dom_query…) | <0.2 combined (est.) | Medium — `[patch]`ing tauri-family crates | High (upstream-coupled) | n |
| — | `strip` / more LTO / debug-info trims / splitting debuginfo | **0** | — | — | y — already maximal/done (§2, §5) |

Realistic, feature-preserving total if rows 1+4+5(+7) all landed:
**≈1.7–3.5 MB off the 35.17 MB APK (5–10%)**. Row 3 is real money
(1.35 MB measured) but is explicitly gated on the guard redesign.

## Appendix — method and reproducibility

- APK entries/sizes/SHA-256: Python `zipfile` over the release APK
  (Rust entry extracted to `/tmp/opencode/rust-audit/apk.so`; it differs
  from the cargo output by 8 bytes — the AGP strip, §2).
- Sections: `llvm-size -A`, `llvm-readelf -S -W`, `llvm-nm`,
  `llvm-readelf -r` on the disk `.so`. Per-section and whole-file
  zlib-6/9 recompression in Python (`zlib`), including zeroed-section
  and zeroed-asset-range deltas (measured-sim rows).
- Embedded assets: located the final build unit's
  `tauri-codegen-assets/` (7993…), brotli-decompressed each file
  (Python `brotli`), matched hashes against current `dist/`, and
  substring-searched every compressed blob in `.rodata`.
  Spine fonts located the same way (`spine/assets/fonts/*.ttf`).
- Dependency weights: `ar x` of `libpocketlibrary_scaffold_lib.a`
  (1,677 members → `/tmp/opencode/rust-audit/a-members/`), then
  `llvm-size -A` over all members aggregated by originating crate and
  section bucket (`.llvmbc` excluded — it is LTO input, not shipped
  code); cross-checked with an `llvm-nm -S` symbol-size aggregation
  (text-symbol totals agree: 33.4 MB pre-LTO text by symbols vs
  33.19 MB by sections). Feature/edge claims: `cargo tree --target
  aarch64-linux-android` (+ `-i` inversions) against
  `src-tauri/Cargo.toml`, offline. Usage claims: `grep` over
  `core/src`, `spine/src`, `src-tauri/src` (file:line cited inline).
- Crypto-stack presence: `strings` over the `.so` counted by source
  path (`boringssl` 226 paths vs `aws-lc` 8 paths).
- No release build was run; no file outside this report was written
  anywhere except scratch under `/tmp/opencode/rust-audit/`.
