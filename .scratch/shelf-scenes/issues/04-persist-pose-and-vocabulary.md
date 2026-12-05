# 04: Persist pose, and the vocabulary

**Status:** ready-for-agent
**Blocked by:** 01 (needs `foot_offset` to exist)

## What to build

Store the pose the reader set, and make the project's words agree with the shelf
it now has.

## Persistence

Leans are computed from the row (`planLeans`) and are **not** stored — that is
correct and must stay true. Wear is computed from a book's identity
(`spineWear`) and is **not** stored. But `foot_offset` is a deliberate choice the
reader made, so it must survive an app restart.

- Add `foot_offset` to the book's row with a default of `0`, so an existing
  library reads as a flush row and nothing changes on upgrade.
- It must survive: moving the book within the shelf, moving it to another shelf
  (decide: keep or reset — say which and why), a metadata refresh, and a
  re-scan. A refresh must not reset it.
- A deleted shelf or a book leaving the library must not leave an orphan.

Write the migration note in this ticket before coding: it is additive with a
default, so it should be a single `ALTER TABLE ... DEFAULT 0`, but confirm the
schema's pattern rather than assuming.

## Vocabulary

Add to `GLOSSARY.md` and the domain docs, and use these words everywhere:

- **Pose** — how a book sits on its shelf: its lean, its wear and its foot
  offset. Pose is not placement.
- **Placement** — which shelf a book is on and its order there. This already
  exists; do not overload it.
- **Foot offset** — how far a book's foot is slid from its slot's natural edge.
- **Shelf object** — already agreed; not "decoration".
- **Room** — already agreed; not "capacity". If ticket 03 changes `capacity` to a
  width budget, the reader-facing word is **room**.

Remove any documentation left behind by the "upright and flush" stopgap that now
contradicts the shipped lean work. Specifically: a note claiming the shelf has no
spine lean is stale — leans shipped on 2026-11-30 in commits `91c46b4`,
`cefad30`, `7dd8ed7`, `3c65779`.

## Verification

- A test that writes a non-zero `foot_offset`, restarts the store, and reads it
  back.
- A test that a metadata refresh and a re-scan leave `foot_offset` unchanged.
- A test that an upgraded database (pre-column) reads every `foot_offset` as `0`
  and renders the identical flush row.
- `node scripts/check-docs.mjs` passes, and no doc still says the shelf cannot
  lean.

## Notes

The prototype's dev panel is the reference for what the reader can inspect: it
printed the full state after every action, which is how most of these bugs were
found. Consider keeping an equivalent debug surface behind a flag.
