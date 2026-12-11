#!/usr/bin/env node
// Keep modules small and keep the crate dependency arrows pointing one way.
//
// Size budgets are warnings, not style points: a file that crosses 600 lines
// (TypeScript) or 800 lines (Rust) should have a split in mind, and a file that
// crosses 1,000 lines must be allowlisted with a follow-up. The allowlist also
// pins the current size of each entry so a "temporary" exemption cannot quietly
// become the next 3,000-line file.
//
// Dependency direction:
//   core      -> no Tauri, no spine (headless and testable on a host)
//   spine     -> no core, no src-tauri (engine crate is standalone)
//   src-tauri -> may depend on both (it is the shell)
//
// Usage: node scripts/check-structure.mjs
// Exit code is 1 for a new size violation or a broken boundary.

import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Rules are ordered; the first matching rule wins. */
const RULES = [
  {
    label: "web",
    roots: ["src"],
    extensions: [".ts", ".tsx"],
    warn: 600,
    fail: 1000,
  },
  {
    label: "rust",
    roots: ["core/src", "spine/src", "src-tauri/src"],
    extensions: [".rs"],
    warn: 800,
    fail: 1000,
  },
];

/** Never counted: build output, generated/vendored code and test fixtures. */
const SKIP_DIRS = new Set([
  "node_modules",
  "dist",
  "target",
  "gen",
  "generated",
  "tests",
  "__tests__",
  ".git",
  ".scratch",
  "vendor",
  "coverage",
  "test-results",
  "playwright-report",
]);
const SKIP_FILE = /(?:^|[._-])(?:test|spec)\.[^.]+$|\.d\.ts$/;

/**
 * Files allowed to exceed a budget, with the reason and the follow-up.
 *
 * `baseline` is the line count at the time the entry was written. An entry may
 * grow by GROWTH_SLACK lines before it fails; anything larger must be a new
 * baseline with a review, which keeps exempt files from growing unchecked.
 */
