# A moved book keeps its binding

**Status:** fixed, unreleased

## Problem

Moving a book resized and recoloured it. Its spine width, height, lean,
palette and type size all changed with the new slot, so a reshelved book looked
like a different copy.

Reproduction: `tests/e2e/spine-move-stability.spec.ts` moves `Alpha` from slot 0
to slot 2 on one shelf and compares the CSS custom properties the shelf paints
from. On the unfixed code the same book changed from `34px` wide, `210px` tall,
leaning `-2.2deg`, palette `#31283b` to `28px` wide, `228px` tall, upright,
palette `#4e1a23`.

## Root cause

`shelfSpineStyle()` seeded its deterministic binding with the book identity
**plus `slotIndex`**:

```ts
hashString(contentHash || title + authors) + (slotIndex ?? 0) * 2654435761
```

The seed selects width, height, lean, palette and font size, so a new
`slotIndex` produced a different physical book. Placement is not a property of
the volume, and a move must not change it.

A previous fix removed placement from the seed, but the whole merge was
reverted (`364e166`), which restored the `slotIndex` term.

## Fix

- `shelfSpineStyle()` now hashes only the book identity. Placement is
  deliberately absent (`src/library/spine.ts`).
- The canvas Typography face no longer includes `slotIndex` in the book it
  hashes, so the Studio and the shelf read the same binding
  (`src/library/spine/styles.ts`).
- Cloth and Typography now let a short title take its natural height instead
  of growing to absorb the free run. With placement removed, a test book
  landed on a narrower spine and exposed that the title pinned to the head
  while the author sat at the tail, leaving the pair visibly below centre
  (`src/styles/spines.css`).
- The binding is still deterministic: the same book always gets the same
  width, height, lean, palette, type size and ornament, wherever it sits.

Width remains a visual, identity-derived thickness, not a page count.

## Verification

- `tests/e2e/spine-move-stability.spec.ts` performs a real long-press drag,
  proves the slot changed (`data-slot` 0 → 2), and asserts every binding value
  is unchanged.
- `tests/e2e/ui-helpers.spec.ts` asserts `shelfSpineStyle()` is identical at
  slot 0 and slot 7 on another shelf.
- `tests/e2e/spine-presentation.spec.ts` now measures layout offsets instead
  of a leaning book's rotated rect, removes lean for the strip-edge screenshot,
  and treats a 0.8 fill as a rhythm rather than an exact pixel count. The
  visual contract is unchanged; the fixtures no longer depend on slot-derived
  hashes to land on the widths they exercise.
- `npx tsc --noEmit`, `node --test tests/unit/*.test.ts` and the fast
  Playwright set (172 tests, including rearrange, style sync and presentation)
  pass.

The full `./scripts/check.sh` gate stops at the pre-existing structure debt in
`core/src/acquisition/parse.rs` (1,057 lines) and `src-tauri/src/lib.rs`
(1,929 lines, allowlist 1,913), both from the Memory of the World merge; every
stage before Structure passes.

## Files

- `src/library/spine.ts`
- `src/library/spine/styles.ts`
- `src/styles/spines.css`
- `tests/e2e/spine-move-stability.spec.ts`
- `tests/e2e/spine-presentation.spec.ts`
- `tests/e2e/ui-helpers.spec.ts`
