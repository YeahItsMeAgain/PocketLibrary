import type { Download, DownloadPhase } from "../platform";

/** One decimal for values under 100, none above, so `695 KB` not `695.0 KB`. */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

export function formatRate(bytesPerSecond: number | null | undefined): string {
  if (
    bytesPerSecond == null ||
    !Number.isFinite(bytesPerSecond) ||
    bytesPerSecond <= 0
  ) {
    return "";
  }
  return `${formatBytes(bytesPerSecond)}/s`;
}

/** One part's place in a set, or null when the download is a single file. */
function partLabel(download: Download): string | null {
  if (download.partNumber == null || download.partCount == null) return null;
  if (download.partCount < 2) return null;
  return `Part ${download.partNumber} of ${download.partCount}`;
}

/**
 * Percentage for a determinate row. A running row never reports 100: the
 * book is not in the library until the landing phase completes.
 */
export function downloadPercent(download: Download): number {
  if (download.state === "completed") return 100;
  if (!download.totalBytes || download.totalBytes <= 0) return 0;
  const percent = Math.max(
    0,
    Math.min(100, Math.round((download.bytes / download.totalBytes) * 100)),
  );
  return download.state === "running" ? Math.min(99, percent) : percent;
}

/** True while the byte counter is meaningful but the total is not known. */
export function downloadIsIndeterminate(download: Download): boolean {
  return (
    download.state === "running" &&
    (!download.totalBytes || download.totalBytes <= 0)
  );
}

/**
 * A resolving/connecting row has no bytes to draw yet; its phase label is the
 * progress. Show the bar once a total or a byte exists (or the body is due).
 */
export function downloadShowsProgress(download: Download): boolean {
  if (download.state !== "running") return false;
  return (
    download.bytes > 0 ||
    (download.totalBytes != null && download.totalBytes > 0) ||
    download.phase === "downloading" ||
    download.phase === "verifying" ||
    download.phase === "landing"
  );
}

export function downloadPhaseLabel(phase: DownloadPhase | null): string | null {
  switch (phase) {
    case "queued":
      return "Queued";
    case "resolving":
      return "Finding a mirror";
    case "connecting":
      return "Connecting";
    case "downloading":
      return "Downloading";
    case "verifying":
      return "Checking the file";
    case "landing":
      return "Adding to your library";
    case "preparing":
      return "Preparing the spine";
    case null:
      return null;
  }
}

export interface DownloadStatusOptions {
  /** The automatic spine job for this book is still being prepared. */
  preparing?: boolean;
}

export function downloadStatusText(
  download: Download,
  options: DownloadStatusOptions = {},
): string {
  switch (download.state) {
    case "queued":
      return "Queued";
    case "running": {
      // A transient failover note is more urgent than the phase label.
      if (download.error) return download.error;
      const phaseLabel = downloadPhaseLabel(download.phase);
      if (phaseLabel && download.phase !== "downloading") {
        const part = partLabel(download);
        return part ? `${part} · ${phaseLabel}` : phaseLabel;
      }
      const part = partLabel(download);
      const prefix = part ? `${part} · ` : "";
      if (download.totalBytes && download.totalBytes > 0) {
        return `${prefix}Downloading ${formatBytes(download.bytes)} of ${formatBytes(
          download.totalBytes,
        )}`;
      }
      return download.bytes > 0
        ? `${prefix}Downloading ${formatBytes(download.bytes)}`
        : part ?? "Downloading";
    }
    case "completed":
      if (download.errorCode === "duplicate") return "Already in your library";
      return options.preparing ? "Preparing the spine" : "Added to library";
    case "failed":
      return download.error ?? "The download failed.";
    case "cancelled":
      return "Cancelled";
  }
}

/** The label under the bar: percent when known, bytes and rate when not. */
export function downloadProgressLabel(
  download: Download,
  rate: number | null,
): string {
  const part = partLabel(download);
  const prefix = part ? `${part} · ` : "";
  if (downloadIsIndeterminate(download)) {
    const bytes = formatBytes(download.bytes);
    const speed = formatRate(rate);
    return `${prefix}${speed ? `${bytes} · ${speed}` : bytes}`;
  }
  return `${prefix}${downloadPercent(download)}%`;
}
