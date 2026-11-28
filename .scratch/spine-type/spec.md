# Short spine titles: stop tracking them out into letters

Branch: `fix/spine-title-tracking` — ships in a later frontend release, not 0.1.22.

## Before

`fitSpineTitle` in `src/library/Shelf.tsx` took any one-column title whose
natural run fitted the box and tracked it out to 92% of the title box. The
per-column 0.12em cap only governed two-column layouts, so a short title was
spread across the whole run:

| Title | Glyph size | Before tracking | Before fill of title box |
| --- | ---: | ---: | ---: |
| Dune | 11.22px | 24.68px / 2.200em | 92% |
| 1984 | 9.18px | 25.64px / 2.793em | 92% |
| It | 11.22px | 52.04px / 4.638em | 92% |
| Emma | 9.18px | 23.63px / 2.574em | 92% |

Measured on the 390px viewport; the same values at 360px and 320px because a
spine's box comes from the book hash and slot, not the viewport. "It" was
literally `I t`; "Dune" was `D U N E`.

## After

A single column is only tracked out when the natural run already covers most of
the box. The rule is in `fitSpineTitle`:

- `MIN_STRETCH_FILL = 0.75`: if the natural run is below 75% of the existing 92%
  target, the title is short and is **not** stretched. (A medium title such as
  *Rock Paper Scissors* sits at ~83% of the target and keeps its previous fill.)
- `TRACKING_CAP = 0.12`: a single column that is still tracked now obeys the
  same ceiling as a split column. *Rock Paper Scissors* moves from 1.24px to
  1.22px and still fills 92% of its box.
- `SHORT_TITLE_TRACKING = 0.012`: a short title keeps a hairline track expressed
  in em, matching the Art canvas's `track: 0.012`. At these glyph sizes that is
  about a tenth of a pixel per glyph.
- The full glyph size is unchanged; short titles still render at
  `min(11.8, max(7, spineWidth * 0.34))`.
- Art centres the short run in the head-to-foot title box, matching the canvas.
  Cloth and Typography start the run at the head so the title and surname still
  read as one centred block, as they did before.
- Long titles (one-column shrink and two-column split) are untouched: their
  tracking is still 0 / per-column capped at 0.12em.

| Title | Glyph size | After tracking | After fill of title box |
| --- | ---: | ---: | ---: |
| Dune | 11.22px | 0.13px / 0.012em | 24% |
| 1984 | 9.18px | 0.11px / 0.012em | 19% |
| It | 11.22px | 0.13px / 0.012em | 9% |
| Emma | 9.18px | 0.11px / 0.012em | 24% |

## Alignment comparison

Both options were rendered with the same 0.012em track for Dune, 1984, It and
Emma at 390, 360 and 320:

- **Option A — head.** Run starts at the head reserve and reads down. Balanced
  at the top of the spine, but on a long spine the title floats in the upper
  third with a large dark field below it.
- **Option B — centred in the title box.** Run is split evenly above and below.
  This is what the Art canvas already does (`titleCenter = head + titleArea/2`),
  so the shelf and Studio agree.

**Recommendation: Option B for Art**, i.e. the shipped default. It removes the
empty field under a short title, keeps the shelf and canvas identical in box,
track and centring, and stays clear of the foot. Cloth and Typography keep
Option A intentionally: with the surname below, head-aligning the title keeps
the title+author pair centred as a block (the existing
`Cloth and Typography centre the title and author` assertions continue to pass).

Evidence:

- `evidence/short-comparison-{390,360,320}.png` — before / A / B, four titles.
- `evidence/short-<title>-<width>-{before,option-a-head,option-b-centred}.png` —
  individual spines.
- `evidence/parity-shelf-studio-390.png` — shelf and Studio for Dune and 1984.
- `evidence/shelf-short-cloth-typography-390.png` — the Cloth/Typography result.
- `evidence/long-{390,320}.png`, `evidence/forty-character-{390,320}.png`,
  `evidence/two-column-{390,320}.png` and `evidence/shelf-regression-*.png` —
  long, 40-character and two-column paths.
- `evidence/numbers.json` — the exact measurements above.

## Canvas parity

`fitVertical` in `src/library/spine/text.ts` never tracks a run to fill: it
computes a size and paints a fixed track. Art already used 0.012em, so no cap
change was needed there. To make the agreement testable, the title block now
reports its painted `track` (`SpineBlock.track`, exposed as
`data-title-tracking` on the preview canvas). The shelf's short-title track is
the same 0.012em. A new Studio test reads both and checks the em track and the
centring of the run between head reserve and foot.

Result for the same Dune book at 390px:

| | Track | Centring |
| --- | ---: | --- |
| Shelf (Art, CSS) | 0.012em | title box centre (±1px) |
| Studio (Art canvas) | 0.012em | `(headReserve + footTop - 4) / 2` |

## Tests

- `tests/e2e/spine-presentation.spec.ts`
  - short titles Dune / 1984 / It / Emma at 390, 360 and 320: full glyph size,
    one column, tracking ≤ 0.02em and ≤ 0.5px, glyphs inside the box and spine,
    centred in the title box (Art).
  - the fill suite now asserts fill only for non-short titles; short titles are
    checked by the test above.
  - the S1 Art suite asserts Dune's short run and keeps the Rock Paper Scissors
    fill assertion.
  - existing long, 40-character, 18-character and RTL containment/fill tests
    are unchanged in intent and pass.
- `tests/e2e/spine-studio.spec.ts` — shelf/Studio parity for Dune and 1984
  (track in em, centring, full glyph size).
- `tests/e2e/spine-renderer.spec.ts` and `tests/e2e/spine-style-sync.spec.ts` —
  unchanged; passed.

## Verification

- `npm run build` — pass.
- `npx tsc --noEmit` — pass.
- spine specs (presentation, renderer, studio, style-sync) — 74 passed.
- `./scripts/check.sh` — formatting, TypeScript, docs, web build, Rust clippy and
  Rust tests all pass. Its Playwright stage was stopped on the integrator's
  instruction because the 0.1.22 release was saturating the machine; the
  targeted spine specs above were run instead. The full gate will be run by the
  integrator once 0.1.22 is out.
