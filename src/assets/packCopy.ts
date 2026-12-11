/**
 * Copy helpers for downloadable packs (ticket 05).
 *
 * Sizes are the exact wire bytes (`downloadBytes`) formatted as decimal MB:
 * the person deciding on mobile data is owed the download size, never the
 * larger installed-basis total.
 */
import type { PackStatus } from "../platform";

/** `36_161_135` → `"36.2 MB"`, `60_952_420` → `"61 MB"`. */
export function formatPackSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 MB";
  const text = (bytes / 1_000_000).toFixed(1).replace(/\.0$/, "");
  return `${text} MB`;
}

/** Short, stable id for test ids and keys: `spine-v1` → `spine`. */
export function packShortId(bundleId: string): string {
  if (bundleId === "spine-v1") return "spine";
  if (bundleId.startsWith("align-")) return "align";
  if (bundleId.startsWith("dictionary-")) return "dictionary";
  return bundleId.replace(/[^a-z0-9]+/gi, "-").replace(/^-|-$/g, "").toLowerCase();
}

/** Whole-percent progress on the installed-basis denominator, clamped. */
export function packPercent(pack: PackStatus): number {
  if (pack.totalBytes <= 0) return 0;
  const percent = Math.round((pack.receivedBytes / pack.totalBytes) * 100);
  return Math.min(100, Math.max(0, percent));
}

/**
 * Whole-percent progress across the whole pack set on the installed-basis
 * denominators (the game-style overall loading bar). Ready packs report
 * received == total, so they contribute 100% naturally.
 */
export function overallAssetsPercent(packs: PackStatus[]): number {
  const total = packs.reduce((sum, pack) => sum + pack.totalBytes, 0);
  if (total <= 0) return 0;
  const received = packs.reduce(
    (sum, pack) => sum + Math.min(pack.receivedBytes, pack.totalBytes),
    0,
  );
  return Math.min(100, Math.max(0, Math.round((received / total) * 100)));
}

/** One plain line per wire state; downloading carries its percent when known. */
export function packStateLine(pack: PackStatus): string {
  switch (pack.state) {
    case "ready":
      return "Ready";
    case "missing":
      return "Not downloaded";
    case "queued":
      return "Queued";
    case "waitingForWifi":
      return "Waiting for Wi-Fi";
    case "waitingForNetwork":
      return "Waiting for a connection";
    case "downloading":
      // Spine progress may read 0 during the transfer until ticket 06 wires
      // its counter; say downloading rather than a false-looking 0%.
      return pack.receivedBytes > 0
        ? `Downloading · ${packPercent(pack)}%`
        : "Downloading…";
    case "paused":
      return pack.receivedBytes > 0
        ? `Paused · ${packPercent(pack)}% downloaded`
        : "Paused";
    case "failed":
      return "Download failed";
  }
}

/** What the pack is for, in one plain sentence under its name. */
export function packDescription(bundleId: string): string {
  if (bundleId === "spine-v1") {
    return "Cover art for your shelves, painted on this device.";
  }
  if (bundleId.startsWith("align-")) {
    return "Lets a narrated book follow the voice, sentence by sentence.";
  }
  if (bundleId.startsWith("dictionary-")) {
    return "Offline word definitions, looked up on this device.";
  }
  return "";
}
