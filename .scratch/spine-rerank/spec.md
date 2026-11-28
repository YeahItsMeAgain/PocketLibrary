# Chroma-ring window pre-ranker and printed-paper board

**Status: shipped in 0.1.22.** Pipeline/policy version 4. Research source:
`explore/spine-text-alternatives` (`7ffc9ee`, `9ad7e8e`), read only.

## Why

0.1.21 removes baked-in cover type inside the one window the shelf paints, but
two failure classes remained:

1. The repaired window can carry a small hallucinated object (RPO UK's orange
   teardrop) even when the final strip measures text-free.
2. A type-only jacket has no art behind the letters; the repair leaves a cream
   or black slab (Sapiens, Atomic Habits, and the research's 1984 window).

## Window pre-ranker

Among the first 24 spine-aspect candidates by the existing crop score, compute
the CIELAB chroma standard deviation in a 5 px ring around the removal mask.
The ring asks how much colour variation the fill boundary cuts through; low
means MI-GAN starts and ends in a chromatically consistent neighbourhood. The
work image is converted to Lab once; each candidate is one ring pass. No model
run, no extra MI-GAN, no new asset.

### Final acceptance rule (engine.rs)

The old `median − min > 1.5` spread gate is only an eligibility test. A switch
also requires all of:

| Test | Value | Why |
|---|---:|---|
| winner beats incumbent | margin >= **2.0** | RPO UK 2.41; the 1.5 spread gate alone was too weak |
| winner is genuinely low-chroma | min <= **5.0** | clean RPO windows 4.34–4.77, blob windows 6.76–7.20 |
| distribution is not wild | spread <= **5.0** | Hail Mary 15.65, To Kill 17.89: the min is an outlier, not a representative clean window |
| incumbent is not already in the low tail | incumbent >= **0.9 × median** | Hail Mary's incumbent 7.08 vs median 18.68; a lower min is not evidence of a better window |

If the winner fails any test, the crop-score pick is kept. On the 30-jacket
corpus the spread gate fired on 6 and the full rule re-ranked **one**:
Ready Player One UK (`[383,0,87,396]` → `[279,0,87,396]`, blob gone). Project
Hail Mary, The Midnight Library, To Kill a Mockingbird, Normal People, It and
The Girl with the Dragon Tattoo kept their incumbent. The Shadow Friend
(spread 0.04) did not move.

### Cost

Scoring 24 windows: **0.04–0.13 s host** per inpaint book (one Lab pass over
480x720, 24 ring passes). No extra MI-GAN run. A phone budget is a few hundred
milliseconds.

## Printed-paper board

Two measured gates replace the 0.1.21 flat dominant-colour strip:

| Gate | Condition | Use |
|---|---|---|
| `all-type` | window coverage > 0.60 and unmasked luma std < 30 | RPO US red (79.3% masked, std 15.0, `#ed1b38`) |
| `slab` | coverage > 0.25 and unmasked luma std < 15 | Sapiens (36.2%, std 0.2), Atomic Habits (46.3%, std 10.6) |

The board is the median unmasked colour plus a 4.5% head-to-tail ramp,
low-frequency mottle, a 5% vignette and fine grain. It costs <10 ms and skips
MI-GAN for the type-only class. The run json records the gate, colour,
coverage, unmasked luma std and thresholds under `final.paper_board`.

**1984 is not a board in 0.1.22.** Our integrated crop retains structured
border/chair art (strip luma std 54.9, edge density 0.29, unmasked luma std
53.4). Replacing it with a board would discard art. The research's popular-ten
window produced a slab; the production window does not. This is reported, not
hidden.

## Calibration

30 jackets: the seven 0.1.21 shelf jackets plus 23 popular Open Library jackets
(normalised 600x900). Full table `evidence/calibration-30.csv`; contact sheet
`evidence/calibration-30.png`.

| Outcome | Count |
|---|---:|
| Spread gate fired | 6 / 30 |
| Strict rule re-ranked | 1 / 30 (RPO UK) |
| Paper board | 2 / 30 (RPO US red, Sapiens) |
| Residual OCR on the final strip | 0 / 30 |
| Visual text regression | 0 |

The six spread-trigger cases: To Kill a Mockingbird 17.89 (kept; single-char
OCR below 0.60 no longer counts, so pass), Project Hail Mary 15.65 (kept),
Normal People 8.29 (kept), It 2.55 (kept), RPO UK 2.47 (switched, margin 2.41),
The Girl with the Dragon Tattoo 1.98 (kept, winner ring 13.55 > 5). No textual
regressions; composition changes only where the rule fired.

### Popular ten (research set)

`evidence/popular-10.csv`, `evidence/popular-10.png`.

| Book | 0.1.22 | Note |
|---|---|---|
| Dune | crop / pass | clean |
| The Hobbit | crop / pass | clean |
| 1984 | inpaint / review | structured border/chair art kept; no board |
| The Great Gatsby | crop / pass | clean |
| Harry Potter and the Philosopher's Stone | crop / pass | clean |
| Project Hail Mary | inpaint / pass | spread gate fired; not re-ranked (margin 4.04 but spread 15.65) |
| Sapiens | inpaint / review | `slab` board `#fbf8f1` |
| Atomic Habits | inpaint / review | `slab` board `#f6f6ea` |
| Normal People | inpaint / pass | clean |
| The Midnight Library | inpaint / pass | spread gate fired; not re-ranked (winner ring 12.25 > 5) |

No popular-ten strip regressed visually. The only prior failure class left is a
low-spread window whose repair still hallucinates a blob; The Midnight Library's
blue/orange oval is the example, and it is pre-existing in 0.1.21. A blob gate
remains future work.

## Evidence

- `.scratch/spine-rerank/evidence/calibration-30.png` / `.csv`
- `.scratch/spine-rerank/evidence/popular-10.png` / `.csv`
- `rpo-uk-spine-2x.jpg` (clean bus/container window)
- `rpo-us-red-board.jpg`, `sapiens-board.jpg`, `atomic-habits-board.jpg`
- `1984-strip.jpg` (kept art; no board)

Jackets: `/tmp/opencode/spine-rerank/corpus` and `popular` (not committed).
