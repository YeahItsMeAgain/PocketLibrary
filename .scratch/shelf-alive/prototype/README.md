# Shelf scene prototype

Throwaway UI prototype for the question: when a shelf can hold stacks and objects,
does it feel better as **B — ordered** or **C — free**?

Two self-contained pages, the same scene and visual language, different model:

- `ordered.html` — the shelf is an ordered list of groups: a run of standing
  books, a stack, an object, or a gap. Groups can carry a `top` object (resting on
  a stack) and a `front` object (overlapping, no width).
- `free.html` — the shelf is a surface. Every item has an `x`, a depth and, for a
  stack, a list of books. Drag anything anywhere.

`index.html` hosts both in an iframe with a floating switcher (`?variant=b|c`,
arrow keys). `BRIEF.md` is the shared brief the two pages were built from.

## Run

```bash
python3 -m http.server 8765 --directory .scratch/shelf-alive/prototype
```

Open <http://localhost:8765/>. Use the bottom pill or `←` / `→` to flip.

## What to judge

- Does the shelf read as a real shelf, or a diagram?
- Can you tell what is where without reading the dev panel?
- Does making a stack and moving an object feel direct?
- Which model would you want to live with after the novelty?

The dev panel in each page prints the underlying state after every action. Both
pages start from the same scene, so the difference is the model, not the contents.

## Not in scope

Persistence, tests, accessibility, real book data, real generated spine art, and
the migration of the existing shelves. This is a look-and-feel question only.

The winning model gets folded into a real spec and tickets; the pages themselves
are kept as a primary source, not merged.
