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

Two different numbers, and they are **not** the same one — an earlier draft of
this doc said they were, which was wrong.

**The uprights never turn.** Every standing spine's page-block top is
`D_standing · sin φ` = `150 · sin φ`.

**A lying book does turn**, and a turned book presents *more* depth to the
camera. The extent along the viewing direction is
`spread = L·|sin yaw| + D·|cos yaw|`, and the visible cover is
`spread · sin φ`. So a pile's cover grows with its own yaw, independently of the
pitch:

| Pitch | Cover, yaw 0° | Cover, yaw 25° | Upright top edge | Reads as |
|---|---|---|---|---|
| 0° | 0.0 | 0.0 | 0.0 | today |
| 4° | 6.3 | 9.5 | 6.5 | nothing yet |
| **8°** | **12.6** | **19.1** | **12.9** | **the user's choice: cover reads, uprights barely change** |
| 15° | 23.4 | 35.6 | 24.1 | cover clear; tops noticeable |
| 22° | 33.9 | 51.3 | 34.8 | a real pile, but the case has changed |

All in css px at ×0.62 (390 viewport).

**This changes the recommended pitch.** An earlier version of this doc called
8° "merely where a cover starts to read" and pushed 22–25°. That was measured on
an **unturned** book, which is the worst case for a cover. The user set 8° pitch
with 25–30° yaws and it reads as a hand-placed pile — at **19 px of visible
cover for 13 px of cost on the uprights**. That ratio is far better than 22°,
which buys 51 px of cover for 35 px of cost.

The yaw is the cheap axis. The pitch is the expensive one, because it is paid by
every standing book in the library; the yaw is paid only by the pile and is
mostly free at φ = 0 (it shows as an end sliver). **Turn the books, and pitch
just enough.**

**Do not quote `D · sin φ` as "the cover"** unless the book is square to the
camera. For yaw ≠ 0 it understates the cover — the prototype's own readout had
this bug and reported 12.6 px where the real figure was 19.1 px.

## The stack and the uprights can have different cameras

An earlier version of this doc insisted on "one camera for the whole case" and
treated pitching only the pile as a dishonest shortcut. **The user rejected
both parts of that, and they are right:**

> "the pitch shouldn't be the same for the upright and stack. why can't you use
> the prototype I liked?"

Two facts make this correct rather than a cheat:

1. **A standing book's spine is a flat rectangle facing the room.** Its job is to
   show a title at 27–34 px wide. Pitching it adds only a 13–21 px strip of page
   block, and at 22° it turns every spine into a cream-headed slab — a visibly
   worse shelf, for no gain in legibility.
2. **A lying book is a box whose *top* is the thing you want to see.** The cover
   only exists above φ = 0, so the pile needs a camera the uprights do not.

There is no physical law that a shelf must be drawn from one viewpoint. The
"inconsistency" is only a problem if the two look like they belong to different
rooms, and at 8–24° over a pile they do not — `two-pitch.html` shows the pile
pitched with the uprights at 0°, and it reads as a pile sitting on a shelf.

So the model becomes:

| Part | Camera | Why |
|---|---|---|
| **stack** | pitched, ~8–24° | the cover is the point; without pitch there is no pile |
| **uprights** | 0°, straight on | the spine is a flat title; pain, no gain |
| **board** | follows the uprights | it is the shelf's own surface |

This also **removes the whole trade-off** that dominated the previous sections:
there is no "cost to every standing book" if the standing books are not pitched.
The problem was self-inflicted by insisting on one camera.

The prototype is `prototype/stack-pose/two-pitch.html` — the page the user liked,
with a second slider. The pile still uses `place()`, unchanged: same colours, same
stagger, same per-band yaw. **Do not rebuild that renderer.** The one change is
that `place()` takes an optional per-object camera.

## Decision: pile 10 degrees, uprights 0

**Taken by the user on 2026-12-06: the pile angle is 10 degrees.**

With the cameras split, this costs the standing row nothing — `upright top edge
0.0 css px` at every pile pitch — so the only question is whether the pile reads,
and at 10 degrees it does: 21.9 css px of visible cover on the top band, with the
per-book yaw doing the turning (18 / -9 / 18, a 27-degree neighbour spread).

Values to build against:

| | Value |
|---|---|
| stack pitch | **10°** |
| upright pitch | **0°** (their own camera; the shelf stays flat) |
| per-band yaw | stored per book, the photo's row is 18 / -9 / 18 |
| upright top edge | **0 px** — the uprights are not pitched, so nothing is paid |

That last line is why the earlier "22 degrees" recommendation in this file is
superseded: it existed only because one camera was forced on both. See the
section above.

## Why this is a decision, not a task

There are three coherent answers and they lead to different products:

1. **Give the case a small pitch — about 8° — and let per-book yaw do the work.**
   Measured: 19 px of cover for 12.9 px on the uprights at 25° yaw. The uprights
   gain a thin page-block edge, which is a modest change to the case, not a
   redraw. This is the option the user's own settings point at, and it is the
   cheapest way to get the look in their photos.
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
