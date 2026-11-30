# Scattered leans and wear on the shelf

**Status:** ready-for-agent

## Problem Statement

Every spine on the shelf stands upright, flush and evenly clean. The row reads as a diagram of books rather than books: nothing rests on anything, and no volume looks handled. The shelf is the app's main surface, so it is the place where "a Victorian reading room" either feels real or feels like a mock-up.

Two earlier attempts failed in opposite directions. A per-book lean seeded from the book's identity made a rigid spine cross its neighbour, so it was removed and the shelf went fully upright. The upright row is correct but lifeless.

The reader has seen both, plus stacks, a bookend, depth and wear, previewed in the shelf artifact, and chose **scattered leans and wear, without the bookend and without the stack**.

## Solution

Two decorative layers on the shelf, decided from the row as it is actually laid out:

- **Scattered leans.** After the row is laid out, any book whose neighbour is at least 8px taller may tip onto it, at 4–8° from the book's id. Several books do, in both directions, so the row is varied but never random-looking. A book that is held by a lean does not lean itself. A book that cannot reach a tall enough neighbour stays upright.
- **Wear.** Every spine gets age from its own binding seed: dust on the head, grit and foot dirt, foxing, sun-fade, dulled gold, a chipped head corner. Each book wears differently, and the same book always wears the same way wherever it sits.

There are no controls. There is no lean mode, no wear toggle and no per-shelf setting: the shelf always looks like this. Neither layer changes a book's width, height, order or the drag behaviour.

The wedge of empty space under a leaning book is the lean's space, not a bug: a rigid spine pivoting at its foot has to move its foot out by `height × sin(angle)`. Without it the head crosses the neighbour.

## User Stories

1. As a reader, I want some books to tip onto taller neighbours, so that the shelf looks like books that have settled against each other.
2. As a reader, I want the lean to appear on several books in both directions rather than only at the end of the row, so that it reads as a real shelf rather than one broken book.
3. As a reader, I want a leaning book to rest on a neighbour that is actually taller, so that I never see a spine hanging over a shorter book in mid-air.
4. As a reader, I want never to see one spine painted across another, so that the row stays readable.
5. As a reader, I want the wedge under a leaning book to look like the space the lean needs, not like a missing book.
6. As a reader, I want a book that has no tall enough neighbour to stay upright, so that the leans look caused rather than placed.
7. As a reader, I want the same books to lean the same way every time I open the shelf, so that the shelf feels like a physical place and not a new render.
8. As a reader, I want the lean to survive moving another book, so that the row re-settles instead of falling apart.
9. As a reader, I want a moved book itself to keep its width, height and palette, so that it still looks like the same copy.
10. As a reader, I want the shelf to stay packed rather than shrink books to make a lean fit, so that the row never looks squeezed.
11. As a reader on a narrow phone, I want fewer leans rather than narrower books, so that the shelf keeps its proportions.
12. As a reader, I want every spine to look handled: dust where it has settled, dirt where it meets the shelf, so that the books look owned.
13. As a reader, I want the wear to differ from book to book, so that the shelf does not look stamped with one pattern.
14. As a reader, I want the wear to survive a move unchanged, so that a book does not get older or cleaner when I reshelve it.
15. As a reader, I want the gold rules and lettering to look dulled rather than freshly foiled, so that the bindings read as old.
16. As a reader, I want the generated art spines to age with the cloth ones, so that the shelf is consistent.
17. As a reader, I want the wear never to cover or move the title, author or status mark, so that I can still read and scan the shelf.
18. As a reader, I want the lifted book to look the same in my hand as on the shelf, so that the drag does not reveal a cleaner copy.
19. As a reader, I want neighbours to slide and settle without a shake when a book is dropped, so that the lean looks physical.
20. As a reader who prefers reduced motion, I want the row to settle immediately rather than animate, so that the shelf respects my setting.
21. As a reader, I want tapping and long-pressing a leaning book to behave exactly as before, so that the lean is decoration, not a hit target.
22. As a reader, I want the shelf to stay still while I scroll, so that leans are not recomputed on every frame.
23. As a reader on a wide screen, I want the same shelf to keep its character, so that the app does not look like two different products.
24. As a reader, I want an empty shelf to stay empty, so that wear and leans never invent furniture.

## Implementation Decisions

### Shelf dressing module

One new pure module owns both decisions, so the shelf component only applies its result:

