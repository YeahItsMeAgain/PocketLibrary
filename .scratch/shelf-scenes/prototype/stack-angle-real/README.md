# Stack angle at the app's real size (source of the artifact)

`index.html` — the app's own shelf (264px cavity, 27–34px spines, 376px row) with
one real stack among standing books, driven by a pitch dial and three per-band
yaw dials. Throwaway page, kept as a primary source.

```bash
python3 -m http.server 8901 --directory .scratch/shelf-scenes/prototype/stack-angle-real
```

## Why this page exists

The earlier `stack-pose` page drew everything at a 560px scene scale (0.62), so
a 13px strip was really 21px on screen and the judgement was made on the wrong
number. This page is **1 css px = 1 scene px**: what you see is what the app
draws.

It is also the page that answers the actual question — *is the cost to the
uprights worth the cover?* — because the standing books go through the **same
orthographic camera** as the pile, so the page-block top a pitch adds is really
drawn rather than described.

## What it shows

| Pitch | Upright top edge | Pile cover (25° yaw) |
|---|---|---|
| 0° | 0.0 px | 0.0 px |
| 8° | 20.6 px (9.3% of a spine) | 29.1 px |
| 15° | 39.9 px | 56.0 px |
| 22° | 57.0 px | 77.4 px |

At 8° the uprights gain a thin cream cap and the pile reads as a real stack. At
22° every spine is a cream-headed block and the shelf is a different drawing —
which is the whole argument against pushing the pitch.

## Two bugs this page had to fix before it could be trusted

- It measured the pile's size by scraping `x,y` pairs out of the finished SVG
  markup, which also matched `font-size` and `clipPath` numbers and inflated the
  box from 251px to 363px. Track the bbox from projected corners instead.
- It drew the standing spines as **flat CSS rectangles**, so the pale top edge it
  was asking the user to judge was never actually rendered. A pitch of 8° and 22°
  looked identical on the row. Both books and pile now share one camera.

## The constraint the page also reveals

A stack is ~7 spines wide (198–240px after a 25° turn), against a 376px row. **A
pile and six standing books cannot share a shelf** — the layout here is 2 books,
the stack, 2 books. That is ticket 03's capacity question arriving in the flesh.