const GROWTH_SLACK = 25;
const ALLOWLIST = [
  {
    path: "src/App.tsx",
    // 2026-12-07: the shelf-scenes room moved the Settings shelf list from a
    // capacity number to shelves with rooms, and the shell grew the refresh
    // plumbing that keeps the wall and the settings view in step.
    baseline: 1007,
    reason: "The shell owns view switching, status, downloads and the shelf-room refresh in one component.",
    followUp: "Extract the shelf-room state and its refresh into a hook beside the wall.",
  },
  {
    path: "src/library/LibraryWall.tsx",
    // 2026-12-07: stacks joined the wall: stack state, refresh and the
    // drag hook's stack wiring are one more concern beside the windowing.
    // 2026-12-08: the add tray's success note/flash, the crisp depth/stack
    // hint, the lean-mode bar and the live lean HUD are the same composition.
    baseline: 1164,
    reason: "The wall owns windowing, drag wiring, stacks and shelf composition in one component.",
    followUp: "Extract the windowing arithmetic into src/library/wallWindow.ts.",
  },
  {
    path: "src/library/useShelfDrag.ts",
    // 2026-12-07: the pile gesture (form / add / reorder / lift-out) and the
    // band ghost joined the foot and reorder gestures in one hook.
    // 2026-12-08: the direct lift (no hold), the drawn-board refusal for a
    // pile the stored plan would accept, and lean mode's live pose drag
    // (spines by direct row re-plan, bands by a preview the pile paints).
    // 2026-12-09: stacking joined Edit mode and the plain wall's rising
    // lift: the lean press now tracks a stack candidate (outline, pill and
    // mid-drag room refusal), a lean release commits through the ordinary
    // stack planner, and a cross-shelf move of an anchored book refuses.
    // 2026-12-10: the press-hold timer lifts a held touch/pen press on a
    // standing book (scroll lock before travel) so vertical cross-shelf
    // drags survive pan-y; mouse presses and bands keep travel-lift.
    baseline: 1828,
    reason: "Every spine gesture shares one pointer lifecycle; splitting mid-gesture would fork the cleanup rules.",
    followUp: "Move the stack drop planner's UI calls into a thin adapter the hook consumes.",
  },
  {
    path: "core/src/api.rs",
    // 2026-12-07: the shelf command surface joined: room, objects, stacks and
    // per-band pose each added their block beside the existing groups.
    // 2026-12-08: delete_shelf joined the same group; api/shelf.rs remains the
    // follow-up.
    // 2026-12-09: styled placement and the framed-photo update joined the
    // shelf group; api/shelf.rs is now the overdue split.
    baseline: 1158,
    reason: "One command dispatcher over one Service; grouping by feature is the existing seam.",
    followUp: "Split the shelf group into api/shelf.rs when the next feature lands.",
  },
  {
    path: "src/platform/types.ts",
    // The platform seam's type file. Every feature that crosses the Tauri
    // boundary adds its own interfaces and commands here, so the count only
    // grows; the shapes themselves are mirrored in Rust and held by
    // `scripts/check-contract.mjs`, which is the check that matters.
    // 2026-12-07: the shelf-scenes batch added Shelf.widthPx, Room, ShelfObject,
    // ShelfStack and StackBand plus the eight commands that carry them.
    // 2026-12-09: six marketplace kinds, the cat-print variants and the
    // framed-photo dressing (schema 20) joined the same seam.
    // 2026-12-11: word lookup added DefineOutcome/DefineSense and the
    // defineWord command to the same seam.
    // 2026-12-11 (ticket 11): the rebased master file already stood at
    // 1258 lines (2 past the old limit); the dictionary pack id joined
    // PackBundleId on the same line, so the baseline rises to meet the
    // file as rebased, with no net growth from ticket 11 itself.
    // 2026-12-11: the framed-photo shell decode (decodePictureImage)
    // joined the seam on top of the rebased pack file.
    baseline: 1271,
    reason:
      "One interface block per platform command, and every feature adds commands; splitting by feature would scatter the seam's contract across files and weaken the contract check, which reads this exact path.",
    followUp:
      "Generate the TypeScript interfaces from the Rust models (a small serde-to-TS emitter) so the file shrinks to the command table and the mirror cannot drift.",
  },
  {
    path: "src/platform/mock/platform.ts",
    // Fixtures moved out to src/platform/mock/fixtures.ts on 2026-11-28, which
    // took the module from 2,665 to 1,899 lines. Narration pairing added its
    // candidates, merge and unpair bodies on 2026-11-29, the alignment command
    // group now spreads its own module into the same object, the text
    // candidates command for connecting a text Book to an audio one joined on
    // 2026-11-30, the background tidy request followed the same day, and the
    // per-book lean commands and the stored foot offset joined on 2026-12-06.
    // 2026-12-07: shelf capacity became room (ticket 06); the three shelf
    // command bodies stayed in the closure and their room helpers moved to
    // src/platform/mock/shelves.ts. Shelf objects (ticket 02) moved their
    // command bodies to src/platform/mock/objects.ts, but the closure still
    // seeds and persists the list and drops objects with a deleted book.
    // Stacks (ticket 03) moved their command bodies to
    // src/platform/mock/stacks.ts; the closure still seeds and persists the
    // pile list, drops piles with a deleted base and offers `on-top`.
    // 2026-12-09: moveBook's anchored-object refusal joined the closure.
    // 2026-12-11: the word-lookup mock fixtures joined the closure.
    baseline: 2494,
    reason:
      "Mock command bodies share one closure of library, download, spine, update and diagnostics state, so they cannot be split without threading a context.",
    followUp:
      "Thread a context object through createMockPlatform and extract the spine, enrichment and update command groups into src/platform/mock/*.ts.",
  },
  {
    path: "spine/src/engine.rs",
    baseline: 1189,
    reason:
      "The engine owns model setup, the seven-file pipeline and the chroma-ring pre-ranker that decides crop repairs, all in one module.",
    followUp:
      "Extract the pre-ranker into spine/src/prerank.rs with the decisive-spread constants it shares (RANK_CANDIDATES, RANK_BODY_DILATE), rank_windows and its tests; it needs crop::CropCand and crop_gray, so the seam has to carry those.",
  },
  {
    path: "src-tauri/src/lib.rs",
    // 2026-11-29: narration, candidates, pair and unpair commands joined the
    // existing command surface; alignment status/stop/start commands and the
    // alignment worker setup followed.
    // 2026-12-06: the per-book lean and foot-offset commands, then the four
    // shelf-object commands, then the five stack commands, joined the handler
    // list. Each is a one-line call into `Api`.
    // 2026-12-09: the styled-placement and picture-update commands joined
    // them, still one-line calls into `Api`.
    // 2026-12-11: the define_word command joined the handler list.
    baseline: 2198,
    reason:
      "Tauri entry point: builder, plugin setup, command registration and shared state wiring.",
    followUp: "Move command bodies into feature modules; keep lib.rs to setup only.",
  },
  {
    path: "src/reader/EpubReader.tsx",
    // 2026-11-29: ticket 10 added Follow's per-Book state, sentence tapping and
    // the lit-sentence chase alongside the existing reader lifecycle.
    // 2026-12-11: word lookup joined with the sentence snapshot, pause-on-open
    // and the Define sheet wiring.
    baseline: 1720,
    reason:
      "Single reader surface: epub.js lifecycle, navigation, selection and chrome in one view.",
    followUp:
      "Extract Follow's DOM and chrome into src/reader/FollowLayer.tsx before the next reader feature.",
  },
  {
    path: "spine/src/align.rs",
    // 2026-11-29: the pairing probe (greedy transcript, token match and its
    // tests) joined the CTC aligner behind the same model bundle.
    baseline: 1127,
    reason:
      "The model loader, CTC Viterbi, windowed fallback and the pairing probe share one acoustic-model file.",
    followUp:
      "Extract the pairing probe into spine/src/pairing.rs with the pure token helpers and tests.",
  },
  {
    path: "core/src/download/mod.rs",
    baseline: 1044,
    reason:
      "The download queue, its workers and their host tests share one module after the multi-file narration work.",
    followUp: "Split the queue state machine from the transfer workers.",
  },
  {
    path: "core/src/metadata.rs",
    baseline: 1042,
    reason:
      "Filename and container metadata parsing grew with audiobook chapter detection and their tests.",
    followUp: "Split audio container metadata from filename identity parsing.",
  },
  {
    path: "core/src/models.rs",
    // 2026-11-30: the download request carries the source's jacket URL, and
    // CoverSource gained the AudiobookBay acquisition provenance.
    // 2026-12-07: the shelf-scenes wire models joined: Room, ShelfObject,
    // ShelfStack, StackBand and the object-size table.
    baseline: 1115,
    reason:
      "Wire models for books, narration, playback and downloads are declared together.",
    followUp: "Move the audio and download payloads into their own model modules.",
  },
  {
    path: "core/src/backup.rs",
    // 2026-11-29: archive format additions (multi-file audiobook payloads);
    // 2026-12-06: `book_pose` joins the manifest and both import paths; shelf
    // objects moved their archive code to core/src/backup_objects.rs, so the
    // manifest stays here but the persistence does not. 2026-12-07: stacks
    // joined the manifest the same way (backup_stacks.rs), and the pose
    // helpers absorbed the foot offset beside the lean.
    baseline: 1607,
    reason:
      "Backup format, import/export merge rules and their tests share one file.",
    followUp: "Separate the archive codec from the merge policy module.",
  },
  {
    path: "src/library/DetailPanel.tsx",
    baseline: 1069,
    reason:
      "Detail sheet composes metadata, enrichment, spine and action controls in one view.",
    followUp: "Extract the enrichment and spine sections into their own components.",
  },
  {
    path: "core/src/service/catalog.rs",
    // 2026-11-29: narration and alignment-source projections joined the
    // catalog queries.
    baseline: 722,
    reason:
      "Second review item: catalog queries and row mapping are in one service module (under the 800 budget today).",
    followUp: "Split read queries from write/queue mutations before it crosses 800.",
  },
  {
    path: "core/src/migrations.rs",
    // 2026-12-06: the v12 foot_pose migration and its test pushed the module
    // past 1,000 lines. The historical SQL constants are the bulk of it and
    // never change once shipped; moving them out is the next split, but the
    // shelf tickets all edit this file at once, so it waits for the merge.
    baseline: 1070,
    reason:
      "One step function plus every historical SQL batch and their migration tests share a module; the SQL is immovable history, not logic.",
    followUp:
      "Move the per-version SQL constants to core/src/migrations_sql.rs and read them from there, before the next schema change.",
  },
  {
    path: "src/library/ShelfObjects.tsx",
    // 2026-12-11: the cross-shelf object move (shelfId on moveShelfObject)
    // carried the module past the 1000-line web budget on master itself;
    // allowlisted at its current size rather than split mid-release.
    baseline: 1009,
    reason:
      "Shelf-object views (anchored layer, board slots, previews) and their drag binding share one pointer lifecycle, so the module grew with every depth and drag feature.",
    followUp:
      "Split the board-object slot and the anchored-object views out of the drag binding into sibling modules.",
  },
  {
    path: "src/App.css",
    baseline: 22,
    exempt: true,
    reason:
      "Style entry point: only ordered @import lines, not an implementation module (not size-checked).",
    followUp: "Keep it import-only; put rules in src/styles/*.css.",
  },
];

