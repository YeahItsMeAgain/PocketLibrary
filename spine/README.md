# pocketlibrary-spine

On-device cover-to-spine engine for PocketLibrary. Rust + ONNX Runtime, no
network, no API key.

This crate is the production port of the proven
`.scratch/spine-cover-art-prototype/v8-app` pipeline. The crop route is
behaviourally identical; the inpaint route replaces LaMa with the 28 MB MI-GAN
model and removes text only inside the window the shelf paints. LaMa and rec
INT8 are deliberately not shipped.

The removal mask is the union of DBNet's own probability maps at 320, 480, 640
and 960, thresholded at the detector's 0.18 and grown to word line boxes. It
replaced the per-box CIELAB/line-colour mask, which on a display title could
cover a whole 24%-of-cover rectangle and leave the art between words unusable.
A second DBNet pass on the Cr chroma plane recovers coloured outlines of hollow
display type that the luminance pass misses; it is unioned only into the chosen
repair window. A bounded `grow_flat` flood takes a pale fill cut by the window
border, and the verdict is `review` when that retry was needed. The repair window
is chosen with a cheap chroma-ring pre-ranker: score the 24 candidates by the
CIELAB chroma std in a 5 px ring around the removal mask and switch only on a
decisive margin (see the rule in `engine.rs`). The final
52 × 236 strip is gated by DBNet probability plus PP-OCR; a failed window is
reviewed, never switched to Cloth. The repaired window keeps the cover's own
art; the printed-paper board in `qa.rs` is no longer selected, because it
flattened covers whose type sits over a field but whose window still had art.

## Public API

```rust
use pocketlibrary_spine::{BookInput, Engine, Models, Route, SpineReport, Verdict};

let engine = Engine::new(Models {
    det: "det.onnx".into(),
    rec: "rec.onnx".into(),
    keys: "keys.txt".into(),
    migan: Some("migan_pipeline_v2.onnx".into()), // None = flat-fill fallback
})?;

let report: SpineReport = engine.generate(
    &BookInput {
        cover: "cover.jpg".into(),
        title: "The Great Gatsby".into(),
        author: "F. Scott Fitzgerald".into(),
        pages: 180,
    },
    std::path::Path::new("out/the-great-gatsby"),
)?;
```

`generate` writes exactly seven files into `out_dir`:

| File | Content |
|---|---|
| `source.jpg` | working copy of the cover |
| `art.jpg` | text-free art (crop route: the working cover; inpaint: the repaired window pasted back into the cover; all-type: a flat ground) |
| `spine-2x.jpg` | 104 × 472 (the 52 × 236 spine at 2×) |
| `fallback-spine.jpg` | 52 × 236 type-on-cloth fallback |
| `mask.png` | full-resolution text mask |
| `run.json` | v8-app schema, including `final.crop_box_work` and `runtime_s` |
| `qa.json` | v8-app QA + decision payload |

`SpineReport` is `serde`-serializable and carries:

- `route`: `crop | inpaint | fallback`
- `verdict`: `pass | review | fallback`
- `mask_pct`: full-cover mask coverage
- `timings`: detection, mask, flat fill, MI-GAN, crop search, QA, total
- `run` / `qa`: the exact JSON payloads written to disk

`run.json` keeps the prototype's long route spelling (`text-free crop`,
`inpaint`, `fallback`); the public enum uses the contract spelling. Its
`final` block also records what the strip is (`text-free-crop`,
`repaired-window` or `paper-board`), the repair attempt count, and the final
52 × 236 gate (`strip_text.mean_prob`, `strip_text.over_18_pct`, OCR hits and
`text_like`). `paper_board` carries the sampled colour, the gate (`all-type` or `slab`), the
window coverage and unmasked luma std; `window_rank` records the chroma-ring
incumbent, minimum, margin, spread, and whether the strict rule actually
re-ranked (`triggered` is the old spread gate; `re_ranked` is the shipped
decision). `runtime_s.pre_rank` is the scoring time.

## MI-GAN

`migan_pipeline_v2.onnx` (28,079,181 B) is SHA-256 verified before the session
is built. The graph takes uint8 NCHW `image[N,3,H,W]` and `mask[N,1,H,W]` with
**255 = keep, 0 = hole**. The pipeline's mask is inverted, both tensors are
letterboxed to 512 × 512 with black padding, the result is cropped back, and
only the remaining hole pixels are replaced. Flat-ring fill runs first exactly
as in v8. With `Models::migan == None`, the deterministic ring-median +
masked-smoothing substitute is used and the verdict is unchanged.

## Aligner

`align.rs` is the crate's other model: wav2vec2-base-960h, int8, used as a CTC
acoustic model over the book's own characters rather than as a transcriber (ADR
0009). It starts `ort_env::encoder_threads` intra-op threads — three on a phone
that reports eight cores, fewer on a small machine. The alignment worker already
runs in the kernel's idle class, so those threads only take cores the interface
does not want; three is where the graph stopped getting faster on the host.

