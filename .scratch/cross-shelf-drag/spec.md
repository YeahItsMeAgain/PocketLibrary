# A direct touch drag between shelves lands the book

**Status:** fixed, unreleased

## Problem

On a touch screen, long-pressing a book and dragging it straight down to the
next shelf did nothing: the book returned to its slot. Moving the finger in a
small circle first made the same move work. Mouse drags always worked, so the
existing Playwright drag tests, which use the mouse, passed.

Reproduction: `tests/e2e/cross-shelf-drag.spec.ts` sends real CDP touch events
(`pointerType: "touch"`), long-presses Alpha on shelf I for 460 ms, then moves
straight down to shelf II and releases. On the unfixed code shelf II keeps its
two books and Alpha stays on shelf I.

## Root cause

The lift adds `html.is-book-dragging`, whose `touch-action: none` stops the
browser from claiming the gesture. But a touch gesture's `touch-action` is
fixed when the finger goes down, and the lift starts 380 ms later. For this
gesture the effective value is still `auto`.

A directly downward drag is therefore recognised as a page scroll. The browser
scrolls, fires `pointercancel`, and `handlePointerUp` treats the cancel as
"return the book". A spin starts with horizontal movement; the page has no
horizontal scroll extent, so no scroll gesture begins and the later pointer
events survive. `pointermove.preventDefault()` cannot stop this either:
only `touch-action` or a non-passive `touchmove` can.

## Fix

`useShelfDrag` registers a non-passive `touchmove` listener for the lifetime of
each press and removes it on cleanup. Once `gesture.lifted` is true it calls
`preventDefault()`, which cancels the browser scroll and keeps the pointer
alive. Before the lift it does nothing, so a normal swipe that starts on a
spine still scrolls the wall. The listener is registered before the first move,
so it is in effect for the whole gesture (`src/library/useShelfDrag.ts`).

## Verification

- The new touch spec fails on the unfixed `useShelfDrag.ts` (shelf II keeps two
  spines) and passes with the fix, including `--repeat-each=3`.
- A second test proves a pre-lift swipe from the same spine still scrolls.
- `npx playwright test cross-shelf-drag rearrange placement windowing` passes
  (16 tests), as do the fast Playwright specs, `npx tsc --noEmit`,
  `npm run build` and `./scripts/android-patch.sh check`.

## Files

- `src/library/useShelfDrag.ts`
- `tests/e2e/cross-shelf-drag.spec.ts`