const WEB_BOUNDARY_FILES = ["src/platform/index.ts", "src/platform/types.ts"];

/** crates that must not appear in a manifest, by name or by path target. */
const CRATE_BOUNDARIES = [
  {
    manifest: "core/Cargo.toml",
    label: "core",
    forbidden: [
      { name: /^tauri(?:-|$)/i, why: "core must stay headless (no Tauri)" },
      {
        name: /^pocketlibrary[-_]spine$/i,
        why: "core must not depend on the spine engine",
        // Host integration tests use the real engine as an oracle; a
        // dev-dependency is not part of core's shipped dependency graph.
        allowDev: true,
      },
    ],
    forbiddenPaths: ["spine", "src-tauri"],
  },
  {
    manifest: "spine/Cargo.toml",
    label: "spine",
    forbidden: [
      {
        name: /^pocketlibrary[-_]core$/i,
        why: "spine must stay independent of the catalog core",
      },
      {
        name: /^pocketlibrary$/i,
        why: "spine must not depend on the src-tauri shell",
      },
    ],
    forbiddenPaths: ["core", "src-tauri"],
  },
];

const failures = [];
const warnings = [];
const notes = [];

function rel(file) {
  return relative(ROOT, file).split(sep).join("/");
}

function lineCount(file) {
  const text = readFileSync(file, "utf8");
  if (text.length === 0) return 0;
  const newlines = text.match(/\n/g);
  return (newlines ? newlines.length : 0) + (text.endsWith("\n") ? 0 : 1);
}

