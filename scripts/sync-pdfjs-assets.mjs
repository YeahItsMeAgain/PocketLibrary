#!/usr/bin/env node
/**
 * Copy PDF.js runtime assets out of node_modules into public/pdfjs/.
 *
 * PDF.js only fetches these lazily (CMaps for CJK text, the standard font
 * substitutes, and the wasm image/JPEG2000 decoders), so they must ship beside
 * the app rather than be imported through the bundler. Keeping the copy in a
 * script means a version bump cannot leave stale assets behind.
 *
 * The dev server and the preview build both run this script (predev /
 * prebuild) and Playwright starts them at the same time, so two copies
 * racing on `rm` could collide (ENOTEMPTY mid-delete). A lock directory
 * serialises concurrent syncs; a stale lock (a killed sync) is broken
 * after a timeout so a dead run cannot wedge every later start.
 */
import { cp, mkdir, rm } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const source = join(root, "node_modules", "pdfjs-dist");
const target = join(root, "public", "pdfjs");
const folders = ["cmaps", "standard_fonts", "wasm"];
const lock = join(root, "public", ".pdfjs-sync.lock");

async function acquireLock() {
  const deadline = Date.now() + 30_000;
  for (;;) {
    try {
      await mkdir(lock);
      return;
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
      if (Date.now() > deadline) {
        // Stale lock from a killed sync: break it and retry once more
        // through the loop rather than failing every later start.
        await rm(lock, { recursive: true, force: true });
        continue;
      }
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }
}

await acquireLock();
try {
  await rm(target, { recursive: true, force: true });
  await mkdir(target, { recursive: true });
  for (const folder of folders) {
    await cp(join(source, folder), join(target, folder), { recursive: true });
  }
} finally {
  await rm(lock, { recursive: true, force: true });
}
console.log(`pdfjs assets copied to ${target}`);
