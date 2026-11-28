import { useEffect, useRef, useState } from "react";

import type { Download } from "../platform";
import { ReportAction } from "../Diagnostics";
import { useSpineActivity } from "../library/spineActivity";
import {
  downloadIsIndeterminate,
  downloadPercent,
  downloadProgressLabel,
  downloadShowsProgress,
  downloadStatusText,
} from "./format";

/** A smoothed bytes-per-second reading from the polled byte counter. */
function useDownloadRate(download: Download): number | null {
  const [rate, setRate] = useState<number | null>(null);
  const last = useRef<{
    id: number;
    bytes: number;
    at: number;
    changedAt: number;
  } | null>(null);

  useEffect(() => {
    if (download.state !== "running") {
      last.current = null;
      setRate(null);
      return;
    }
    const now = performance.now();
    const previous = last.current;
    if (previous && previous.id === download.id) {
      if (download.bytes > previous.bytes) {
        const seconds = (now - previous.at) / 1000;
        if (seconds > 0.05) {
          const instant = (download.bytes - previous.bytes) / seconds;
          setRate((current) =>
            current == null ? instant : current * 0.5 + instant * 0.5,
          );
        }
        last.current = {
          id: download.id,
          bytes: download.bytes,
          at: now,
          changedAt: now,
        };
        return;
      }
      // A stalled mirror has no rate to report; show bytes only.
      if (now - previous.changedAt > 2500) setRate(null);
      last.current = { ...previous, at: now };
      return;
    }
    last.current = {
      id: download.id,
      bytes: download.bytes,
      at: now,
      changedAt: now,
    };
  }, [download.id, download.bytes, download.state]);

  return rate;
}

export function DownloadProgress({ download }: { download: Download }) {
  const rate = useDownloadRate(download);
  const indeterminate = downloadIsIndeterminate(download);
  const percent = downloadPercent(download);
  const label = downloadProgressLabel(download, rate);
  return (
    <div
      className={`download-progress${indeterminate ? " is-indeterminate" : ""}`}
      data-testid="download-progress"
      role="progressbar"
      aria-valuemin={indeterminate ? undefined : 0}
      aria-valuemax={indeterminate ? undefined : 100}
      aria-valuenow={indeterminate ? undefined : percent}
      aria-valuetext={label}
      aria-label={indeterminate ? `Download ${label}` : `Download ${percent}%`}
    >
      <span
        className="download-progress-fill"
        style={indeterminate ? undefined : { width: `${percent}%` }}
      />
      <span className="download-progress-label" data-testid="download-progress-label">
        {label}
      </span>
    </div>
  );
}

interface DownloadQueueProps {
  downloads: Download[];
  onCancel: (download: Download) => void;
  onRetry: (download: Download) => void;
}

export function DownloadQueue({
  downloads,
  onCancel,
  onRetry,
}: DownloadQueueProps) {
  const [queueOpen, setQueueOpen] = useState(true);
  const { jobs } = useSpineActivity();

  if (downloads.length === 0) return null;

  const preparing = (download: Download): boolean => {
    if (download.state !== "completed" || download.bookId === null) {
      return false;
    }
    const job = jobs[download.bookId];
    return job?.state === "waiting" || job?.state === "working";
  };

  return (
    <section
      className="download-queue"
      data-testid="download-queue"
      aria-labelledby="download-queue-heading"
    >
      <div className="download-queue-head">
        <h3 id="download-queue-heading">The delivery hatch</h3>
        <span className="download-badge" data-testid="download-badge">
          {downloads.filter(
            (download) =>
              download.state === "queued" ||
              download.state === "running" ||
              preparing(download),
          ).length}{" "}
          active
        </span>
        <button
          type="button"
          className="download-queue-toggle"
          data-testid="download-queue-toggle"
          aria-expanded={queueOpen}
          onClick={() => setQueueOpen((open) => !open)}
        >
          {queueOpen ? "Hide" : "Show"}
        </button>
      </div>
      {queueOpen ? (
        <ul className="download-queue-list">
          {downloads.map((download) => (
            <li
              key={download.id}
              className={`download-row is-${download.state}`}
              data-testid="download-row"
              data-phase={download.phase ?? undefined}
            >
              <div className="download-row-main">
                <span className="download-row-title">{download.title}</span>
                <span
                  className="download-row-status"
                  data-testid="download-status"
                >
                  {downloadStatusText(download, {
                    preparing: preparing(download),
                  })}
                </span>
                {download.state === "running" &&
                downloadShowsProgress(download) ? (
                  <DownloadProgress download={download} />
                ) : null}
              </div>
              {download.state === "queued" ||
              download.state === "running" ? (
                <button
                  type="button"
                  className="download-cancel"
                  data-testid="download-cancel"
                  onClick={() => onCancel(download)}
                >
                  Cancel
                </button>
              ) : download.state === "failed" ||
                download.state === "cancelled" ? (
                <>
                  <button
                    type="button"
                    className="download-retry"
                    data-testid="download-retry"
                    onClick={() => onRetry(download)}
                  >
                    Retry
                  </button>
                  {download.state === "failed" ? (
                    <ReportAction
                      testId="download-queue-report"
                      label="Report"
                      className="download-report"
                    />
                  ) : null}
                </>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