function ruleFor(file) {
  const path = rel(file);
  return RULES.find(
    (rule) =>
      rule.extensions.some((ext) => path.endsWith(ext)) &&
      rule.roots.some((root) => path === root || path.startsWith(`${root}/`)),
  );
}

function walk(dir, out) {
  let entries;
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch {
    return out;
  }
  for (const entry of entries) {
    if (entry.isDirectory()) {
      if (SKIP_DIRS.has(entry.name) || entry.name.startsWith(".")) continue;
      walk(join(dir, entry.name), out);
    } else if (entry.isFile()) {
      if (SKIP_FILE.test(entry.name)) continue;
      out.push(join(dir, entry.name));
    }
  }
  return out;
}

function scanSizes() {
  const files = new Map();
  for (const rule of RULES) {
    for (const root of rule.roots) {
      const absolute = join(ROOT, root);
      let isDirectory = false;
      try {
        isDirectory = statSync(absolute).isDirectory();
      } catch {
        continue;
      }
      const candidates = isDirectory ? walk(absolute, []) : [absolute];
      for (const file of candidates) {
        if (files.has(file)) continue;
        const ruleForFile = ruleFor(file);
        if (!ruleForFile) continue;
        files.set(file, { file, lines: lineCount(file), rule: ruleForFile });
      }
    }
  }
  return [...files.values()];
}

/**
 * Clippy's `unwrap_used` / `expect_used` cannot be enabled crate-wide while
 * integration tests legitimately unwrap: `-D warnings` would fail the gate.
 * Scan request-path source instead (tests are cut at the first `#[cfg(test)]`)
 * and report the baseline without rewriting call sites.
 */
