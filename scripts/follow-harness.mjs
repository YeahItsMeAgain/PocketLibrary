#!/usr/bin/env node
/**
 * Run the Follow diagnosis harness against the real Ready Player One files.
 *
 * The harness is a Playwright spec (`tests/e2e/follow-harness.spec.ts`) that
 * drives the real reader with the real EPUB and a map rebuilt from the
 * alignment probe's own notes. Nothing here is committed book data: the EPUB
 * is served to the page by Playwright route interception, and the map is
 * written under /tmp.
 *
 * Usage:
 *   node scripts/follow-harness.mjs                     # all harness tests
 *   node scripts/follow-harness.mjs -g "symptom 3"      # one test
 *
 * Environment (all optional; defaults point at this host):
 *   RPO_EPUB        the EPUB to read
 *   RPO_NOTES       the alignment probe's per-sentence log
 *   RPO_SENTENCES   book sentence text + spine section (TSV)
 *   RPO_MAP         where to write the generated map JSON
 *   RPO_WINDOW_START  audio ms the probe window starts at (default 0)
 *   RPO_SLICE_START   book sentence index the probe slice starts at (108? see
 *                     below; the probe printed slice #0 = book #109)
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const EPUB =
  process.env.RPO_EPUB ??
  "/home/mark/tmp/Cline, Ernest/Ready Player One/Cline, Ernest(Author) - Ready Player One (2011).epub";
const NOTES = process.env.RPO_NOTES ?? "/tmp/opencode/probe-verify-notes.log";
const SENTENCES =
  process.env.RPO_SENTENCES ?? "/tmp/opencode/rpo-sentences.tsv";
const OUT = process.env.RPO_MAP ?? "/tmp/opencode/rpo-map.json";
const WINDOW_START_MS = Number(process.env.RPO_WINDOW_START ?? 0);
// The probe's own printout: the slice starts at book sentence 109, so the
// log's slice index i is book sentence 109 + i.
const SLICE_START = Number(process.env.RPO_SLICE_START ?? 109);
const MIN_CONFIDENCE = 0.45;

function die(message) {
  console.error(`follow-harness: ${message}`);
  process.exit(2);
}

for (const [label, path] of [
  ["EPUB", EPUB],
  ["probe notes", NOTES],
  ["sentence TSV", SENTENCES],
]) {
  if (!existsSync(path)) die(`${label} not found at ${path}`);
}

/* ------------------------------------------------------------ sentence TSV */

/** bookIndex -> { text, section } */
function readSentences(path) {
  const rows = new Map();
  const lines = readFileSync(path, "utf8").split("\n");
  for (const line of lines) {
    if (!line) continue;
    const first = line.indexOf("\t");
    if (first < 0) continue;
    const second = line.indexOf("\t", first + 1);
    if (second < 0) continue;
    const index = Number(line.slice(0, first));
    const section = Number(line.slice(first + 1, second));
    if (!Number.isFinite(index) || !Number.isFinite(section)) continue;
    rows.set(index, { text: line.slice(second + 1), section });
  }
  return rows;
}

/* ------------------------------------------------------------- probe notes */

/**
 * The probe prints one row per sentence of the window:
 *     #  5   12.73..23.13   conf 0.927 <first 64 chars>
 * Parse all of them; the log on this host holds exactly one window.
 */
function readPlacements(path) {
  const found = [];
  const pattern =
    /^\s*#\s*(\d+)\s+(-?[0-9.]+)\.\.(-?[0-9.]+)\s+conf\s+([0-9.]+)/;
  for (const line of readFileSync(path, "utf8").split("\n")) {
    const match = pattern.exec(line);
    if (!match) continue;
    found.push({
      sliceIndex: Number(match[1]),
      startS: Number(match[2]),
      endS: Number(match[3]),
      confidence: Number(match[4]),
    });
  }
  return found;
}

const sentences = readSentences(SENTENCES);
const placements = readPlacements(NOTES);
if (placements.length === 0) die(`no per-sentence rows in ${NOTES}`);

const kept = [];
let missing = 0;
for (const placement of placements) {
  if (placement.confidence < MIN_CONFIDENCE) continue;
  if (!(placement.endS > placement.startS)) continue;
  const bookIndex = SLICE_START + placement.sliceIndex;
  const sentence = sentences.get(bookIndex);
  if (!sentence) {
    missing += 1;
    continue;
  }
  kept.push({
    text: sentence.text,
    startMs: Math.round(placement.startS * 1000),
    endMs: Math.round(placement.endS * 1000),
    confidence: placement.confidence,
    section: sentence.section,
    textIndex: bookIndex,
  });
}
if (kept.length === 0) die("no confident sentences survived the join");
kept.sort((left, right) => left.startMs - right.startMs);

const durationMs = 600_000;
const confidence =
  kept.reduce((sum, sentence) => sum + sentence.confidence, 0) / kept.length;

const artifact = {
  schema: 2,
  bookId: 1,
  textHash: "rpo-harness-text",
  narrationId: "rpo-harness-narration",
  bundleId: "align-wav2vec2-base960h-int8-en-v1",
  complete: false,
  bookConfidence: Number(confidence.toFixed(4)),
  pairingConfidence: 0.94,
  pairing: "matched",
  chapters: [
    {
      index: 0,
      title: "Chapter 37",
      startMs: WINDOW_START_MS,
      durationMs,
      confidence: Number(confidence.toFixed(4)),
      sentences: kept,
    },
  ],
  updatedAt: 1_700_000_000,
};

writeFileSync(OUT, JSON.stringify(artifact, null, 2));

console.log(
  `follow-harness: map ${kept.length} sentences, ${kept[0].startMs}..${
    kept[kept.length - 1].endMs
  } ms, mean confidence ${artifact.bookConfidence} -> ${OUT}`,
);
if (missing > 0) {
  console.log(
    `follow-harness: ${missing} confident placements had no sentence row`,
  );
}

/* ------------------------------------------------------------ playwright */

const forwarded = process.argv.slice(2);
const result = spawnSync(
  process.platform === "win32" ? "npx.cmd" : "npx",
  ["playwright", "test", "tests/e2e/follow-harness.spec.ts", "--workers=1", ...forwarded],
  {
    cwd: ROOT,
    stdio: "inherit",
    env: {
      ...process.env,
      POCKETLIBRARY_DEV_PORT: process.env.POCKETLIBRARY_DEV_PORT ?? "1800",
      POCKETLIBRARY_PREVIEW_PORT:
        process.env.POCKETLIBRARY_PREVIEW_PORT ?? "1801",
      PLAYWRIGHT_WORKERS: process.env.PLAYWRIGHT_WORKERS ?? "1",
      RPO_EPUB: EPUB,
      RPO_MAP: OUT,
    },
  },
);
process.exit(result.status ?? 1);
