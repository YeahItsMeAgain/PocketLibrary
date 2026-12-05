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

The cover is the subject of the first photo. At φ = 0 it cannot be drawn at
all — not with a smarter drag, and not with a bigger offset. B and C both fake it
with a flat strip (5 px in B, 11 px in C) and neither is a surface.

## What a pitch would cost

Visible cover on a stack, and the top edge a pitch adds to **every standing book
in the library**, both in css px at ×0.62:

| Pitch | Stack's cover | Standing-book top edge | Board top face | Reads as |
|---|---|---|---|---|
| 0° | 0.0 | 0.0 | 0.0 | today |
| 4° | 9.1 | 6.5 | 3.1 | cover still unreadable |
| 6° | 13.6 | 9.7 | 4.7 | cover readable, case barely changes |
| **8°** | **18.1** | **12.9** | **6.2** | **cover readable; tops ≈ 9% of a book's height** |
| 10° | 22.6 | 16.1 | 7.8 | cover clear, tops noticeable |
| 15° | 33.7 | 24.1 | 11.6 | cover dominant, case redrawn |
| 22° | 48.8 | 34.8 | 16.7 | cover dominant, case redrawn |

8° is the smallest pitch where the cover is a readable surface. It is also
where the cost lands on the whole product: every standing spine gains a ~13 px
top edge and the board needs a real top face. That is a change to the case, the
spine art, and the hit-testing — not a stack feature.

## Why this is a decision, not a task

There are three coherent answers and they lead to different products:

1. **Give the whole case an 8° pitch.** Stacks can then be genuinely posed, and
   every standing book is drawn from slightly above. Honest and consistent; the
   largest change, and it re-decides the case ADR by implication.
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

`prototype/stack-pose/index.html` draws the four cases with an orthographic
camera, and every number above is computed in the page from the same constants:

```bash
python3 -m http.server 8788 --directory .scratch/shelf-scenes/prototype/stack-pose
```

Two things are worth checking rather than trusting:

- the page's panels A and B must use the **prototypes'** seeded pose (0–5 px,
  0.5–1.9°) and the **photo's** pose (8°, 31 px, 18 px) respectively — they are
  different, and an early draft wrongly drew both from the photo's numbers;
- the standing-book figure is a book's **depth (150 px)**, not its spine width.
  Using the spine width understates the cost by a factor of five.
