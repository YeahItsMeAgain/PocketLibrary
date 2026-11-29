# 02: Leans hold through a drag

**What to build:** moving a book must not straighten or shake the leans around it. The lifted source is upright in the ghost, using its own unrotated box. While a preview reorders the row, every other spine slides and re-leans in one motion, and the drop settles into the leans the reader saw.

**Blocked by:** 01.

**Status:** ready-for-agent

- [ ] A long-press drag lifts a leaning book as an upright ghost sized to the book's own box, not its rotated bounding box.
- [ ] Before a preview reorder, the drag captures each spine's layout offset and current lean; after the reorder it uses the Web Animations API to animate from the old lean to the new lean while sliding, never replacing the rotation with an upright transform. Positions come from layout offsets, not rotated bounding rects.
- [ ] The same capture and animation run on a cancel and on a drop, so a book returning home and the row settling do not snap.
- [ ] Holding the pointer still at one preview position produces no oscillation: sampled transforms are identical frame to frame.
- [ ] A CSS transition on the lean must not re-trigger on every preview; the drag owns the transform for the duration of the gesture, through WAAPI rather than the stylesheet transition.
- [ ] Dropping commits the order and the row settles into the leans the reader saw, with no snap.
- [ ] Reduced motion skips the slide but still applies the new leans.
- [ ] An e2e drag test with leans present proves no adjacent spines cross and no spine is squeezed after the move, and samples the row during a still hold to prove there is no shake.
