# Stack-pose prototype (source of the artifact)

Two pages, both orthographic, both computing their own numbers from the same
constants. Kept as primary sources; throwaway pages, not merged into the app.

```bash
python3 -m http.server 8833 --directory .scratch/shelf-scenes/prototype/stack-pose
```

- **`index.html` — "Turn it up".** The artifact's front page. Three dials (yaw,
  drift, pitch) over one scene. The standing books share the camera, so the cost
  of any pitch lands in the same frame. Presets: *Your photo*, *Flat (today)*,
  *Too far*.
- **`panels.html` — the four fixed cases (A–D).** The original argument: flat,
  photo-pose-flat, stack-only pitched, whole-case pitched.

## The finding

Stack misalignment is yaw + x + depth. At φ = 0 the cover has zero area and a
depth shift moves zero pixels, so the pile in the user's photo cannot be drawn at
all. It is a **camera** decision before an interaction one.

At ≈22–25° the pile reads like the photos, and every standing spine in the
library gains a ~35–38 px top edge — the same number, because a cover and a
page-block are the same surface. `../../stack-pose.md` has the numbers and the
three options.

## Traps to keep

- **Cover visible and standing top edge are the same number**, `depth · sin φ`.
  A draft that quotes them differently is wrong.
- **A standing book's top edge is its depth (150 px), not its spine width.**
  Using the spine understates the cost by ~5×.
- **8° is not "the sweet spot".** It is the smallest pitch where a cover starts
  to read; the pile still looks like slabs. The user's verdict on the four panels
  was "none of them are tilted enough", and the photos show 20–25°. An earlier
  version of the doc over-claimed 8° from too narrow a range.
- **The projection's z sign**: `screenY = -(y·cos φ) + (z·sin φ)`. Flipping it
  renders the board's top face inside out, so the slab reads as two disconnected
  boards — which looks plausible enough to miss.
- **A yawed band's face is a slanted parallelogram**, so horizontal text can
  never fit inside it. Rotate the label onto the band's long axis and clip it as
  a backstop, or it bleeds across the neighbour.
- **A shelf board is deeper than a book** (216 vs 150), or the books' front faces
  stick out past the board's edge.
- The text is clipped in *untransformed* space: `g[clip-path] > g[transform]`.
  Putting clip-path on the rotated group rotates the clip too, and the label gets
  cut diagonally.
