# Stack pose: the camera, before the interaction

**Status:** finding — blocks the design of ticket 03
**Evidence:** `.scratch/shelf-scenes/prototype/stack-pose/index.html`
**Photos:** two shots of the same three-book stack (The Whisper Man, The
Collector, Going Postal), one from above and one almost level.

## The question the photos answer

The user asked how the foot-placement ("misalign") work relates to the **stack**
misalignment they had photographed. It does not relate: they are different
features on different axes, and the photos show why.

The two photos are the same stack in the same place. In the first, the eye is
above the pile and every cover is readable, each layer turned and pushed proud
of the one below. In the second, the eye is almost level and the same stack is
three horizontal spines with no visible covers. **The books did not move; only
the camera did.**

## What the geometry says

A lying book is a box `L × T × D`. A stack misalignment is three independent
moves, and the shelf's straight-on camera treats each differently:

| Move | On screen, at camera pitch φ | Survives φ = 0? |
|---|---|---|
| turn in the shelf plane (**yaw** θ) | end face `D·sin θ` appears; front narrows `L(1−cos θ)` | **yes, degraded** |
| slide along the shelf (**x**) | direct | **yes, fully** |
| shift toward the room (**depth** d) | `d·sin φ` | **no, exactly zero** |
| the **cover** (top face) | `L·sin φ` of visible depth | **no, exactly zero** |

Measured at the phone scale the shelf actually renders at (390 viewport, case
×0.62), for the photo's own numbers (8° turn, 31 px slide, 18 px proud):

- the turn shows as an end sliver of **12.6 css px**;
- the slide shows fully;
- **the depth shift shows as 0.00 css px**;
- **the cover has zero area.**

That last line is the verdict, and no amount of yaw recovers it. A turn at φ = 0
buys a sliver of fore-edge, not a cover.

The cover is the subject of the first photo. At φ = 0 it cannot be drawn at
all — not with a smarter drag, and not with a bigger offset. B and C both fake it
with a flat strip (5 px in B, 11 px in C) and neither is a surface.

## What a pitch would cost

Visible cover on a stack, and the top edge a pitch adds to **every standing book
in the library** — these are the same number, `depth · sin φ`, because a cover
and a page-block are the same surface seen from the same camera:

| Pitch | Stack's cover | Standing-book top edge | Reads as |
|---|---|---|---|
| 0° | 0.0 | 0.0 | today |
| 6° | 13.6 | 9.7 | cover still a smear |
| 8° | 18.1 | 12.9 | cover starts to read |
| 15° | 33.7 | 24.1 | cover clear; tops noticeable |
| 22° | 48.8 | 34.8 | a real pile, but the case has changed |
| 24° | 53.0 | 37.8 | **what the photos look like** |

All in css px at ×0.62 (390 viewport).

**An earlier draft called 8° the sweet spot, and that was wrong — it was chosen
from too small a pitch range.** 8° is merely the *smallest* pitch at which a
cover begins to read; the pile still looks like a stack of slabs. The user's own
verdict on the four panels was *"none of them are tilted enough"*, and they were
right: the photos show roughly 20–25° of pitch, where the cover is a surface
with real area and the stair-step of turns is legible.

The honest range is therefore **≈20–25°**, and at that pitch every standing spine
in the library gains a ~35–38 px top edge. That is not a rounding error on the
case; it is a different drawing of it.

## The pose is per book, not per pile

The user's correction: *"my original photo had the upper and lower books the same
angle and the middle one in another angle. I should be able to change it per book
per stack."*

That is the right model, and it is also a clean split between two different kinds
of value:

| Value | Scope | Where it lives |
|---|---|---|
| a band's **yaw** | **per book, per stack** | `pose.yaw` on that book inside that stack |
| the **drift** (x/z stagger) | per book | `pose.dx`, `pose.dz` |
| the **pitch** | **one per shelf view** | the camera, not the books |

The pitch cannot be per book: it is a property of where the eye is, and two
pitches in one frame would mean two rooms. A band that disagreed with the camera
would be a drawing error, not a pose. So the prototype puts a slider on every
band and exactly one on the camera, and labels them that way.

