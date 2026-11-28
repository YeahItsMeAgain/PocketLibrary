# PocketLibrary

## Agent skills

Installed from [mattpocock/skills](https://github.com/mattpocock/skills) into `.agents/skills/`. Managed by `skills.sh`; update with `npx skills@latest update`, then re-run `npx skills@latest add` to pick up newly added skills.

The engineering skills assume the configuration below. Run `/ask-matt` to pick a skill or flow.

### Issue tracker

Issues and specs are tracked as local Markdown under `.scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five canonical defaults are used: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` at the repo root plus `docs/adr/`. See `docs/agents/domain.md`.

## Releasing

Follow [`docs/updates.md`](docs/updates.md). Cut the APK, updater manifest and GitHub release with `./scripts/release.sh`; do not assemble a release by hand.

## Parallel work

Multiple agents need one worktree each and a file-ownership table; see [`docs/agents/parallel-work.md`](docs/agents/parallel-work.md).

Builds are release-only and host Rust builds share `CARGO_TARGET_DIR=/mnt/ssd2/Projects/cargo-target`; run `./scripts/clean.sh` before handing off. See [`docs/build.md`](docs/build.md#0-build-policy-release-only).
