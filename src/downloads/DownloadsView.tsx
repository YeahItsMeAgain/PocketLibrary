import { useCallback, useState } from "react";

import type { Download } from "../platform";
import { ReportAction } from "../Diagnostics";
import { useSpineActivity } from "../library/spineActivity";
import { DownloadProgress } from "./DownloadQueue";
import { downloadShowsProgress, downloadStatusText } from "./format";
import {
  aggregateDownloadRate,
  downloadFormatLabel,
  downloadManagerOrder,
  downloadMetaText,
  downloadSourceLabel,
  downloadStateLabel,
  downloadSummaryText,
} from "./manager";
import { useDownloadRates } from "./useDownloadRate";

interface DownloadsViewProps {
  downloads: Download[];
  onBack: () => void;
  onSearch: () => void;
  onShowBook: (bookId: number) => void;
  onCancel: (id: number) => Promise<void>;
  onRetry: (id: number) => Promise<void>;
}

interface DownloadRowProps {
  download: Download;
  rate: number | null;
  preparing: boolean;
  busy: boolean;
  onShowBook: (bookId: number) => void;
  onCancel: (id: number) => void;
  onRetry: (id: number) => void;
}

function DownloadRow({
  download,
  rate,
  preparing,
  busy,
  onShowBook,
  onCancel,
  onRetry,
}: DownloadRowProps) {
  const titleId = `download-title-${download.id}`;
  const active =
    download.state === "queued" || download.state === "running";
  const completed = download.state === "completed";
  const retryable =
    download.state === "failed" || download.state === "cancelled";
  const showBar =
    download.state === "running"
      ? downloadShowsProgress(download)
      : completed && download.errorCode !== "duplicate";
  const meta = downloadMetaText(download, rate);
  const source = downloadSourceLabel(download);
  const hasActions =
    active || retryable || download.state === "failed" ||
    (completed && download.bookId !== null);

  return (
    <li
      className={`downloads-row is-${download.state}`}
      data-testid="downloads-row"
      data-state={download.state}
      data-source={download.source}
      data-key={download.md5}
      aria-labelledby={titleId}
    >
      <div className="downloads-row-head">
        <h3 id={titleId}>{download.title}</h3>
        <div className="downloads-badges">
          <span className="downloads-badge is-format" data-testid="download-format">
            {downloadFormatLabel(download)}
          </span>
          <span
            className={`downloads-badge is-source${download.source === "torrent" ? " is-torrent" : ""}`}
            data-testid="download-source"
            title={
              download.source === "torrent"
                ? "A BitTorrent transfer, not an HTTP file"
                : `From ${download.source}`
            }
          >
            {source}
          </span>
        </div>
      </div>

      <p className="downloads-row-state">
        <span
          className={`downloads-state is-${download.state}`}
          data-testid="downloads-state"
        >
          {downloadStateLabel(download, preparing)}
        </span>
        <span className="downloads-row-status" data-testid="downloads-status">
          {downloadStatusText(download, { preparing })}
        </span>
      </p>

      {showBar ? <DownloadProgress download={download} rate={rate} /> : null}
      {meta ? (
        <p className="downloads-meta" data-testid="downloads-meta">
          {meta}
        </p>
      ) : null}

      {hasActions ? (
        <div className="downloads-actions">
          {active ? (
            <button
              type="button"
              className="downloads-action"
              data-testid="downloads-cancel"
              aria-label={`Cancel download of ${download.title}`}
              disabled={busy}
              onClick={() => onCancel(download.id)}
            >
              Cancel
            </button>
          ) : null}
          {retryable ? (
            <button
              type="button"
              className="downloads-action"
              data-testid="downloads-retry"
              aria-label={`Retry download of ${download.title}`}
              disabled={busy}
              onClick={() => onRetry(download.id)}
            >
              Retry
            </button>
          ) : null}
          {download.state === "failed" ? (
            <ReportAction
              testId="downloads-report"
              label="Report"
              className="downloads-action"
            />
          ) : null}
          {completed && download.bookId !== null ? (
            <button
              type="button"
              className="downloads-action is-strong"
              data-testid="downloads-show-book"
              aria-label={`Show ${download.title} on the shelf`}
              onClick={() => onShowBook(download.bookId as number)}
            >
              On the shelf
            </button>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}

/**
 * Every download the app knows about, not only the search result that started
 * it. The shell still owns the one poller; this screen reads the same rows, so
 * opening or leaving it cannot lose progress.
 */
export function DownloadsView({
  downloads,
  onBack,
  onSearch,
  onShowBook,
  onCancel,
  onRetry,
}: DownloadsViewProps) {
  const { jobs } = useSpineActivity();
  const rates = useDownloadRates(downloads);
  const [busyId, setBusyId] = useState<number | null>(null);

  const preparing = useCallback(
    (download: Download): boolean => {
      if (download.state !== "completed" || download.bookId === null) {
        return false;
      }
      const job = jobs[download.bookId];
      return job?.state === "waiting" || job?.state === "working";
    },
    [jobs],
  );

  const act = useCallback(
    async (id: number, action: (downloadId: number) => Promise<void>) => {
      if (busyId !== null) return;
      setBusyId(id);
      try {
        await action(id);
      } finally {
        setBusyId(null);
      }
    },
    [busyId],
  );

  const ordered = downloadManagerOrder(downloads);
  const summary = downloadSummaryText(
    downloads,
    aggregateDownloadRate(downloads, rates),
  );

  return (
    <main
      id="library-main"
      className="placeholder settings-main downloads-main"
      data-testid="downloads-view"
    >
      <section className="placeholder-card settings-card downloads-card">
        <button
          type="button"
          className="settings-back"
          data-testid="downloads-back"
          onClick={onBack}
        >
          <span aria-hidden="true">←</span> Back to shelf
        </button>
        <p className="kicker">The Delivery Hatch</p>
        <h2>Downloads</h2>
        <div className="rule" aria-hidden="true">
          <span>❧</span>
        </div>

        {downloads.length === 0 ? (
          <div className="downloads-empty" data-testid="downloads-empty">
            <p>
              A download is a book or narration on its way from the catalogues
              into your library folder. It waits here while it travels, and
              stays as a landed entry once it is on the shelf.
            </p>
            <p className="downloads-empty-note">
              Nothing is on the way just now.
            </p>
            <button
              type="button"
              className="primary-action"
              data-testid="downloads-empty-search"
              onClick={onSearch}
            >
              Search the catalogues
            </button>
          </div>
        ) : (
          <>
            <p className="downloads-summary" data-testid="downloads-summary">
              {summary}
            </p>
            <ul className="downloads-list" aria-label="Downloads">
              {ordered.map((download) => (
                <DownloadRow
                  key={download.id}
                  download={download}
                  rate={rates.get(download.id) ?? null}
                  preparing={preparing(download)}
                  busy={busyId === download.id}
                  onShowBook={onShowBook}
                  onCancel={(id) => void act(id, onCancel)}
                  onRetry={(id) => void act(id, onRetry)}
                />
              ))}
            </ul>
          </>
        )}
      </section>
    </main>
  );
}
