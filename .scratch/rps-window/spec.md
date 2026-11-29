# Rock Paper Scissors: fallback after the board was removed

**Status:** fixed, unreleased

## Reproduction

The UK *Rock Paper Scissors* jacket (black field, large title, two paper dolls
low on the cover) was generated with the host engine and the shipped models:

```text
route=Inpaint verdict=Fallback mask=59.12%
crop_box_work=[7, 153, 61, 275]
reasons:
  inpainted title area is 89% flat (possible plastered block)
  more than 55% of the cover was reconstructed
  spine has too little structure
```

The chosen window was the left edge, which is flat black with white title
letters on it. Removing the letters leaves nothing, so QA correctly rejected
the strip and the shelf fell back to Cloth. This is the user's 0.1.26 report.

## Root cause

`crop::find_crops` scored a window with `luma_std` and `edge_density` measured
over **all** pixels. Display type raises both numbers, so a flat black window
full of white letters looked like art. Coverage was the only counterweight, and
it pushed the shortlist to the least-text edge, not the artwork.

The paper-board rule used to hide this by replacing the strip with a flat board.
Removing the board exposed the empty window as a fallback.

## Fix

`CropCand` now records the luma std and edge density of the **unmasked** pixels.
On the inpaint route (where a text mask exists), the crop score adds a structure
bonus for those values. A window whose letters supplied all the contrast no
longer outranks a window that still has art after the text is removed. The
existing coverage, salience and edge terms stay.

For the UK jacket the top window moves from `[7,153,61,275]` (flat left edge) to
`[219,171,61,275]` (the paper dolls) and the report becomes:

```text
route=Inpaint verdict=Review mask=59.12%
reasons: 73% flat title area, >55% reconstructed
```

Review is shelf art, so the shelf keeps the generated strip instead of Cloth.

## Verification

- New unit test `crop::tests::unmasked_art_beats_a_flat_field_full_of_type`
  builds a dark cover with white type on the left and a high-contrast art patch
  on the right, and asserts the top window sits on the art.
- Host engine with the shipped models: UK Rock Paper Scissors is now
  `Inpaint / Review`, window on the paper dolls.
- `cargo test --manifest-path spine/Cargo.toml` passes all 14 route tests and
  the unit tests.
- `./scripts/check.sh` passes.

## Files

- `spine/src/crop.rs`
- `spine/src/engine.rs` (debug output removed; no scoring change there)
