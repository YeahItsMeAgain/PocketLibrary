# Ownership — audiobooks

This work lives on `feat/audiobooks` in its own worktree
(`../PocketLibrary-audiobooks`), per `docs/agents/parallel-work.md`. Nothing here
has been written into the main checkout, and `master` is untouched.

| Agent | Owns (writes) | Reads only / must not touch |
|---|---|---|
| audiobooks | `GLOSSARY.md`, `docs/adr/0007`–`0009`, `docs/sources/audiobooks.md`, one row of `docs/sources/README.md`, `prototype/design/listen-lab.*`, `.scratch/audiobooks/**` | `core/**`, `spine/**`, `src/**`, `src-tauri/**`, `scripts/**`, `tests/**` |

`GLOSSARY.md` and `docs/sources/README.md` are shared files: edits are targeted
and re-read before editing, never whole-file writes. If another agent needs
either while this branch is open, the integrator applies the combined edit.

The implementation tickets below will re-open the code directories; when they
do, this table is replaced by a per-ticket one.
