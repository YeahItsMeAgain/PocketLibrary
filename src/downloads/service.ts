/**
 * What Android's download foreground service should be showing (ADR 0010).
 *
 * The page drives the service while it is visible; the shell's queue watcher
 * drives it when the WebView is throttled or gone, so the shade keeps moving
 * with the screen off. This is a pure reducer so the transitions can be tested
 * without a phone, and so the service keeps holding no transfer state of its
 * own.
 */
import type { Download } from "../platform";

/** A row downloads by BitTorrent when its key is the infohash. */
export function isTorrentDownload(download: Download): boolean {
  return download.md5.toLowerCase().startsWith("torrent:");
}

/**
 * The one row the service follows: the first running download, whatever moves
 * it.
 *
 * A torrent needs the service so its engine is not frozen between announces.
 * An HTTP file needs it just as much: the service holds the partial wake lock
 * that keeps the radio from parking mid-file when the screen goes off, and a
 * background archive.org download that lost the lock failed where the same
 * file succeeded in the foreground.
 */
export function downloadInFlight(downloads: Download[]): Download | null {
  return downloads.find((download) => download.state === "running") ?? null;
}

/** The row the service is showing, and when the page last told it the bytes. */
export interface ServiceShown {
  downloadId: number | null;
  bytes: number;
  totalBytes: number | null;
  at: number;
}

export const SERVICE_IDLE: ServiceShown = {
  downloadId: null,
  bytes: 0,
  totalBytes: null,
  at: 0,
};

/**
 * One notification update per second is plenty for a 900 MB pull and keeps the
 * queue poll (450 ms) from rebuilding the notification on every tick.
 */
export const SERVICE_UPDATE_MS = 1_000;

export type ServiceStep =
  | { kind: "idle" }
  | { kind: "start"; download: Download }
  | { kind: "update"; download: Download }
  | { kind: "finish"; download: Download }
  | { kind: "stop" };

/**
 * Decide the next service call from the polled rows.
 *
 * A row that leaves `running` for anything but `completed` stops the service;
 * a completed row keeps its row long enough to draw one completion line, then
 * the service is idle. Only one row is followed at a time, which is what the
 * notification can honestly show.
 */
export function nextServiceStep(
  shown: ServiceShown,
  downloads: Download[],
  now: number,
): { shown: ServiceShown; step: ServiceStep } {
  if (shown.downloadId === null) {
    const running = downloadInFlight(downloads);
    if (!running) return { shown: SERVICE_IDLE, step: { kind: "idle" } };
    return {
      shown: {
        downloadId: running.id,
        bytes: running.bytes,
        totalBytes: running.totalBytes,
        at: now,
      },
      step: { kind: "start", download: running },
    };
  }

  const row = downloads.find((download) => download.id === shown.downloadId);
  if (!row) return { shown: SERVICE_IDLE, step: { kind: "stop" } };

  if (row.state === "completed") {
    return { shown: SERVICE_IDLE, step: { kind: "finish", download: row } };
  }
  if (row.state !== "running") {
    return { shown: SERVICE_IDLE, step: { kind: "stop" } };
  }

  const changed =
    row.bytes !== shown.bytes || row.totalBytes !== shown.totalBytes;
  if (!changed || now - shown.at < SERVICE_UPDATE_MS) {
    return { shown, step: { kind: "idle" } };
  }
  return {
    shown: {
      downloadId: row.id,
      bytes: row.bytes,
      totalBytes: row.totalBytes,
      at: now,
    },
    step: { kind: "update", download: row },
  };
}

/** The one line the shade keeps after a torrent lands. */
export function finishedMessage(download: Download): string {
  if (download.bookId === null) {
    return `${download.title} was already in your library.`;
  }
  return `${download.title} is in your library.`;
}
