# PocketLibrary

## Before you change code

Run `./scripts/check.sh` (`--help` for the stages). It is the one gate.

Code and tests live in these places:

- Seam: `src/platform/` only (contract `types.ts`, browser mock `mock/`).
- `core/` headless Rust catalog. `spine/` engine. `src-tauri/` shell.
- Tests: `tests/e2e/`, `core/tests/`, `#[cfg(test)]` modules beside Rust code.
- Terms: [`GLOSSARY.md`](GLOSSARY.md). Decisions: [`docs/adr/`](docs/adr/).
  Build and style: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Agent skills

Installed from [mattpocock/skills](https://github.com/mattpocock/skills) into `.agents/skills/`. `skills.sh` manages them. Update with `npx skills@latest update`. Then run `npx skills@latest add` to pick up newly added skills. The pstack skills `no-prose`, `technical-writing`, and `principle-encode-lessons-in-structure` in the same folder are vendored copies from `cursor/plugins`.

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

Release notes are for the person using the app, not for developers. Open plain. Use `## What you'll see`. Put the mechanism only below `## Why it happened` or `## Numbers`. `npm run check:docs` enforces this for the published version. See the notes style in [`docs/updates.md`](docs/updates.md).

## Parallel work

Multiple agents need one worktree each and a file-ownership table; see [`docs/agents/parallel-work.md`](docs/agents/parallel-work.md).

Builds are release-only. Host Rust builds share `CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target` (`<root>/core`, `<root>/spine`). Run `./scripts/clean.sh --all` before handing off. See [`docs/build.md`](docs/build.md#0-build-policy-release-only).
