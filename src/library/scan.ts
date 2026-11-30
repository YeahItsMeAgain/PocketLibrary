import { isLibraryUnavailable, platform, type LibraryStatus, type ScanIssueReason, type ScanReport } from "../platform";
import { noteFailure } from "../diagnostics";

export const SCAN_REASON_LABELS: Record<ScanIssueReason, string> = {
  unreadable: "could not be read",
  invalid_epub: "not a valid EPUB",
  invalid_pdf: "not a valid PDF",
  invalid_audio: "not a readable audiobook",
  drm_protected: "DRM-protected audio",
  unsupported_audio: "an audio format this app cannot play",
  mixed_unsupported: "a folder mixing playable and unsupported audio",
  no_audio: "a folder with no playable audio",
};

export function scanNotice(report: ScanReport): string {
  const added = report.added === 1 ? "1 new book" : `${report.added} new books`;
  const relinked =
    report.relinked > 0
      ? report.relinked === 1
        ? "1 book linked to its file"
        : `${report.relinked} books linked to their files`
      : null;
  const removed =
    report.removed === 0
      ? null
      : report.removed === 1
        ? "1 book marked finished"
        : `${report.removed} books marked finished`;
  const duplicates =
    report.duplicates > 0
      ? report.duplicates === 1
        ? "1 duplicate copy ignored"
        : `${report.duplicates} duplicate copies ignored`
      : null;
  const skipped =
    report.skipped.length > 0
      ? report.skipped
          .slice(0, 2)
          .map(
            (issue) =>
              `Skipped ${issue.name}: ${SCAN_REASON_LABELS[issue.reason]}`,
          )
          .join(" · ")
      : null;
  const narration =
    report.narrationIssues.length > 0
      ? report.narrationIssues
          .slice(0, 2)
          .map((issue) =>
            issue.reason === "ambiguous"
              ? `Narration ambiguous: ${issue.files.join(", ")}`
              : `Narration missing: ${issue.files.join(", ")}`,
          )
          .join(" · ")
      : null;
  return [
    `Scan complete: ${report.total} books`,
    relinked,
    added,
    removed,
    duplicates,
    narration,
    skipped,
  ]
    .filter(Boolean)
    .join(" · ");
}

export type ScanOutcome =
  | { kind: "report"; report: ScanReport }
  | { kind: "unavailable" }
  | { kind: "failed" };

export async function runScan(): Promise<ScanOutcome> {
  try {
    return { kind: "report", report: await platform.rescanLibrary() };
  } catch (error) {
    if (!isLibraryUnavailable(error)) noteFailure();
    return { kind: isLibraryUnavailable(error) ? "unavailable" : "failed" };
  }
}

export function disconnected(status: LibraryStatus): LibraryStatus {
  return { state: "disconnected", folderName: status.folderName };
}

