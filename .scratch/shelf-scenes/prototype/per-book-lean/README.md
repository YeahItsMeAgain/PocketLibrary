# Per-book lean prototype (source of the artifact)

`index.html` — one page, the app's real spine sizes, showing what a reader-set
per-book lean costs. Kept as a primary source; throwaway page, not merged.

```bash
python3 -m http.server 8881 --directory .scratch/shelf-scenes/prototype/per-book-lean
```

## Why it is at real size, not the prototype's size

The earlier shelf prototypes draw spines ~28-34 scene px at a 0.62 case scale, in
a 560px scene. This page draws spines at the **app's own CSS pixels** — 27-34
wide, 198-238 tall, 1px gaps, 12 to a shelf in 376px — because the question here
is a budget question and the budget only exists at real size.

## What it shows

- **Tap a spine**, then lean it. The dotted strip is the room that lean reserves.
- **Books on it** changes how much spare room the row has, which changes how much
  lean is legal.
- **No margin (the bug)** removes the one-sided margin and leaves the transform
  alone: 18px of the leaning book then paints over its neighbour.

## The three numbers that matter

1. A lean reserves `footOut = ceil(h · sin θ)`. Measured on this shelf:
   4° = 14-17px, 6° = 21-25px, 8° = 28-34px, 14° = 48-58px.
2. A **packed 12** leaves **18px**, so it admits about 4° on one book and nothing
   more. That is the honest verdict on a full row.
3. A **6-book row** admits ±14° on six books at once and still shows 0.00px of
   painted overlap — that is the dramatic, hand-placed look, and it is a
   consequence of having room, not of a different mechanic.

## Two things the page proved that the ticket had wrong

- **Two books leaning toward each other are legal.** Both heads land in the same
  inter-book gap, so the pair costs **two** `footOut`s, not a refusal. This page
  runs four such pairs at once with 0.00px overlap (worst gap 0.2px). The ticket
  originally said they must refuse; that was wrong.
- **The clamp must be row-wide.** Clamping only the dragged book let a stored
  preset overflow the case (row used 416 of 376px) while every book looked
  individually fine. The fix is to scale all leans by one common factor.

## Traps

- The transform must reserve room with a **one-sided margin**; the layout box
  must never grow to match the painted box, or the row reflows.
- `transform-origin` is the foot corner on the lean's side, so the foot stays on
  the board and the head does the moving. Get it on the wrong corner and the book
  digs into the shelf.
- Measure overlap from **painted boxes** (four rotated corners), not from
  `getBoundingClientRect()` on a rotated element's parent or from layout widths.
