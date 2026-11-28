#!/usr/bin/env node
// Checks the contribution rules that only make sense against a range of
// commits, so they belong to a pull request rather than to `check.sh`:
//
//   1. Conventional Commit subjects (CONTRIBUTING.md, "Commits and pull
//      requests"). Merge commits are skipped: "merge: ..." is the repo's own
//      integration style and is not a contribution.
//   2. `prototype/design/` is the visual reference. Editing it to make a feature
//      pass is the failure the rule exists to stop, so a change there warns
//      rather than fails: a deliberate design change is legitimate and a hard
//      block would just teach people to delete the check.
//
// Usage: node scripts/check-pr.mjs <base-sha>   (CI passes the PR base)
// With no base it prints a skip and exits 0, so a local run is harmless.

import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const base = process.argv[2] || process.env.PR_BASE_SHA || "";

const SUBJECT =
  /^(?:feat|fix|docs|test|chore|refactor|perf|build|ci|style|revert)(?:\([a-z0-9./-]+\))?!?: .{3,}/;
const PROTECTED = "prototype/design/";

function git(args) {
  return execFileSync("git", args, { cwd: ROOT, encoding: "utf8" }).trim();
}

if (!base) {
  console.log("commit check skipped: no base sha (pass one, or run it on a pull request)");
  process.exit(0);
}

let range;
try {
  git(["rev-parse", "--verify", `${base}^{commit}`]);
  range = `${base}..HEAD`;
} catch {
  console.error(`commit check: unknown base ${base}`);
  process.exit(2);
}

const failures = [];
const warnings = [];

const subjects = git(["log", "--no-merges", "--format=%s", range])
  .split("\n")
  .filter(Boolean);

for (const subject of subjects) {
  if (!SUBJECT.test(subject)) {
    failures.push(
      `commit subject does not follow Conventional Commits: ${JSON.stringify(subject)}`,
    );
  }
}

const changed = git(["diff", "--name-only", `${base}...HEAD`])
  .split("\n")
  .filter(Boolean);
const design = changed.filter((file) => file.startsWith(PROTECTED));
if (design.length > 0) {
  warnings.push(
    `${design.length} file(s) under ${PROTECTED} changed; it is the visual ` +
      `reference, so confirm the change is deliberate: ${design.slice(0, 5).join(", ")}`,
  );
}

for (const warning of warnings) console.warn(`WARN  ${warning}`);

if (failures.length > 0) {
  console.error(`commit check failed (${failures.length}):`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}

console.log(
  `commit check passed: ${subjects.length} commit subject(s) in ${range} follow ` +
    "Conventional Commits",
);
