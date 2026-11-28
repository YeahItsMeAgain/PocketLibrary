# PocketLibrary

## Before you change code

Run `./scripts/check.sh` (`--help` for the stages); it is the one gate.
Where things live: `src/platform/` is the only UI↔native seam (wire contract in
`types.ts`, browser mock in `mock/`), `core/` is the headless Rust catalog,
`spine/` is the engine and `src-tauri/` the shell; tests live in `tests/e2e/`,
in `core/tests/` and in `#[cfg(test)]` modules beside the Rust code. Domain terms
are in [`GLOSSARY.md`](GLOSSARY.md), decisions in
[`docs/adr/`](docs/adr/), and build plus style rules in
[`CONTRIBUTING.md`](CONTRIBUTING.md).

## Agent skills

Installed from [mattpocock/skills](https://github.com/mattpocock/skills) into `.agents/skills/`. Managed by `skills.sh`; update with `npx skills@latest update`, then re-run `npx skills@latest add` to pick up newly added skills.

The engineering skills assume the configuration below. Run `/ask-matt` to pick a skill or flow.

### Issue tracker

Issues and specs are tracked as local Markdown under `.scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five canonical defaults are used: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` at the repo root plus `docs/adr/`. See `docs/agents/domain.md`.

### Source research

`docs/sources/` records what each site tracked by open-slum.org exposes over
HTTP and how it could extend acquisition. Start at `docs/sources/README.md`; the
engineering seam is `docs/sources/extending-acquisition.md`. For new API
research, use the `api-research` skill.

## Releasing

Follow [`docs/updates.md`](docs/updates.md). Cut the APK, updater manifest and GitHub release with `./scripts/release.sh`; do not assemble a release by hand.

Release notes are written for the person using the app, not for developers: a plain opening, `## What you'll see`, and the mechanism only below `## Why it happened` / `## Numbers`. `npm run check:docs` enforces this for the published version — see the notes style in [`docs/updates.md`](docs/updates.md).

## Parallel work

Multiple agents need one worktree each and a file-ownership table; see [`docs/agents/parallel-work.md`](docs/agents/parallel-work.md).

Builds are release-only and host Rust builds share `CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target` (`<root>/core`, `<root>/spine`); run `./scripts/clean.sh --all` before handing off. See [`docs/build.md`](docs/build.md#0-build-policy-release-only).
