# 01: Scattered leans on the shelf

**What to build:** the lean half of the shelf-dressing spec at `.scratch/shelf-lean-wear/spec.md`. A shelf plans its leans from the row as laid out — not from each book's identity — and applies them before paint. On a normal shelf several books tip onto taller neighbours, in both directions; books with no tall enough neighbour stay upright. The row is never squeezed to make a lean fit.

**Blocked by:** None (can start immediately).

**Status:** ready-for-agent

- [ ] A pure planner takes the ordered spine boxes (id, width, height) and the available width, and returns a lean per book: only onto an adjacent neighbour at least 8px taller, toward the taller neighbour (right on a tie), angle 4–8° derived from the book id, foot-out equal to the height times the sine of the angle, rounded up.
- [ ] At most one lean per pair, and a book that holds a lean never leans itself.
- [ ] A lean that would take the planned row past the available width is dropped; no spine's width is reduced to make one fit; a row that does not fit upright plans no leans.
- [ ] The shelf applies the plan after layout and re-plans when the book list changes or the shelf width changes, clearing previous leans and margins first.
- [ ] Every leaning spine gets its transform origin at the foot corner on the lean side (bottom-right for a right lean, bottom-left for a left lean), so the other foot corner lifts by up to width × sin(angle) and no corner dips below the board; the margin is on the lean side, and books without a lean have no margin.
- [ ] The planner suspends the spine transform transition while it writes, so a re-plan does not animate the row; the row appears already settled before paint.
- [ ] No adjacent spines cross: the smallest horizontal gap between neighbours stays at least 0.9px, and no spine is narrower than its declared width.
- [ ] The binding style no longer derives a lean from the book; the stylesheet has a safe default and the planner is the only writer of the lean value.
- [ ] Unit tests cover the support rule, direction, angle and foot-out, one-lean-per-pair, the fit rule, and determinism. The e2e geometry test is rewritten from the current upright/flush test and passes at the standard viewport.
- [ ] The arrange and presentation specs are updated where they assumed a flush row: a leaning pair's gap is the lean's space, and a rotated spine is measured from its layout box.
