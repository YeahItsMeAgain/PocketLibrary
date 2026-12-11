# Stack-pose prototype (source of the artifact)

Three pages, all orthographic, all computing their own numbers from the same
constants. Kept as primary sources; throwaway pages, not merged into the app.

```bash
python3 -m http.server 8833 --directory .scratch/shelf-scenes/prototype/stack-pose
```

- **`index.html` — "One angle per book".** The artifact's front page. A yaw slider
  on **each band**, one pitch slider for the camera, and one drift. Presets:
  *Your photo* (18 / −9 / 18, drift 30, pitch 24), *Flat*, *Fan*, *Too far*.
- **`panels.html` — the four fixed cases (A–D).** The original argument: flat,
  photo-pose-flat, stack-only pitched, whole-case pitched.
- **`two-pitch.html`** — **the one to use.** `index.html` plus a second slider:
  the pile keeps its own pitched camera while the uprights and board stay straight
  on. This is the separation the user asked for, and it removes the "cost to every
  upright" trade-off entirely.
- **`turnup.html`** — the earlier single-yaw version, kept because its readout
  shows the sweep from 0° upward.

## The two findings

1. **A pile's pose is per book; the camera is not.** Yaw, dx and dz belong to a
   band inside a stack. Pitch is the eye, so it is one value for the whole shelf —
   two pitches in one frame would be two rooms. The user's photo is
   top-18 / middle−9 / bottom-18: a **27° neighbour disagreement**, which is what
   makes it look placed by hand.
2. **Stack misalignment needs a camera that sees covers.** At φ = 0 a cover has
   zero area and a depth shift moves zero pixels, so the pile in the photos cannot
   be drawn at all. The honest range is ~20–25°, where the cover is a real surface
   — and every standing spine gains the same ~35–38 px top edge, because a cover
   and a page-block are the same surface.

`../../stack-pose.md` has the numbers and the three options.

## Traps to keep

- **Cover visible and standing top edge are the same number**, `depth · sin φ`.
  A draft that quotes them differently is wrong.
- **A standing book's top edge is its depth (150 px), not its spine width.**
  Using the spine understates the cost by ~5×.
- **8° is not "the sweet spot".** It is the smallest pitch where a cover starts
  to read; the pile still looks like slabs. The photos show 20–25°.
- **A pile is painted bottom-first by height, not by depth.** From above, a higher
  book always covers a lower one; sorting by depth hid the lower spines.
- **The stagger steps backwards as it rises**, or the top book hides the spines
  beneath it. The middle book may sit proud, as in the photo.
- **The projection's z sign**: `screenY = -(y·cos φ) + (z·sin φ)`. Flipping it
  renders the board's top face inside out, so the slab reads as two boards.
- **A yawed band's face is a slanted parallelogram**, so horizontal text can never
  fit. Rotate the label onto the band's long axis, fit it by testing all four
  corners against the face polygon, and clip it as a backstop.
- **Clip in untransformed space**: `g[clip-path] > g[transform]`. On the rotated
  group the clip rotates too and slices the label diagonally.
- **Draw each object's faces and its label as one unit**, sorted between objects,
  never as globally sorted faces — otherwise a book's own nearer side face paints
  over its spine.
- **A turned book's END face is dark cover board, not cream pages.** Painting it
  page-coloured turns a lie-flat pile into a stack of pale slabs and is the fastest
  way to make it look wrong. The prototype gets this right; a rewrite did not.
- **Extend this page, do not rewrite it.** Two separate rewrites each discarded a
  behaviour that had already been settled here (the end-face colour, and drawing
  uprights through the same camera). Copy `two-pitch.html` and change sliders.
- **A shelf board is deeper than a book** (216 vs 150), or the books' front faces
  hide its edge.
- **A pile needs a board FOOTPRINT, or it paints over its neighbours.** Painting
  the pile in its own group (for the separate camera) means it is always drawn
  after the standing row, so any overlap in screen space is an overlap in paint
  order too. Compute the pile's real footprint from its turned bands
  (`w·cos yaw + d·sin yaw`, plus drift), place the runs outside it with a few px of
  air, and the overlap cannot happen. Reordering the groups only hides it.
- **Do not draw two boards.** The case draws the shelf; a projected board slab in
  the content group as well makes a stepped edge where the two disagree.
