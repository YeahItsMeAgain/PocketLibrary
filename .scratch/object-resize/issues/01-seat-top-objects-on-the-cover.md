# 01: Seat top objects on the cover

**What to build:** An object resting on a stack (`top` depth) stands on the top book's cover: base inset at mid-cover with cover visible in front of it, base turned and foreshortened with the top band's yaw, verticals vertical, grounded by a contact shadow on the cover instead of the detached drop shadow. The same seating shows in settled paint, drag preview, decorate preview, and while the top band is being turned. Existing top objects keep their place along the book.

**Blocked by:** None (can start immediately)

**Status:** resolved — mid-cover contact (`topObjectSeatPx`/`topObjectBottomPx`), `skewY+scaleX` plane, contact pool; polygon e2e in shelf-stacks, ride-turn in shelf-objects, decorate-on-top in decorate. The pile svg's foot pad (1–2px) is corrected in the CSS-facing seat.

- [x] Frame and photo bases lie on the cover polygon (both corners and centre within ~1.5px) at top-band yaws −45°, −9°, 0°, 18°, 45°, settled
- [x] Base direction follows the cover's projected length direction; width foreshortens with yaw; no whole-box rotation
- [x] Contact is inset on the cover, not on the front lip; cover is visible in front of the base
- [x] Contact shadow lies on the cover under the base; no detached rectangular shadow for `top` objects
- [x] Drag and decorate previews land within ~1.5px of the settled seat
- [x] Turning the top band carries the object with no seat jump at commit
- [x] The old scalar-seat assertions are replaced by polygon assertions; phone-size screenshots checked before/after
