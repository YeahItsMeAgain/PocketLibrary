# Parallel work

Rules for two or more agents working in PocketLibrary at the same time. The goal
is a conflict-free merge and one green gate, not maximum parallelism.

## One worktree per agent

Use a separate git worktree for any task that touches more than one file (or
runs a dev server / Playwright):

```bash
git worktree add ../PocketLibrary-<task> -b <task>
```

Do not share a checkout for multi-file work. Each worktree has its own
`node_modules`, `dist/`, `test-results/` and dev server. Host Rust builds do
**not** get their own `target/`: point them at the shared root so worktrees
reuse one cache instead of multiplying 7-8G trees.

```bash
export CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target/core   # core/
export CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target/spine  # spine/
```

`scripts/check.sh` sets this itself (`POCKETLIBRARY_TARGET_DIR` overrides it).
Cargo serialises concurrent builds on `<root>/<crate>/debug/.cargo-lock`, so two
agents' builds queue rather than collide, and a shared cache is safe to
reclaim with `./scripts/clean.sh --shared` (it holds that lock while
deleting). Android output stays in the checkout: the Gradle/Tauri build expects
`src-tauri/target` and `src-tauri/gen/android/app/build`. See
[`docs/build.md`](../build.md#0-build-policy-release-only). Reading the main
checkout is fine; writing to another agent's worktree is not.

## Write an ownership table before starting

Before the first edit, put the table in the task/handoff note. Every file that
will be modified has exactly one owner.

| Agent | Owns (writes) | Reads only / must not touch |
|---|---|---|
| A | `core/src/migrations.rs`, `core/tests/command_api.rs` | `latest.json`, `scripts/check.sh` |
| B | `scripts/check-docs.mjs`, `README.md` | `core/**` |
| Integrator | `scripts/check.sh`, final merge commits | — |

A file is either owned by one agent or serialized through the integrator. "No
two agents in the same file" includes shared docs, lockfiles, manifests and
generated files that are tracked.

## Never replace a shared file wholesale

Do not use a whole-file `write` on a shared file (`README.md`, `AGENTS.md`,
`GLOSSARY.md`, `package.json`, `package-lock.json`, `scripts/check.sh`,
`latest.json`, `docs/updates.md`). Use a targeted edit, re-read the file
immediately before editing, and keep the diff to your owned lines. If a shared
file needs coordinated changes, claim it in the ownership table and let the
integrator apply the combined edit.

## Unique dev-server and Playwright ports

`vite.config.ts` and `playwright.config.ts` take the dev server and the
production preview ports from `playwright.ports.ts`, which defaults to `1420`
and `1421`. Give each agent its own pair:

| Agent | Dev | Preview |
|---|---:|---:|
| A | 1420 | 1421 |
| B | 1430 | 1431 |
| C | 1440 | 1441 |

Set `POCKETLIBRARY_DEV_PORT` and `POCKETLIBRARY_PREVIEW_PORT` in that worktree
whenever you run Playwright; do not edit the defaults per worktree, so the two
files merge unchanged. Do not point one agent's Playwright run at another
agent's server, and do not set `reuseExistingServer` loose in a shared
checkout. Run the full suite once at integration, not in every worktree at the
same time.

## Generated directories are not shared state

`src-tauri/gen/android`, `dist/`, `public/pdfjs/`, `node_modules/`, `target/`,
`perf/.build/`, `test-results/`, `playwright-report/` and `latest.json` are
build outputs. Never copy, merge or hand-edit them from another agent's tree.
Rebuild them in your worktree with the documented script. For the tracked
`src-tauri/gen/android` tree, run `scripts/android-patch.sh` (or
`scripts/android-build.sh`) rather than merging generated Gradle files by hand.

## One integrator runs the gate and commits

Workers leave their changes uncommitted and report. A single integrator:

1. reviews the ownership table and applies or merges the changes;
2. resolves shared-file edits with the file's owner;
3. runs `./scripts/check.sh` (or `./scripts/check.sh full` for a release) and
   `./scripts/release-check.sh` when preparing a release;
4. makes the commit(s).

Workers do not push or commit unless the task explicitly assigns it. If the gate
fails, the failing stage's owner fixes it; the integrator does not paper over it.

## Handoff note

A worker's report should name the worktree/branch, the files changed, the
commands run and their results, any known failures, and the ports it used. That
is enough for the integrator to finish without guessing.

Before handoff (or after merging a branch), run `./scripts/clean.sh --all` to
drop per-checkout debug output, the shared target's debug dirs and merged
worktrees whose branch is already in `master`, and old temp APKs. `--dry-run`
prints the plan first; branches are kept, debug profiles only (never
`target/release` in a live checkout), and a worktree with a running process, a
dirty tree or an unmerged branch is reported and skipped.

## Several agents on one scratch prototype

Throwaway HTML prototypes (`.scratch/*/prototype/*.html`) do not get a worktree
each. They are single self-contained files served from one static server, and
the whole point is to look at the *same* page together. That makes them a shared
file, and a shared file has one rule:

**One agent edits a given prototype file at a time.** Read-modify-write from two
agents silently corrupts a line; it has already happened once here. If two tasks
both need `free.html`, serialise them: the second agent designs against a
standalone copy in `/tmp` (its own lab page with the same markup and background)
and holds its patch until the first reports done. Tell each agent explicitly
whether it may touch the file.

Practical rules that worked:

- Give each agent a disjoint surface where possible (`free.html` vs
  `ordered.html`), and say so in the brief.
- An agent that must edit a *shared* file re-reads it immediately before each
  edit, makes small targeted string replacements that must match exactly once,
  and never rewrites a whole file. An owner applies "design in `/tmp`, patch in
  one shot" for anything cosmetic like artwork.
- Do not bump the same cache-buster (`index.html?v=N`) from two agents. The
  integrator bumps it once, after both land.
- The test harness is the integrator's, not a worker's: workers read it and run
  it, they do not edit it to make their change pass.

## Agents that look at screenshots need an image budget

An agent comparing renders can burn a model's whole per-request image limit
(100) across a long session and then fail outright — a real failure here, not a
hypothetical. When a task is visual:

- Tell the agent its image budget up front (e.g. "at most 8 screenshots total").
- Prefer ONE contact sheet (several panels in a single image) over a screenshot
  per tweak.
- Ask it to describe what it *sees* feature by feature, not to claim a feature
  because the markup contains it. A path for a "brow ridge" that is invisible at
  real size is not a brow ridge.
