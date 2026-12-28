# Shelf object art

How the shelf objects on the case (plant, candle, car, skull, frame, lantern,
hourglass, alarm clock, globe, owl, dragon on a skull, photo) are drawn. It records what has been
learned the hard way. A shelf object is furniture, not a book. It has no jacket,
spine, or reading state. The prototypes are `ordered.html` (variant B) and
`free.html` (variant C) in [`prototype/`](../../.scratch/shelf-alive/prototype/).

Two kinds carry variants instead of new boxes. The `frame` stands one of three
cat prints (`current` / `profile` / `sleep`). The `photo` kind wears the frame's
box with the reader's own picture. The picture is a bounded data URL plus finish,
mat, crop, and pan. You edit it on the Edit picture page. The lantern's flame runs
the candle's flicker keyframes. It pivots at its own wick (`50% 52.7%` of its
56×110 viewBox). The wick and cage never move.

This page is about **art**: shape, value and what reads at shelf size. For the
interaction rules (dragging, collision, invariants) see
[prototype-testing.md](prototype-testing.md).

## The house style

The objects are **flat vector**, not illustrations:

- A small number of **hard-edged filled planes**, each with at most one linear
  gradient. The plant's leaves are the model: one shape, a light-to-dark sweep,
  a crisp silhouette.
- A **thin catch-light stroke** (1–1.5 units at this scale) as an accent — the
  plant's vein, the pot's rim.
- Palette from `:root`: `--brass:#c9a86a`, `--brass-bright:#ecd6a6`,
  `--cream:#d9cbb2`, near-black plum for bodies.
- Radial "glow" gradients are the failure mode, not the tool. See
  [The vagueness trap](#the-vagueness-trap).

## The case is dark, so black objects need help

Measured on the real rendered case behind the skull:

| | Luminance |
|---|---|
| Case wall behind an object | 22–42 (median **35**) |
| A genuinely near-black body | ~20 |

A black object at luminance 20 on a 35 wall **cannot be seen**. This is not a
taste question. An earlier skull was rejected with *"the skull is almost
invisible"* for exactly this reason.

What works for a dark object:

- keep the body just **above** the case (median ~40–50, floor ≥24);
- put the form in **bright speculars** (max ~200) and a thin rim;
- rely on *relative* value and hue for "this reads as black", never on being the
  darkest thing in the frame.

Always measure the case luminance in the actual arena before choosing colours.
Do not judge dark-on-dark by eye in a screenshot.

## The vagueness trap

A skull was painted with large soft **radial** gradients standing in for
reflections. Against the plant's crisp planes it read as airbrush fog, and the
user's verdict was *"too vague"*.

Two techniques fixed it. They apply to any object here:

1. **Outer edge = the real silhouette**, via `<clipPath>`. Hand-drawn polygon
   stand-ins drift off the anatomy. This matters on a skull: three hand-authored
   attempts read as a mask, a helmet and a pair of tusks.
2. **Inner edge = a straight cut.** Build each plane as
   `silhouette ∩ half-plane`, so the boundary between two value steps is a
   perfectly straight, hard line. That straightness is what makes it read as a
   plane rather than a blur.

Four value steps is enough for a whole skull: shadow, body, lit, and a tighter
crest catch.

## Cut along anatomy, or you get a mask

A single straight diagonal across the skull made it read as a **blindfold**: the
eye sockets are holes in the trace, so a bright plane crossing them visually
continues *through* them and looks like a band strapped over the eyes. The same
failure appeared three times in hand-drawn attempts.

Cut along real anatomical lines instead — the brow ridge, the temporal line, the
zygomatic arch — and keep the sockets entirely inside the darker plane. Verify it
numerically: no bright pixels in the socket band.

## Traces come in two polarities

Two potrace traces of a skull, both from svgwaves.io, behave in opposite ways:

- **Ink-on-paper.** The path is the *ink*; the un-inked areas are the **light**
  (the forehead, the brow band, the teeth). A plain fill leaves a visible "hole"
  at the crown, because the crown *is* the highlight. Patching the hole with an
  invented cap leaves a seam or a wedge every time.
- **Solid body.** The path is the *skull*; its subpath holes are the sockets,
  nasal cavity and tooth gaps. The crown is closed by the geometry. **Prefer
  this polarity** — there is nothing to patch.

When an SVG silhouette looks like it has a bite out of it, check the subpaths
before you draw anything. Split the `d` on its movetos. Look at the bounding
boxes. If the single largest subpath is the whole bbox, the rest are holes.

## Check ids: clips are not gradients

`fill="url(#x)"` resolves against *any* element with that id. Naming a
`clipPath` and a `linearGradient` the same thing makes the fill silently paint
nothing. Keep clip ids and gradient ids in separate namespaces (`skClip*` vs
`skG*`) and assert there are no duplicate ids.

## A `<symbol>` cannot carry its own defs for `<use>`

Putting `<clipPath>`/gradients **inside** a `<symbol>` that is later referenced
by `<use>` silently renders **zero opaque pixels** in Chromium. Keep the defs at
page level, beside the sprite.

The sprite approach itself is not optional: `render()` runs on every drag frame,
so inlining a 45 KB traced path into a template string re-parses it on every
pointer move. Use `<symbol>` + `<use>`.

## Size against the shelf, not the browser

A standing book is ~228 scene px tall; the visible cavity is ~264. Sizes were
derived from the user's own photo of their shelf, measured against a 495 px book:

| Object | Photo | Scene px |
|---|---|---|
| Plant, pot included | 93% of a book | 212 tall |
| Candle body (flame above) | 69% | 176 tall |
| Skull | ~55–58% | ~115×132 |
| Stack of 3 books | ~31% | follows book widths |

A toy car reads as a speck below ~12% of a book's height. A framed picture at
36×43 screen px was rejected as "too small" — a "picture" needs to look like one.

## Judge at true size, next to a neighbour

`c-objects-read-at-scale` in the harness enforces the skull's proportion
(≥55% of a standing book), that its art fills ≥92% of its declared box, and that
declared vs drawn ratio agree within 0.15.

Beyond the check, render the object at its **actual screen size**. The skull is
74×85 px at phone width. The case scales ~0.61 there. Put it beside the plant.
An object that is legible at 4× and mush at 1× is mush. Ask the agent to
describe what it sees feature by feature. Do not let it claim a feature because
the markup contains the path.

## Working on art in parallel

The candle, car, plant and skull each exist in **both** prototype files. Two
agents cannot edit the same file, so:

- one agent owns a file, or
- a reviewer agent designs in `/tmp` and emits a single **idempotent patch
  script** that the integrator applies after the file owner is done.

The patch must fail loudly (non-zero exit, naming the anchor) rather than
silently skipping. See [parallel-work.md](parallel-work.md).

This has already gone wrong once. An agent whose script defaulted to the live
path wrote to `free.html` while another agent was mid-edit. It then restored from
a backup. That restore may have rolled back the other agent's work. Default patch
targets to an explicit `TARGET=` env var. Never default to the live file.