Two measured consequences:

- **Neighbour disagreement is what sells it.** With all three bands at the same
  yaw the pile reads as one slab that slid sideways. The photo's pattern — top
  and bottom alike, middle opposite — is a **27° disagreement** between
  neighbours, and the readout reports that number directly. The prototype warns
  when it drops below 6°.
- **A pile is painted bottom-first by height, not by depth.** From a camera above
  the board a higher book always covers a lower one, so sorting by depth puts the
  books in the wrong order. This is why the first attempt hid the lower spines.

The prototype's opening values are the photo's: **Whisper Man 18°, Collector
−9°, Going Postal 18°**, drift 30 px, pitch 24°.

## Why this is a decision, not a task

There are three coherent answers and they lead to different products:

1. **Give the whole case a ~22° pitch.** Stacks can then be genuinely posed, and
   every standing book is drawn from above. Honest and consistent; the largest
   change, and it re-decides the case ADR by implication. At 22° the uprights
   gain ~35 px of page-block top, which is the price of admission. The pose
   itself is per book (see above), so this option also needs `pose` on the band.
2. **Keep φ = 0 and model stack pose in the plane only.** Yaw + slide are
   expressible; depth and cover are not. A pile can be staggered side to side and
   turned, but it will always look like overlapping bands — which is what B and C
   already are. Cheap, and it delivers roughly half the photo.
3. **Draw the top cover as art, not as geometry.** Give the top band a
   pre-rendered cover image (the app already stores `cover_url`) at a fixed
   foreshortening, and accept that it is an illustration rather than a
   projection. Cannot be turned or lifted consistently, but it makes the pile
   read at φ = 0.

**Do not** solve this by pitching only the stack (prototype panel C). A pile lit
and shaped by a camera the shelf does not share is visibly wrong next to its
neighbours — the prototype makes that obvious.

## What this changes in the other tickets

- **Ticket 01 (foot placement)** is unaffected. It is yaw-and-slide in the shelf
  plane, which the table above shows *does* survive φ = 0.
- **Ticket 03 (stacks)** cannot specify a target appearance until this is
  decided. Its data-model question (capacity as width) is independent and can
  proceed.
- **Ticket 02 (depth)** is unaffected: front/behind is z-ordering, not depth
  projection.
- If option 1 is chosen, the `planLeans` work and `spineWear` need a pitch-aware
  re-check, because a leaned spine's painted box changes shape.

## Reproducing the measurement

Two pages, both orthographic and both computing their own numbers:

- `prototype/stack-pose/index.html` — the four fixed cases (A–D), for the
  argument.
- `prototype/stack-pose/turnup.html` — **the interactive one**: drag yaw, drift
  and pitch and watch the standing row pay for it in the same frame. This is the
  page to look at if you are deciding a pitch, because it lets you go further
  than any fixed panel.

```bash
python3 -m http.server 8788 --directory .scratch/shelf-scenes/prototype/stack-pose
```

Two things are worth checking rather than trusting:

- the page's panels A and B must use the **prototypes'** seeded pose (0–5 px,
  0.5–1.9°) and the **photo's** pose (8°, 31 px, 18 px) respectively — they are
  different, and an early draft wrongly drew both from the photo's numbers;
- the standing-book figure is a book's **depth (150 px)**, not its spine width.
  Using the spine width understates the cost by a factor of five.
- **the cover and the standing top edge are the same number**, `depth · sin φ`.
  They are the same surface seen by the same camera, so a pitch cannot buy one
  without paying the other. Any draft that quotes different figures for them is
  wrong.
- the projection's z sign matters: `screenY = -(y·cos φ) + (z·sin φ)` puts a
  nearer point lower. Flipping it turns the board's top face inside out and the
  slab reads as two disconnected boards.
- a yawed band's face is a slanted parallelogram, so horizontal text can never
  fit inside it; the label must rotate onto the band's axis (and be clipped, as a
  backstop) or it bleeds across the neighbouring book.
