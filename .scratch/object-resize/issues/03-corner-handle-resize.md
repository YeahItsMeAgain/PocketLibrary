# 03: PowerPoint corner-handle resize

**What to build:** In Edit mode, selecting a shelf object shows a selection frame with corner handles (≥44px touch targets) on its hit layer, including for `behind` objects painted under spines. Dragging a corner scales the object uniformly about its planted base with a live percentage readout, clamped to what the shelf can honour; release commits once through the stored scale, pointer-cancel or Escape restores, and the depth bar/slider from ticket 02 stays in agreement.

**Blocked by:** 02 (stored scale and slider)

**Status:** resolved — 44px handles on the pinned object's hit box (incl. `behind`), bottom-centre-anchored live transform preview + HUD, interior/range clamp live, room/paint refusal at commit with numbers, Escape/pointer-cancel writes nothing.

- [x] Tap-selecting an object in Edit mode shows corner handles; handles never start an object drag
- [x] Corner drag scales uniformly about the planted base, live, with percentage readout; aspect preserved
- [x] Live drag is clamped to case interior and, for board objects, room/neighbour limits; commit refusal carries the numbers
- [x] Release commits one scale write (undoable); cancel/Escape writes nothing
- [x] Touch-dragging a handle at phone size resizes and persists after reload
- [x] Handles work for a `behind` object grabbed through the Edit hit layer