Decoded audio reaches the model through `align/resample.rs`, a Kaiser-windowed
sinc rather than linear interpolation. The linear path folded a 44.1 kHz
narration's 8–22 kHz content back onto the formants; the sinc removes it with a
65-tap polyphase FIR, costs about 0.23 s for a ten-minute window, and returns
16 kHz input bit-identically.

The shipped ONNX Runtime is **1.32.0** (arm64 member of the official AAR,
SHA-256 pinned in `scripts/stage-spine-android-assets.sh` and
`src-tauri/src/spine_assets.rs`); host checks must point `ORT_DYLIB_PATH` at
1.31 or newer because the `ort` bindings enable `api-31`.

The aligner has a host benchmark that reports each stage on real narration —
decode, encoder at several thread counts, the Viterbi pass, the pairing probe
and the whole seam — as wall time and as a realtime ratio:

```bash
ALIGN_MODELS_DIR=/tmp/align-models \
ALIGN_BENCH_AUDIO=/path/to/chapter.mp3 \
ALIGN_BENCH_TEXT=/path/to/sentences.txt \
ORT_DYLIB_PATH=/path/to/libonnxruntime.so \
cargo test --release --lib -- --ignored align_bench --nocapture
```

`ALIGN_BENCH_SECONDS` sets the window (default 600), `ALIGN_BENCH_START_MS` its
offset, `ALIGN_BENCH_THREADS` the sweep (default `1,2,4,8`) and
`ALIGN_BENCH_ROUNDS` how many interleaved rounds to take the best of.
`--features bench-xnnpack` with `ALIGN_BENCH_EP=xnnpack` measures the XNNPACK
execution provider instead of the CPU one; the feature is a host experiment and
is not compiled into the app. Three companions answer other questions:
`align_quality` reports median and p95 sentence-start error against a
`.scratch/audiobooks` ground truth, `align_dp_budget` measures the matcher at
one and at twice the window's text, which is the width the shell's margin hands
it, and `align_encode_sweep` times a list of `chunk:overlap` pairs
(`ALIGN_SWEEP`, default `10:0.4,10:0.2,20:0.4,20:1.0,5:0.2,30:1.0`) on one
decoded window. The sweep is how the shipped 10 s / 0.4 s chunk was checked
against the alternatives; see `.scratch/align/2026-12-02-encoder.md` for why the
faster settings are refused by a real Book even though they win on the clean
fixture.

## Build and test

```bash
cd spine
cargo build --release
ORT_DYLIB_PATH=/path/to/libonnxruntime.so cargo test
```

The pure tests always run. The crop and inpaint route tests load the real
models when the repo's `.scratch` evidence tree is present, and skip cleanly
otherwise. They assert the seven-file contract, `final.crop_box_work`,
`final.strip`, `final.strip_text` and `final.attempts`, the spine/fallback
dimensions, `crop` + `pass` for the Hound cover, and `inpaint` + `pass` with a
non-zero MI-GAN timing for Rock Paper Scissors. A generated synthetic cover
with baked-in display type asserts that removal stays inside the painted window
(the regression that the old whole-cover pass failed).

Host harness:

```bash
./target/release/spine-host batch \
  --manifest ../.scratch/spine-engine/evidence/manifest.json \
  --out ../.scratch/spine-engine/evidence \
  --models ../.scratch/spine-cover-art-prototype/v8-app/models \
  --migan ../.scratch/spine-cover-art-prototype/v8-models/dist/inpaint-migan/migan_pipeline_v2.onnx
./target/release/spine-host sheet --dir ../.scratch/spine-engine/evidence \
  --out ../.scratch/spine-engine/evidence/contact-sheet.png
```

## Module map

```
src/
  lib.rs        public re-exports
  engine.rs     Engine, Models, BookInput, SpineReport, seven-file writer
  detect.rs     PP-OCRv3 DBNet (det.onnx)
  ocr.rs        PP-OCRv3 recogniser (rec.onnx) for residual-text QA
  mask.rs       multi-scale DBNet probability union + line boxes
  fill.rs       flat-ring median + MI-GAN / substitute
  migan.rs      MI-GAN session, hash check, 512 × 512 letterbox
  crop.rs       spine-aspect integral-image scan + text-free picker
  qa.rs         final-strip gate, seam/ΔE/structure, paper-board rule
  fallback.rs   type-on-cloth spine (embedded DejaVu Serif)
  ops.rs        Lab/HSV, morphology, components, integral, edges
  ort_env.rs    one process-global ONNX Runtime environment
  bin/spine_host.rs  run / batch / contact-sheet harness
```

Model files are not bundled in this crate; the app's model delivery owns them.
DejaVu fonts are embedded under the Bitstream Vera licence
(`assets/fonts/DejaVu-LICENSE.txt`).
