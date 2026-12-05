# Misalign prototype (source of the artifact)

`index.html` is the standalone prototype behind the Kettu artifact
"Misalign — a hand-placed shelf row". It is a throwaway page, kept as a primary
source, not merged into the app.

Open it over HTTP from this directory:

```bash
python3 -m http.server 8786 --directory .scratch/shelf-scenes/prototype
```

## What it demonstrates

Variant B's ordered row with variant C's directness: a spine's foot can be
dragged sideways without reordering the row.

- **Scatter** ports the rules of `planLeans` from
  `src/library/spine/dressing.ts`: a book may lean 4–8° onto an adjacent
  neighbour at least 8px taller, one lean per pair, `footOut = ceil(h·sinθ)`,
  and a lean is dropped rather than narrowing a book.
- **Hand-placed** is a fixed, authored arrangement with wider seams.
- A lean's foot-out is drawn as a dotted reserve strip in the book's own slot.

## The two findings it produced

1. **A packed row leaves ~10px of seam.** Measured at 390 viewport (scale
   0.6607): 10.6 css px each side in Flush, 8.1 in Scatter, 3.9–25.2 in
   Hand-placed. Foot placement is therefore a nudge, not free composition.
2. **The 4° wedge is invisible.** 4° reserves 16 scene px = 10.6 css px, which
   reads as a wider gap; 8° reserves 32 scene px = 21.1 css px and reads as
   required space. The shipped `leanDegrees` is `4 + (id*7)%5`, so about a fifth
   of real leans are at 4°.

Both are recorded in `../spec.md`. See `../issues/01-free-foot-placement.md`.