```ts
interface SpineBox {
  id: number;
  width: number;
  height: number;
}

interface Lean {
  direction: 1 | -1; // +1 tips right, −1 tips left
  degrees: number;   // 4..8
  footOut: number;   // ceil(height * sin(degrees))
}

planLeans(
  boxes: readonly SpineBox[],
  availableWidth: number,
  gap: number,
): Map<number, Lean>;
spineWear(book: Book): { wear: number; fade: number };
```

`planLeans` rules:

- Walk the row left to right and skip the neighbour after a leaning book. At most one lean per pair, and a book that holds a lean never leans itself.
- A book may lean only toward an adjacent neighbour at least `8px` taller. On a tie, it leans right.
- `degrees = 4 + (id * 7) % 5`, so the angle is varied but stable per book.
- `footOut = Math.ceil(Math.sin(degrees * Math.PI / 180) * height)`.
- Keep a running occupied width of natural spine widths, the measured gap between spines, and each accepted `footOut`. Drop a lean if it would take the row past `availableWidth - 2`. Never reduce a spine's width to make a lean fit; at extreme narrowness the row simply keeps fewer leans, down to upright.
- If the row does not fit even without leans, plan no leans: the existing shrink behaviour at extreme widths is unchanged.

`spineWear` derives `wear` from the same identity hash the binding already uses (`contentHash`, else `title|authors`; never `slotIndex`). `wear` is 0.4–1 so every book looks lived-in; `fade` is 0, 0.5 or 1 and drives sun-fade and the chipped corner. Moving a book must not change either value.

### Applying the lean

The lean is a property of the row, not of a book, so one planner runs per shelf case, after layout:

- The shelf case keeps a ref to its spine strip and runs a layout effect after every change to the book list; a `ResizeObserver` on the strip re-runs it when the shelf width changes. It measures `offsetWidth`, `offsetHeight` and the gap from the mounted spines, calls `planLeans`, then writes each spine's `--lean`, its transform origin at the foot corner on the lean side (`100% 100%` for a right lean, `0% 100%` for a left lean, so the other foot corner lifts by `width × sin(angle)` and no corner dips below the board) and the margin on the lean side (`footOut`). The spine's CSS transform transition is suspended while the planner writes, so a re-plan does not animate every book; the drag's FLIP is the only motion.
- The planner clears its previous lean and margins before measuring, so a re-plan is deterministic.
- The individual `Spine` stops setting `--lean`; the stylesheet's default is `0deg`. `shelfSpineStyle` loses its identity-derived lean value and the "always 0" field; the planner is the single source of truth.
- A layout effect runs before paint, so the row never flashes upright.
- Lean writes are direct DOM writes, not state: no spine re-renders, and a memoised spine is not invalidated by a neighbour leaning.

### Wear

- `SpineFace` renders a decorative dust layer (two grit children). It is `aria-hidden`, absolutely positioned, `pointer-events: none`, and sits above art and scrim but below the status ribbons. The title, author and status mark always stay legible.
- `Spine` and the drag ghost set `--wear` and `--fade` from `spineWear`, so the lifted book is the same age as the one on the shelf. The dust sits at the scrim's stacking level and after it: above generated art and scrim, below the title, foot and status ribbons. The ghost's lift filter must fold in the wear filter rather than replace it.
- The stylesheet layers, in order: foot dirt, dust on the head, the shadow the dust casts, trails running down, sun-fade, two foxing spots, foot grit clumps, crushed head corners; plus a fine grit pattern with a per-book offset. The gold rules lose opacity with `wear`; cloth and art lose saturation and a little brightness.
- Wear applies to every spine style (`art`, `cloth`, `typography`) and to every shelf. There is no `.treat-real` gate.
- No user-visible setting and no per-book data: wear is computed, never stored on the book.

### Interaction with the drag

- The lifted source stays upright in the ghost, as it is today: its own box, no lean.
- The drag moves its FLIP to the Web Animations API. It captures each spine's layout offset and current lean before the preview reorder, then animates `translate(dx, dy) rotate(oldLean)` to `rotate(newLean)`. A CSS transition re-triggers on every preview and reads as a shake; a plain transform replacement straightens a leaning book mid-slide. Positions come from layout offsets, not the rotated bounding rect.
- The same capture runs on a cancel and on a drop, so a book returning home and the row settling use one animation path instead of snapping.
- The source's neighbours may lean differently after the preview; that is expected. On drop the row keeps the lean the user saw.
- Reduced motion skips the FLIP animation; leans still apply instantly.

### Constraints

