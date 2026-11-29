import type { Download, DownloadState } from "../platform";
import {
  downloadPercent,
  downloadShowsProgress,
  formatBytes,
  formatRate,
} from "./format.ts";

/** A row is on the way while it waits or moves. Failed rows need the person. */
export function downloadIsActive(download: Download): boolean {
  return download.state === "queued" || download.state === "running";
}

export function downloadActiveCount(downloads: Download[]): number {
  return downloads.filter(downloadIsActive).length;
}

/** "Audiobook" or "Book" — the shelf's two kinds of file. */
export function downloadFormatLabel(download: Download): string {
  return download.format === "audio" ? "Audiobook" : "Book";
}

/**
 * Torrent rows must announce themselves: a magnet swarm is not an HTTP file,
 * and the transfer can stall while it finds peers.
 */
export function downloadSourceLabel(download: Download): string {
  return download.source === "torrent" ? "Torrent" : "Web";
}

/** The short state word, so state never depends on colour alone. */
export function downloadStateLabel(
  download: Download,
  preparing = false,
): string {
  switch (download.state) {
    case "queued":
      return "Queued";
    case "running":
      return "Downloading";
    case "completed":
      return preparing ? "Preparing" : "Landed";
    case "failed":
      return "Failed";
    case "cancelled":
      return "Cancelled";
  }
}

/**
 * The byte/percent/rate line under the bar. The bar's own label carries the
 * percent; this line adds the two numbers the bar cannot show.
 */
export function downloadMetaText(
  download: Download,
  rate: number | null,
): string | null {
  if (download.state === "completed") {
    if (download.errorCode === "duplicate") {
      return "The existing copy stays on your shelf.";
    }
    return download.filename
      ? `Saved as ${download.filename}`
      : "Landed in your library folder.";
  }
  if (download.state !== "running" || !downloadShowsProgress(download)) {
    return null;
  }
  const parts: string[] = [];
  if (download.totalBytes && download.totalBytes > 0) {
    parts.push(
      `${formatBytes(download.bytes)} of ${formatBytes(download.totalBytes)}`,
    );
    parts.push(`${downloadPercent(download)}%`);
  } else {
    parts.push(formatBytes(download.bytes));
  }
  const speed = formatRate(rate);
  if (speed) parts.push(speed);
  return parts.join(" · ");
}

export interface DownloadSummary {
  active: number;
  running: number;
  queued: number;
  failed: number;
  completed: number;
}

export function downloadSummary(downloads: Download[]): DownloadSummary {
  const summary: DownloadSummary = {
    active: 0,
    running: 0,
    queued: 0,
    failed: 0,
    completed: 0,
  };
  for (const download of downloads) {
    if (downloadIsActive(download)) summary.active += 1;
    if (download.state === "running") summary.running += 1;
    else if (download.state === "queued") summary.queued += 1;
    else if (download.state === "failed") summary.failed += 1;
    else if (download.state === "completed") summary.completed += 1;
  }
  return summary;
}

/** The line above the list: active rows first, then the aggregate rate. */
export function downloadSummaryText(
  downloads: Download[],
  aggregateRate = 0,
): string {
  const summary = downloadSummary(downloads);
  const parts: string[] = [];
  if (summary.running > 0) parts.push(`${summary.running} downloading`);
  if (summary.queued > 0) parts.push(`${summary.queued} queued`);
  const speed = formatRate(aggregateRate);
  if (summary.running > 0 && speed) parts.push(speed);
  if (parts.length > 0) return parts.join(" · ");
  if (summary.failed > 0) {
    return `Nothing on the way · ${summary.failed} to retry.`;
  }
  if (summary.completed > 0) {
    return "Nothing on the way · everything has landed.";
  }
  return "Nothing on the way just now.";
}

/** Sum the smoothed rates of the rows that are actually moving. */
export function aggregateDownloadRate(
  downloads: Download[],
  rates: ReadonlyMap<number, number>,
): number {
  let total = 0;
  for (const download of downloads) {
    if (download.state !== "running") continue;
    total += rates.get(download.id) ?? 0;
  }
  return total;
}

const STATE_ORDER: Record<DownloadState, number> = {
  running: 0,
  queued: 1,
  failed: 2,
  cancelled: 3,
  completed: 4,
};

/**
 * Active work first, then rows that need a person, then what has landed.
 * Newest first inside each group so a fresh download never hides below old
 * completed rows.
 */
export function downloadManagerOrder(downloads: Download[]): Download[] {
  return [...downloads].sort(
    (left, right) =>
      STATE_ORDER[left.state] - STATE_ORDER[right.state] ||
      right.createdAt - left.createdAt ||
      right.id - left.id,
  );
}
