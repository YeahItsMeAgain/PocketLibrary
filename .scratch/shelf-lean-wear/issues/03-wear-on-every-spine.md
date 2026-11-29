# 03: Wear on every spine

**What to build:** the wear half of the shelf-dressing spec at `.scratch/shelf-lean-wear/spec.md`. Every spine looks handled: dust settled on its head, grit and grime at its foot, foxing, sun-fade, dulled gold rules and a chipped head corner. Each book ages differently, the same book always ages the same way, and moving it never makes it older or cleaner. The lifted copy carries the same wear. It is decoration only: it never changes a spine's size, order, or what the reader can read.

**Blocked by:** None (can start immediately).

**Status:** ready-for-agent

- [ ] A pure function derives a book's wear and fade from its existing binding identity only; wear stays between 0.4 and 1, fade is one of 0, 0.5 or 1, and neither changes when the book's slot changes.
- [ ] Every spine renders a decorative dust layer that is hidden from assistive technology, takes no pointer events, sits above generated art and the scrim but below the title, foot and status ribbons, and leaves the title, author and status mark legible.
- [ ] The layers read as age rather than a wash: a pale unequal dust cap on the head with a shadow under it, fine grit, dirt clumped at the foot, two foxing spots, a sun-fade across the top, gold rules that lose opacity with wear, and a chipped head corner on the more faded books.
- [ ] Wear applies to all three spine styles — generated art, cloth and typography — and to every shelf; there is no mode, toggle or per-shelf setting.
- [ ] The drag ghost carries the same wear values as the shelf copy, and its lift filter folds in the wear filter rather than replacing it.
- [ ] Wear changes no spine's width, height, slot order or hit area, and adds no persisted state.
- [ ] Unit tests prove wear is deterministic and slot-independent; an e2e test proves every rendered spine carries the layer, that two books visibly differ, and that the values are unchanged after a real move.
