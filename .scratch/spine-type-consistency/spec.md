# One type layout across Art, Cloth and Typography

**Status:** fixed, unreleased

## Problem

The three spine faces disagreed on type direction and author placement:

- Art read top-down and put the human author horizontally in the bottom 30%.
- Cloth drew its author bottom-up inside the title block.
- Typography drew its author top-down but still inside the title block.
- On the shelf, Cloth and Typography rendered the author as vertical text
  inside the run, while Art used the foot.

The user asked for Cloth and Typography to read and place the author exactly
like Art.

## Fix

- `drawCloth` now returns `textOrientation: "top-down"`, the same as Art and
  Typography.
- All three faces use the same title area (head to 70% - 4px) and the same
  horizontal foot author helper, `drawFootAuthor`. The full name is set over
  two balanced lines in the bottom 30%, not a vertical surname in the run.
- On the shelf, `.spine-foot` now renders for every face (author and label
  chips), `.spine-text` ends at 70% + 4px for every face, and a short title is
  centred on every face. The old non-Art vertical `.sa` and the duplicate
  label band are gone.
- The Studio canvas and the DOM now share the layout, so the style tiles and
  the shelf match.

## Verification

- `tests/e2e/spine-studio.spec.ts` asserts both faces are `top-down`, the title
  stays above 70%, and the author sits in the bottom 30%.
- `tests/e2e/spine-presentation.spec.ts` asserts the shelf `.spine-text` ends at
  70% + 4px, the author is horizontal in the foot, labels are in the foot, and
  the drag ghost carries the same foot.
- `npx tsc --noEmit`, the two focused specs (49 tests) and the full fast gate
  pass.

## Files

- `src/library/spine/styles.ts`
- `src/library/Shelf.tsx`
- `src/styles/spines.css`
- `tests/e2e/spine-studio.spec.ts`
- `tests/e2e/spine-presentation.spec.ts`