- Lean and wear never change `--w`, `--h`, the slot order, `data-slot`, or the hit area.
- No new persisted state, no schema change and no platform-adapter change.
- The shelf's existing furniture, lamp, gold rules and case are untouched.

## Testing Decisions

Good tests assert what the reader can observe: spine boxes in the DOM, their computed lean, their gaps, and the values that survive a move. They do not assert the planner's internals or CSS declarations.

### Unit seam: the dressing module

`tests/unit/shelf-dressing.test.ts`, in the style of `spine-layout.test.ts`:

- Support rule: a lean only onto a neighbour at least 8px taller; no lean onto a shorter one; upright when neither neighbour qualifies.
- Direction: toward the taller neighbour, right on a tie.
- Angle: always 4–8°, stable per id.
- `footOut`: equals `ceil(height * sin(degrees))`.
- One lean per pair: the holding book is never also a leaning book.
- Fit: the planned occupied width never exceeds the available width; a row that only fits upright plans no leans.
- Determinism: the same boxes produce the same plan.
- Wear: `wear` is 0.4–1, `fade` is one of 0/0.5/1, both are stable across `slotIndex` changes and equal for the same book identity.

### E2E seam: the rendered shelf

`tests/e2e/shelf-lean.spec.ts`, rewritten from the current upright/flush regression test, reusing its polygon and `minGap` helpers:

- On a shelf wide enough to hold the row, some spines lean and both directions occur; on a row too narrow for them, leans drop out while the spines keep their widths.
- Every leaning spine's support neighbour is at least 8px taller, measured from layout boxes.
- No spine paints over its neighbour: `minGap >= 0.9` for every adjacent pair.
- A leaning spine's pivot corner rests on the board (the lowest point of its quad within 1.5px of the strip's bottom) and no corner dips below it; the other foot corner may lift by up to `width × sin(angle)`. Its reserved margin is on the lean side; upright spines have no reserved margin.
- The arrange and presentation specs are updated where they assumed a flush row: a leaning pair's gap is the lean's space, and a rotated spine is measured from its layout box, not its transformed bounding rect.
- No spine is squeezed to make a lean fit: each spine's `offsetWidth` equals its `--w`.
- After a real long-press drag that changes the order, the row still satisfies every rule above.
- Wear: every spine has the dust layer; `--wear` and `--fade` are unchanged after moving that book (extending `spine-move-stability`).
- The dust layer does not affect layout: `pointer-events: none`, and removing it from the comparison changes no spine box.

Prior art: `shelf-lean.spec.ts` (geometry), `spine-move-stability.spec.ts` (a move must not change the binding), `spine-presentation.spec.ts` (layout offsets, not rotated rects), `ui-helpers.spec.ts` (pure-function assertions).

## Out of Scope

- The stack of books lying flat, the brass bookend, depth and any version selector: previewed and rejected for the app.
- A lean mode control, a wear toggle, or per-shelf settings.
- Leans across shelves, or a book leaning on an empty shelf's wall.
- New generated spine art or a spine-specific render; the existing art is aged, not replaced.
- Wear on the case, lamp, board or plinth; the shelf's furniture stays as it is.
- Release notes and the version bump.

## Further Notes

- The approved reference is the shelf artifact, version 8 (**Shelf — move, scattered leans, and versions**). Its lean planner, wear layers and drag FLIP are the source of the rules above; the artifact's bookend, stack, depth and version buttons are not part of this spec. The artifact's `shelf-drag.html` is the primary source.
- This spec supersedes the "spines stay upright and flush" decision in `tests/e2e/shelf-lean.spec.ts` and the "always 0" comment on `shelfSpineStyle`. The upright row's fixes that are still needed are kept: the un-leaned own-box measurement for the drag ghost, and preserving the lean through the FLIP transform.
- Add **Lean** and **Wear** to `GLOSSARY.md` when the code lands.
- A leaning book's head is what meets its support; the support's top does not have to be flat.
- The row is not re-planned on scroll: the planner only runs on book changes and shelf resizes.
- Once implemented, `./scripts/check.sh` is the gate; the e2e viewport should be narrow enough to prove that leans drop out before any spine shrinks.
- **Parallel ownership.** Tickets 01–04 ran in separate worktrees. Ticket 01 owned the planner and the shelf application, 02 the drag hook and its drag specs, 03 the spine face and wear stylesheet, and 04 the gate and vocabulary; shared files had one writer at a time. The integrator merged the branches and resolved the seams, rather than two agents editing one shared file.
