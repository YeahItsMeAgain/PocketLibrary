# Art spines: stop substituting a printed-paper board

**Status:** fixed, unreleased

## Report

After 0.1.25 every Art spine in the user's library was a flat colour. The
Spine studio showed `REVIEW · ROUTE INPAINT` and a plain board for *Rock Paper
Scissors* (#0f0f17) and *Ready Player One* (#ef1a38). The same books showed
cover art on 0.1.24 on another phone.

## What actually happened

The paper-board rule was not new in 0.1.25. Both APKs contain the same string:

```text
$ unzip -p PocketLibrary-0.1.24.apk lib/arm64-v8a/libpocketlibrary_scaffold_lib.so \
    | strings | grep 'typographic jacket'
typographic jacket (
$ unzip -p PocketLibrary-0.1.25.apk ... | strings | grep 'typographic jacket'
typographic jacket (
```

The 0.1.24 phone was painting **cached strips generated before the rule**
(0.1.21/0.1.22), so it still showed the old inpainted art. The 0.1.25 phone
started with an empty spine cache (log: `root ... (missing)`), regenerated, and
the QA gate classified both jackets as typographic:

- Rock Paper Scissors: window 37.8% masked, unmasked luma std 5.0 → `slab`
- Ready Player One: window 80.6% masked, unmasked luma std 13.7 → `all-type`

The gate replaced the repaired window with a flat board in the jacket's median
colour. That is why fresh 0.1.25 spines look different from old 0.1.24 ones even
though the rule existed in both builds.

## Fix

- `spine/src/engine.rs` no longer selects `qa::paper_board`. The painted window
  is always repaired (MI-GAN, or flat-fill when it is unavailable), so the
  cover's own art survives. The final-strip QA and the Cloth fallback still
  reject a bad strip, but a flat field behind a title no longer throws the art
  away.
- `SPINE_PIPELINE_VERSION` is now 6, so every cached board is ignored once and
  regenerated with the repaired-window route.
- The board code and its unit tests stay in `qa.rs` for future reference; only
  the engine selection is gone.

## Verification

- `cargo test --manifest-path spine/Cargo.toml` (host engine, real models where
  the evidence tree is present).
- `./scripts/check.sh`.
- A real APK build, then check the two reported jackets produce
  `final.strip = repaired-window` rather than `paper-board`.

## Files

- `spine/src/engine.rs`
- `spine/README.md`
- `core/src/spine_strip.rs`
