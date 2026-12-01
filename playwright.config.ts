import { defineConfig } from "@playwright/test";

import { DEV_PORT, PREVIEW_PORT } from "./playwright.ports";

const baseURL = `http://localhost:${DEV_PORT}`;

export default defineConfig({
  testDir: "./tests/e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  // The fast gate runs the Rust suites and this suite at the same time on one
  // machine, and a handful of reader tests wait on a reflow settling. A single
  // retry separates "the machine was busy" from a real failure; CI already
  // allows two, and a retry leaves a trace to read.
  retries: process.env.CI ? 2 : 1,
  // A wait that never comes true should fail on the assertion's own terms, not
  // because a saturated CPU took six seconds to settle a layout.
  expect: { timeout: 10_000 },
  reporter: process.env.CI ? [["github"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL,
    // Phone-shaped viewport so web tests match the Android target.
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 3,
    isMobile: true,
    hasTouch: true,
    trace: "on-first-retry",
    // Playwright's "only-on-failure" still captures a throwaway DPR-3
    // screenshot after every passing test in this version (~3s/test). Tests
    // that need a screenshot take one explicitly; failures keep the trace.
    screenshot: "off",
  },
  projects: [{ name: "chromium" }],
  webServer: [
    {
      command: `npm run dev -- --port ${DEV_PORT}`,
      url: baseURL,
      // Never attach to another worktree's server on a shared port.
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      // The built app carries the production CSP meta tag; the dev server
      // needs 'unsafe-inline' for React refresh. The CSP spec runs here.
      command:
        `npm run build && npm run preview -- --port ${PREVIEW_PORT} --strictPort`,
      url: `http://localhost:${PREVIEW_PORT}`,
      reuseExistingServer: !process.env.CI,
      timeout: 180_000,
    },
  ],
});
