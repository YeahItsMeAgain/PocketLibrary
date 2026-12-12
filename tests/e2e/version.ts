import { readFileSync } from "node:fs";
import path from "node:path";

/**
 * The version the app must report, read from `package.json`.
 *
 * A release bump changes this file only; specs that asserted a literal version
 * broke every time the version moved (0.1.24 shipped with four stale ones).
 * Playwright runs with the repository root as the working directory.
 */
export const APP_VERSION: string = JSON.parse(
  readFileSync(path.join(process.cwd(), "package.json"), "utf8"),
).version;

/** The core schema version the app must report, read from `core/src/lib.rs`. */
export const SCHEMA_VERSION: number = Number(
  /pub const SCHEMA_VERSION[^=]*=\s*(\d+)/.exec(
    readFileSync(path.join(process.cwd(), "core/src/lib.rs"), "utf8"),
  )?.[1],
);
