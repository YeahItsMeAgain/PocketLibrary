/**
 * Shared session plumbing: browser launch, device profiles, console/page
 * error capture, screenshots and report writing.
 */
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const here = path.dirname(fileURLToPath(import.meta.url));
export const SHOTS_DIR = path.join(here, "shots");
export const REPORTS_DIR = path.join(here, "reports");

export const PROFILES = {
  desktop: {
    label: "desktop-mouse-900x1000",
    input: "mouse",
    viewport: { width: 900, height: 1000 },
    deviceScaleFactor: 1,
    isMobile: false,
    hasTouch: false,
  },
  phone: {
    label: "phone-touch-390x844",
    input: "touch",
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 3,
    isMobile: true,
    hasTouch: true,
  },
};

export async function launch() {
  return chromium.launch({ headless: true });
}

export async function newContext(browser, profileName) {
  const p = PROFILES[profileName];
  if (!p) throw new Error(`unknown profile ${profileName}`);
  const context = await browser.newContext({
    viewport: p.viewport,
    deviceScaleFactor: p.deviceScaleFactor,
    isMobile: p.isMobile,
    hasTouch: p.hasTouch,
  });
  return { context, profile: p };
}

/** Collect console errors + page errors + failed requests (favicon ignored). */
export function attachErrorRecorder(page) {
  const errors = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") errors.push({ kind: "console", text: msg.text() });
  });
  page.on("pageerror", (err) => errors.push({ kind: "pageerror", text: String(err) }));
  page.on("requestfailed", (req) => {
    if (/favicon/.test(req.url())) return;
    errors.push({ kind: "requestfailed", text: `${req.url()} — ${req.failure()?.errorText}` });
  });
  return errors;
}

let shotCounter = 0;
export async function snap(page, name, { dir = SHOTS_DIR } = {}) {
  await mkdir(dir, { recursive: true });
  const stamp = new Date().toISOString().replace(/[:.]/g, "-");
  const file = path.join(dir, `${stamp}-${String(++shotCounter).padStart(3, "0")}-${name}.png`);
  await page.screenshot({ path: file });
  return file;
}

export async function writeReport(name, data) {
  await mkdir(REPORTS_DIR, { recursive: true });
  const file = path.join(REPORTS_DIR, name);
  await writeFile(file, JSON.stringify(data, null, 2));
  return file;
}

/* ------------------------------------------------------------- reporting */

export const results = [];

export function record(entry) {
  results.push(entry);
  const mark = entry.status === "pass" ? "PASS" : entry.status === "fail" ? "FAIL" : "INFO";
  console.log(`[${mark}] ${entry.id} — ${entry.detail}`);
  if (entry.data && process.env.HARNESS_VERBOSE) {
    console.log(JSON.stringify(entry.data, null, 2).replace(/^/gm, "        "));
  }
}

export function summarizeResults() {
  const pass = results.filter((r) => r.status === "pass").length;
  const fail = results.filter((r) => r.status === "fail").length;
  const info = results.filter((r) => r.status === "info").length;
  console.log(`\n${results.length} checks: ${pass} pass, ${fail} fail, ${info} info`);
  return { pass, fail, info };
}