function scanPanics() {
  const findings = [];
  for (const root of ["core/src", "src-tauri/src", "spine/src"]) {
    for (const file of walk(join(ROOT, root), [])) {
      if (!file.endsWith(".rs")) continue;
      const source = readFileSync(file, "utf8");
      const production = source.split(/\n(?=\s*#\[cfg\(test\)\])/)[0];
      production.split("\n").forEach((line, index) => {
        const match = line.match(/\.(unwrap|expect)\s*\(/);
        if (match) {
          findings.push({
            file: rel(file),
            line: index + 1,
            kind: match[1],
            code: line.trim(),
          });
        }
      });
    }
  }
  return findings;
}

function scanBoundaries() {
  for (const boundary of CRATE_BOUNDARIES) {
    const manifestPath = join(ROOT, boundary.manifest);
    let deps;
    try {
      deps = parseCargoDependencies(manifestPath);
    } catch (error) {
      failures.push(
        `${boundary.manifest}: cannot read manifest (${error.message}) — boundary not proven`,
      );
      continue;
    }
    for (const dep of deps) {
      const name = dep.name;
      const pathTarget = dep.path
        ? relative(ROOT, resolve(dirname(manifestPath), dep.path))
            .split(sep)
            .join("/")
        : null;
      for (const forbidden of boundary.forbidden) {
        if (!forbidden.name.test(name)) continue;
        if (forbidden.allowDev && dep.dev) {
          notes.push(
            `${boundary.manifest}: dev-dependency "${name}" allowed ` +
              `(not part of the shipped graph; used by host tests)`,
          );
          continue;
        }
        failures.push(
          `${boundary.manifest}: forbidden dependency "${name}" (${forbidden.why})`,
        );
      }
      if (!dep.dev && pathTarget && boundary.forbiddenPaths.includes(pathTarget)) {
        failures.push(
          `${boundary.manifest}: forbidden path dependency "${name}" -> ${pathTarget}`,
        );
      }
    }
    notes.push(`${boundary.label}: dependency direction ok`);
  }

  // Positive proof that the shell is the only place the two crates meet.
  const shell = parseCargoDependencies(join(ROOT, "src-tauri/Cargo.toml"));
  const shellNames = new Set(shell.map((dep) => dep.name.replace(/_/g, "-")));
  if (!shellNames.has("pocketlibrary-core") || !shellNames.has("pocketlibrary-spine")) {
    warnings.push(
      "src-tauri/Cargo.toml no longer depends on both core and spine — check the shell wiring",
    );
  } else {
    notes.push("src-tauri: depends on core + spine (allowed)");
  }

  for (const file of WEB_BOUNDARY_FILES) {
    const source = readFileSafe(file);
    if (source === null) {
      failures.push(`${file}: cannot read file — React boundary not proven`);
      continue;
    }
    if (/(?:from\s*['"]react(?:-dom)?(?:\/[^'"]*)?['"]|require\(\s*['"]react(?:-dom)?)/.test(source)) {
      failures.push(`${file}: imports React — the platform seam must stay UI-free`);
    }
  }
  notes.push("src/platform: no React imports");

  const spineSpec = readFileSafe("src/spineSpec.ts");
  if (spineSpec === null) {
    failures.push("src/spineSpec.ts: cannot read file — dependency-free check failed");
  } else if (
    /(?:^|\n)\s*import\s|(?:^|\n)\s*export\s[^\n]*\bfrom\s|require\s*\(/.test(
      spineSpec,
    )
  ) {
    failures.push("src/spineSpec.ts: must stay dependency-free (found an import/require)");
  } else {
    notes.push("src/spineSpec.ts: dependency-free");
  }
}

function readFileSafe(file) {
  try {
    return readFileSync(join(ROOT, file), "utf8");
  } catch {
    return null;
  }
}

/** Minimal TOML reader for dependency tables; enough for name + path deps. */
function parseCargoDependencies(manifestPath) {
  const text = readFileSync(manifestPath, "utf8");
  const deps = [];
  let section = "";
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.replace(/\s+#.*$/, "").trim();
    if (!line) continue;
    const header = line.match(/^\[([^\]]+)\]$/);
    if (header) {
      section = header[1].trim();
      continue;
    }
    if (!/(?:^|\.)(?:dependencies|dev-dependencies|build-dependencies)$/.test(section)) {
      continue;
    }
    const dependency = line.match(/^([A-Za-z0-9_.-]+)\s*=/);
    if (!dependency) continue;
    const pathMatch = line.match(/\bpath\s*=\s*"([^"]+)"/);
    deps.push({
      name: dependency[1],
      path: pathMatch ? pathMatch[1] : null,
      dev: section.endsWith("dev-dependencies"),
    });
  }
  return deps;
}

function main() {
  const scanned = scanSizes();
  const allowlisted = new Map(ALLOWLIST.map((entry) => [entry.path, entry]));
  const seenAllowlist = new Set();

  for (const file of scanned) {
    const path = rel(file.file);
    const entry = allowlisted.get(path);
    if (entry) {
      seenAllowlist.add(path);
      const limit = entry.baseline + GROWTH_SLACK;
      if (file.lines > limit) {
        failures.push(
          `${path}: ${file.lines} lines, over its allowlisted limit of ${limit} ` +
            `(${entry.reason} — follow-up: ${entry.followUp})`,
        );
      }
      continue;
    }
    if (file.lines > file.rule.fail) {
      failures.push(
        `${path}: ${file.lines} lines exceeds the ${file.rule.fail}-line limit ` +
          `(${file.rule.label} budget) — split it or allowlist it with a follow-up`,
      );
    } else if (file.lines > file.rule.warn) {
      warnings.push(
        `${path}: ${file.lines} lines is over the ${file.rule.warn}-line ${file.rule.label} warning budget`,
      );
    }
  }

  for (const entry of ALLOWLIST) {
    if (!entry.exempt && !seenAllowlist.has(entry.path)) {
      notes.push(
        `${entry.path}: allowlist entry is stale (file missing or no longer scanned)`,
      );
    }
  }

  scanBoundaries();

  const panics = scanPanics();
  const panicFiles = new Map();
  for (const finding of panics) {
    panicFiles.set(finding.file, (panicFiles.get(finding.file) ?? 0) + 1);
  }
  const topPanicFiles = [...panicFiles]
    .sort((a, b) => b[1] - a[1])
    .slice(0, 5);

  const largest = [...scanned].sort((a, b) => b.lines - a.lines).slice(0, 5);

  console.log("PocketLibrary structure check\n");
  console.log("Budgets:");
  for (const rule of RULES) {
    console.log(
      `  ${rule.label}: warn ${rule.warn} lines, fail ${rule.fail} lines (${rule.roots.join(", ")})`,
    );
  }
  console.log(`  allowlisted files may exceed a budget but not grow by >${GROWTH_SLACK} lines\n`);

  console.log("Largest files:");
  for (const file of largest) {
    const entry = allowlisted.get(rel(file.file));
    console.log(
      `  ${String(file.lines).padStart(5)}  ${rel(file.file)}${entry ? "  (allowlisted)" : ""}`,
    );
  }

  if (ALLOWLIST.length > 0) {
    console.log("\nAllowlist (review items, not failures):");
    for (const entry of ALLOWLIST) {
      console.log(
        `  ${entry.path} @ ${entry.baseline} lines — ${entry.reason} Follow-up: ${entry.followUp}`,
      );
    }
  }

  if (warnings.length > 0) {
    console.log("\nWarnings:");
    for (const warning of warnings) console.log(`  ! ${warning}`);
  }

  if (failures.length > 0) {
    console.log("\nFailures:");
    for (const failure of failures) console.log(`  x ${failure}`);
  } else {
    console.log("\nNo new size violations.");
  }

  console.log("\nBoundaries:");
  for (const note of notes) console.log(`  - ${note}`);

  console.log(
    `\nPanic baseline (advisory): ${panics.length} unwrap()/expect() call(s) in non-test Rust source`,
  );
  for (const [file, count] of topPanicFiles) {
    console.log(`  ${String(count).padStart(3)}  ${file}`);
  }
  if (panics.length > 0) {
    console.log(
      "  Request paths should return typed errors; do not add new unwraps.",
    );
  }

  process.exitCode = failures.length > 0 ? 1 : 0;
}

main();
