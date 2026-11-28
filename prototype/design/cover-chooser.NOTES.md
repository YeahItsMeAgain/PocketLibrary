# Cover chooser lab — two directions

Throwaway prototype. Not production code. Open the file directly (`file://`) or
from a static server.

```
?dir=a|b          a = one sheet (recommended), b = stepped sheet
&state=loaded|selected|ack|same|loading|empty|rejected|offline
&w=390|320
&step=1|2|3      b only
```

Real jackets of the reported book live in `cover-ux-lab/`: the green US jacket
(600 × 900, the jacket in use), the US paperback at 223 × 346 (the one Open
Library actually serves, hence the low-resolution warning), the UK Harper
typewriter jacket, the German Ullstein jacket and the Portuguese ASA jacket.
They come from `covers.openlibrary.org` ids 13260574, 13260574 (L), 14652554,
15105195 and 14831655.

Screenshots: `.scratch/cover-ux/evidence/`.

## The question

The sheet has to show the jacket in use once, offer three ways to change it,
and list found jackets as something you can scan on a 320 px phone without
sideways scrolling. Today it shows the chosen jacket twice at the top (a large
preview *and* the first tile of a "Current" group) and puts actions inside
groups.

## Direction A — one sheet, one jacket, one grid

The sheet is a single scroll with three fixed parts:

1. **Hero** — one jacket at 112 px. It is the selected jacket, or the current
   one labelled "Current jacket". When a different jacket is selected, a 28 px
   "Now" thumbnail of the current jacket sits beside the edition line, so the
   comparison is explicit instead of a duplicate. The low-resolution warning
   lives here, with the image it describes.
2. **Actions** — `Find covers` full width (it becomes a quiet `Find more
   jackets` once results exist), then `From device` and `Original` side by side.
   `Original` is disabled when the file's own jacket is already in use.
3. **Results** — "From Open Library · 4 found" and a grid: three across at 390,
   two at ≤359. Each tile is a thumbnail, the edition line (`2022 · Mariner
   Books · Benjamin Stevenson`), a "Current" badge when those exact bytes are
   the jacket in use, and a flag when the image is soft. No horizontal scroll.

The commit bar only exists when the hero holds a jacket other than the current
one: acknowledgement checkbox when needed, `Use this jacket`, `Cancel`. At rest
there is no dead primary button.

States: loading skeletons, four different empty sentences (no record / no cover
listed / jackets rejected / jackets not downloadable), offline and rate-limit
messages with `Try again`, and an interrupted-search message instead of silence.

**Why it wins.** Everything a reader needs is on one screen with one scroll:
what they have, the three ways to change it, and what was found. The found
count is visible without a tap. `Find covers` means "ask again", never "show me
what you already know".

## Direction B — stepped sheet

Step 1 is a calm page: the current jacket centred at 156 px, three stacked
actions, one hint. `Find covers` replaces the sheet's content with step 2, a
full-height grid, and tapping a jacket opens step 3, a full-bleed preview with
`Use this jacket`.

Each step has exactly one image, so there is never a duplicate and the grid gets
the whole screen.

**Why it loses.** `Find covers` on step 1 is ambiguous: if jackets were found
earlier, the reader expects to see them, but the button also means "make a new
request". Showing the known results costs an extra tap and a second mental
model (step 1 vs step 2). Back-navigation through three steps for a choice that
is usually one of four thumbnails is more structure than the decision needs, and
the current jacket — the thing being replaced — disappears while browsing. It
would suit a gallery with dozens of results; this chooser is capped at four.

## Measurements

Playwright, DPR 2, `fullPage`:

| Run | Horizontal overflow | 44 px targets | Height |
|---|---|---|---|
| A 390 loaded | 0 | all | 869 |
| A 390 selected | 0 | all | 935 |
| A 320 loaded | 0 | all | 1203 → scrolls inside the sheet |
| A 320 selected | 0 | all | 1258 |
| B 390 step 1 | 0 | all | 844 |
| B 390 step 2 | 0 | all | 844 |

The ack checkbox is a 20 px box inside a 44 px row; the row is the tap target.
