# Shelf scene prototype — B ordered vs C free

**Question:** now that a shelf can hold stacks and objects, does it feel better as
**(B) an ordered sequence of things** or **(C) a free surface you place things on**?

Two self-contained pages, the same scene and the same visual language, different
model. The host `index.html` switches between them; the pages must not build their
own variant bar.

## What the reader is judging

- Does the shelf feel like a real shelf, or a diagram?
- Can you tell what is where without reading a list?
- Does making a stack / moving an object feel direct?
- Which model would you want to live with after the novelty?

## Settled rules (context, do not reopen)

- No fixed book capacity. **Room is real width.** A book fits or it does not.
- Objects take real room and have a depth: behind / on the board / in front.
- A stack stops at the shelf's head; its height is the limit. No book is auto-stacked.
- Frames are drawn by the app: four finishes, three sizes, artwork is a built-in
  print or a personal photo.
- Words: **Shelf object** (not decoration), **Room** (not capacity).

## The scene (both pages, identical contents)

One shelf, 560px wide inside the case (the app's `max-width`), phone-first layout,
centred on a dark room background. Use the app's Victorian case: dark plum, gold
rules, warm lamp at the crown, "Shelf I" plate on the board. **Do not copy the
white IKEA shelf from the photos.**

First paint contains:

- **8 standing books**, varied widths 28–36px and heights 210–236px, readable
  vertical spines. Use these titles so the reader recognises the shelf:
  Rock Paper Scissors (Alice Feeney), The Whisper Man (Alex North),
  You Will Never Be Found (Tove Alsterdal), The Collector (John Fowles),
  Ready Player One (Ernest Cline), I Am Pilgrim (Terry Hayes),
  Needless Things (Stephen King), Hex (Thomas Olde Heuvelt).
  Give two of them status ribbons (one oxblood reading, one gold finished) and
  one a small label chip.
- **Stack A, right of centre:** 3 books lying flat, **spines facing the room** —
  each level is a horizontal title band, not a page block. Top book's cover faces
  up. A black glossy **skull** rests on top.
- **Stack B, left of centre:** 3 books lying flat, spines out, top cover up. A
  **framed print** (black frame, crown artwork) rests/leans on top.
- **Potted plant** (green leaves, black pot) far left, on the board.
- **Lit black pillar candle** in front of the row, overlapping the lower spines.
- **Small black toy car** in front of Stack A.
- A deliberate gap between the plant and the first standing book, and after the
  last group.

Depth matters: plant/candle/car on the board or in front; skull/frame on top of
stacks. Objects take width when they stand on the board; front objects overlap
without adding width.

**Stack orientation is the key correction:** the books are not page-edge blocks.
Each lying book shows its spine horizontally, so the titles stay readable. The
top book's cover is the surface an object rests on.

## Visual language

Copy palette and proportions from `src/styles/wall.css` and `src/styles/spines.css`
(read them, do not link them). Typographic spines, not generated art: cream/gold
serif titles, dark cloth gradients (oxblood, forest, navy, charcoal, plum), thin
gold rules at head and foot, oxblood/gold ribbons, subtle wear. Objects are inline
SVG or CSS shapes, stylised, no emoji, no external files, no network, no webfonts.
Use Georgia/serif.

## Variant B — ordered (`ordered.html`)

The shelf is an ordered list of groups, left to right:

- `run` — an ordered run of standing books
- `stack` — an ordered stack of books lying flat
- `object` — a plant/candle/frame/car standing on the board
- `gap` — a deliberate empty width

A group may carry a `top` object (resting on a stack) and a `front` object
(overlapping it, no width). Dragging reorders groups; dropping a book onto a book
forms/extends a stack; dragging a band out takes that book and leaves a run or a
gap; dragging a stack by its side handle moves the whole stack. Show the sequence
in the dev panel as a readable list after every action.

Feel target: composed, packed, deliberate gaps, nothing overlaps by accident.

## Variant C — free (`free.html`)

The shelf is a surface. Every item has an `x` position, a depth (back / board /
front) and, for stacks, a list of books. Drag anything anywhere; snap to 4px and
to neighbours; standing books cannot overlap on the same depth; objects may
overlap books when they are in front. Dropping a book on a book stacks it; drag a
band out to unstack. Show `x`/depth for each item in the dev panel.

Feel target: a canvas. Gaps wherever you leave them, clusters, a frame leaning,
the car pushed into a corner.

## Both pages

- Top-left: variant name (`B — Ordered` / `C — Free`) and a one-line model note.
- Top-right or a side tray: **Reset**, **Add object** (plant, candle, frame, skull,
  car), and a small frame picker (finish: oak / black / gilt / white; size: small /
  medium / large; print: crown / botanical / cat). The frame picker can be rough.
- A collapsible dev panel that prints the full state after every action.
- Pointer-event drag; no long-press required. Tap does not need to open a book.
- Leave the bottom 100px clear for the host bar.
- No persistence, no tests, no build step, no frameworks. Vanilla JS/CSS/SVG.
- Must work from `file://` and from a static server.
- Accessibility is out of scope.

## Constraints

- One file each: `.scratch/shelf-alive/prototype/ordered.html` and `free.html`.
- Do not touch `BRIEF.md`, `index.html`, the other variant, or any app code.
- Verify with a headless screenshot at 900×1000, no console errors. Save next to
  the file as `ordered.png` / `free.png`. Report the command and result.

## Ownership

| Agent | Owns |
|---|---|
| B | `ordered.html`, `ordered.png` |
| C | `free.html`, `free.png` |
| integrator | `index.html`, `BRIEF.md`, `README.md` |
