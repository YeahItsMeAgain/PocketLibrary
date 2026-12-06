# 04: Persist pose, and the vocabulary

**Status:** resolved — `feat/shelf-scenes-04` (schema 12)
**Blocked by:** 01 (needs `foot_offset` to exist)

## What to build

Store the pose the reader set, and make the project's words agree with the shelf
it now has.

## Corrections from the code (2026-12-06)

These were checked against the real app and win over the prose below.

- **Two documents disagree about where `foot_offset` lives.** This ticket says
  "add it to the book's row"; `../per-book-pose.md` argues pose must **not** ride
  on `books`, because that table has been rebuilt twice (v5, v7). Both are cited
  as authority, so settle it explicitly in a comment: an added column is
  additive and does not itself force a rebuild, but it does put pose on the
  table that gets rebuilt. Prefer a `book_pose` side table if ticket 05 (which
  adds `lean_deg`) has already shipped one — `foot_offset` is the same kind of
  value and belongs beside it. Say which you chose and why.
- **`book_from_row` is positional** (`core/src/service/catalog.rs:607-641`) and
  `BOOK_COLUMNS` (`:19-24`) is its projection. If you do add a `books` column it
  must be **appended** in both, and `core/tests/command_api.rs:69-96` builds a
  `Book` literal that will fail to compile until updated.
- **ADR 0003 says "a fixed number of books"** (`docs/adr/0003-fixed-manual-shelves.md`)
  and `GLOSSARY.md:19-21` repeats it. Ticket 06 makes capacity a width, so this
  ADR and the glossary entry are now wrong. `docs/agents/domain.md:34-39`
  requires an ADR conflict to be surfaced, not silently overridden: update the
  ADR (or add a superseding note) as part of this ticket, and say so in your
  report.
- **The docs gate couples three files**: any schema bump must land in
  `core/src/lib.rs`, `src/platform/mock/fixtures.ts` (`MOCK_APP_INFO`) and
  `tests/e2e/smoke.spec.ts:18` together, or `check-docs`/smoke fail. That will
  already be true when you start; do not un-do it.
- **`scripts/check-docs.mjs` scans a fixed doc list** (`README.md`, `AGENTS.md`,
  `CONTRIBUTING.md`, `GLOSSARY.md`, `docs/*.md`, `docs/agents/*.md`). A stale
  claim in any of those fails the gate; a stale claim in `.scratch/**` is
  advisory only.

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

## Where it lives (decided 2026-12-06)

`book_pose.foot_offset`, not `books.foot_offset`. `book_pose` already exists
(ticket 05) with `lean_deg`, keyed by book id and `ON DELETE CASCADE`, and is
already wired through the service, the command API, the wire type, the mock and
the backup manifest. A foot offset is the same kind of value as a lean — a pose
the reader set — so it belongs beside it; `books` has been rebuilt twice and
pose must not ride on the table that gets rebuilt. The migration is one additive
`ALTER TABLE book_pose ADD COLUMN … DEFAULT 0`, so an upgraded library reads
every book flush with no backfill. It survives a move to another shelf, a
metadata refresh and a re-scan because none of those touch the pose row; it is
dropped with the book by the foreign key's cascade.

Schema version: **12** (ticket 06 took 9, ticket 05 took 10, ticket 02 holds 11).

## Notes

The prototype's dev panel is the reference for what the reader can inspect: it
printed the full state after every action, which is how most of these bugs were
found. Consider keeping an equivalent debug surface behind a flag.
