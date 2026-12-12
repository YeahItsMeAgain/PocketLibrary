# 02: Stored object scale with depth-bar slider

**What to build:** Every shelf object carries a stored uniform scale (percentage, default 100, bounded 40–200). The depth bar for a selected object offers a slider; changing it resizes the painted object at preserved aspect, persists across restart/move/backup, is undoable, and a board object that outgrows the shelf's room or would paint over a neighbour is refused with the numbers. Effective size (scaled) feeds room, overlap, paint and drag geometry everywhere.

**Blocked by:** None (can start immediately)

**Status:** resolved — schema 22 `scale_pct`, core+mock resize setter with scaled room/paint refusals, backup round-trip, depth-bar slider (one commit on release, bar closes so the Undo receipt shows), undo restores scale.

- [x] Scale persists per object through restart, shelf move, depth move and backup/restore
- [x] Slider resizes live at preserved aspect between 40% and 200%; one commit on release; cancel/leave restores
- [x] Board room and paint-overlap refusals use scaled widths with needed/free numbers, in core and mock alike
- [x] Resize is undoable; undo restores the previous scale
- [x] Out-of-range scale values are refused by core and mock validation
- [x] Existing objects at 100% paint identically to before (behaviour-preserving at default)
