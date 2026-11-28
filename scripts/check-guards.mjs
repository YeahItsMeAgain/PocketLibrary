#!/usr/bin/env node
// Guards the two CONTRIBUTING.md rules that a reviewer cannot reliably catch by
// reading a diff, because the violation is elsewhere in the tree:
//
//   1. The UI reaches the native side only through `src/platform/`. A component
//      that imports `@tauri-apps/*` directly works on device and breaks the
//      browser mock, silently.
//   2. No credentials are committed. `.gitignore` covers the usual file names,
//      but a key pasted into a source file or a doc bypasses it.
//
// Only tracked files are read, so build output and node_modules are out of
// scope by construction. Exit code is 1 on the first category that fails.

import { execFileSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const MAX_BYTES = 2 * 1024 * 1024;

const failures = [];

function trackedFiles() {
  return execFileSync("git", ["ls-files", "-z"], { cwd: ROOT, encoding: "utf8" })
    .split("\0")
    .filter(Boolean);
}

function readText(file) {
  const full = join(ROOT, file);
  try {
    if (statSync(full).size > MAX_BYTES) return null;
    const text = readFileSync(full, "utf8");
    return text.includes("\0") ? null : text;
  } catch {
    return null;
  }
}

/* --------------------------------------------------- one native boundary */

// Third-party code under src/vendor is vendored upstream and is not ours to
// police; the rule is about our own components.
function isOurWebCode(file) {
  return file.startsWith("src/") && !file.startsWith("src/vendor/");
}

const DIRECT_NATIVE = /from\s+["']@tauri-apps\//;

function checkNativeBoundary(file, text) {
  if (!isOurWebCode(file)) return;
  if (file.startsWith("src/platform/")) return;
  if (!DIRECT_NATIVE.test(text)) return;
  const line = text.split("\n").findIndex((row) => DIRECT_NATIVE.test(row)) + 1;
  failures.push(
    `${file}:${line} imports a @tauri-apps module directly; go through the ` +
      "typed adapter in src/platform/ so the browser mock keeps working",
  );
}

/* ------------------------------------------------------------- secrets */

// Patterns chosen to be specific enough to keep false positives at zero. A
// generic "password =" match would fire on every settings form in the repo.
const SECRETS = [
  [/-----BEGIN (?:RSA |EC |OPENSSH |DSA |PGP )?PRIVATE KEY-----/, "a private key block"],
  [/\bAKIA[0-9A-Z]{16}\b/, "an AWS access key id"],
  [/\bghp_[A-Za-z0-9]{36}\b/, "a GitHub personal access token"],
  [/\bgithub_pat_[A-Za-z0-9_]{60,}\b/, "a GitHub fine-grained token"],
  [/\bxox[baprs]-[A-Za-z0-9-]{10,}\b/, "a Slack token"],
  [/\bsk-(?:live|test)_[A-Za-z0-9]{16,}\b/, "a Stripe secret key"],
];

const FORBIDDEN_NAMES = [
  [/\.(?:keystore|jks|pem|p12|pfx)$/i, "a key or certificate store"],
  [/(?:^|\/)keystore\.properties$/, "the Android signing config"],
  [/(?:^|\/)\.env(?:\.|$)/, "an environment file"],
];

function checkSecrets(file, text) {
  for (const [pattern, label] of FORBIDDEN_NAMES) {
    if (pattern.test(file)) {
      failures.push(`${file} is ${label} and must not be tracked`);
    }
  }
  if (text === null) return;
  for (const [pattern, label] of SECRETS) {
    const match = text.match(pattern);
    if (!match) continue;
    const line = text.slice(0, match.index).split("\n").length;
    failures.push(`${file}:${line} looks like ${label}`);
  }
}

/* --------------------------------------------------------------- report */

const files = trackedFiles();
for (const file of files) {
  const text = readText(file);
  checkSecrets(file, text);
  if (text !== null) checkNativeBoundary(file, text);
}

if (failures.length > 0) {
  console.error(`guard check failed (${failures.length}):`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}

console.log(
  `guard check passed: ${files.length} tracked files, no direct native imports ` +
    "outside src/platform/ and no committed credentials",
);
