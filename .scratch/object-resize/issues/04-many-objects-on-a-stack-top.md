# 04: Many objects on a stack top

**What to build:** A stack top holds several objects of any kind side by side. Placing or dragging another object onto an occupied top no longer bumps the occupant to the board: the newcomer lands beside existing top objects when the surface has room, and is refused with the numbers when it would overlap a top peer or overhang the top book. `behind`/`front` keep the one-per-anchor bump rule. Backup/restore keeps every top object.

**Blocked by:** 01 (top seating geometry), 02 (scaled widths)

**Status:** resolved — schema 23 partial index excluding `top`, no bump on top, overlap/extent refusals in core+mock (stored-x extent shifted by the reference datum), backup exemption, TS paint settling + drag pinning + commit clamp beside peers. Decorate placement on a full/overhanging spot refuses with numbers (its tap names an exact spot).

- [x] Two and three objects of mixed kinds rest on one stack top at default scale without overlap
- [x] Overlapping a top peer is refused (core and mock), with numbers; the occupant is not bumped
- [x] An object wider than the remaining top surface is refused rather than overhanging; scaled-up objects use their scaled width
- [x] Dragging and decorate-placing onto a stack top settle beside peers without painted overlap
- [x] `behind`/`front` bump behaviour is unchanged
- [x] Backup/restore round-trips multiple top objects on one stack at their scales
