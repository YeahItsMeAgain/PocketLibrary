# Stack-pose prototype (source of the artifact)

`index.html` is the standalone page behind the Kettu artifact
"Stack pose — what your photo needs". Throwaway page, kept as a primary source.

```bash
python3 -m http.server 8788 --directory .scratch/shelf-scenes/prototype/stack-pose
```

## What it shows

The same three books (The Whisper Man, The Collector, Going Postal) in the
pose from the user's photo, drawn four ways with the camera as the only
variable. Orthographic projection: world is `x` right, `y` up, `z` toward the
viewer, and `φ` is the camera's pitch above the board.

- **A** — what B and C draw today: φ = 0, a 5 px (B) / 11 px (C) "cover" strip,
  the prototypes' own seeded pose (0–5 px, 0.5–1.9°).
- **B** — the photo's pose at the same φ = 0: 8° turn, 31 px slide, 18 px proud.
  Only the turn survives, as a 12.6 css px end sliver.
- **C** — the pile alone pitched 22°, shelf left flat. Deliberately
  inconsistent, to show why that is not a shortcut.
- **D** — one camera for the whole case at 22°, to show the bill.

## The finding

Stack misalignment is yaw + x + depth, and at φ = 0 depth contributes exactly
zero and the cover has zero area. It is a **camera** decision before it is an
interaction one. `../../stack-pose.md` has the numbers and the three options.

## Traps to keep

- **A standing book's top edge is its depth (150 px), not its spine width.**
  Using the spine width understates the cost by ~5×.
- Panels A and B use **different** poses. An early draft drew both from the
  photo's numbers and made A look like the prototypes were already staggered.
- `Math.cos(phi)` with phi in degrees renders the whole scene upside down and
  looks plausibly like "a low shelf" — convert to radians at the projection.
