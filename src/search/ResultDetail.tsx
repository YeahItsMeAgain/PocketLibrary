import type { Download, LibgenResult } from "../platform";
import { ReportAction } from "../Diagnostics";
import { useLayerExit } from "../navigation";
import { useSpineActivity } from "../library/spineActivity";
import { DownloadProgress } from "../downloads/DownloadQueue";
import { downloadStatusText } from "../downloads/format";
import { downloadFormatFor, formatDuration, isAudioResult } from "./query";
import { ResultCoverPreview } from "./ResultCover";

export function ResultDetail({
  result,
  download,
  onClose,
  onDownload,
  onCancel,
  onRetry,
}: {
  result: LibgenResult;
  download: Download | null;
  onClose: () => void;
  onDownload: () => void;
  onCancel: () => void;
  onRetry: () => void;
}) {
  const active =
    download?.state === "queued" || download?.state === "running";
  const supported = downloadFormatFor(result) !== null;
  const audio = isAudioResult(result);
  const duration = audio ? formatDuration(result.durationSeconds) : "";
  const parts = audio ? (result.parts?.length ?? 0) : 0;
  const { jobs } = useSpineActivity();
  const spineJob =
    download?.bookId === null || download?.bookId === undefined
      ? null
      : jobs[download.bookId];
  const preparing =
    download?.state === "completed" &&
    (spineJob?.state === "waiting" || spineJob?.state === "working");
  const close = useLayerExit(true, onClose);

  // One control only: the button, or the live download state. It sits in a
  // sticky bar between the jacket and the metadata, so the decision is never
  // below the fold. MD5, source and raw mirrors are diagnostics, below it.
  const action = !supported ? (
    <p
      className="settings-note result-unsupported"
      data-testid="result-unsupported"
    >
      Pocket Library reads EPUB and PDF only. This edition is a{" "}
      {result.extension.toUpperCase()} file, so it cannot be added here.
    </p>
  ) : download ? (
    <div
      className={`result-download-state is-${download.state}`}
      data-testid="result-download-state"
    >
      <p>{downloadStatusText(download, { preparing })}</p>
      {download.state === "running" || download.state === "queued" ? (
        <DownloadProgress download={download} />
      ) : null}
      {download.errorCode === "duplicate" ? (
        <p className="settings-note">
          The existing copy stays on your shelf; nothing new was added.
        </p>
      ) : null}
      {active ? (
        <button
          type="button"
          className="secondary-action"
          data-testid="result-download-cancel"
          onClick={onCancel}
        >
          Cancel
        </button>
      ) : download.state === "failed" || download.state === "cancelled" ? (
        <>
          <button
            type="button"
            className="secondary-action"
            data-testid="result-download-retry"
            onClick={onRetry}
          >
            Retry
          </button>
          {download.state === "failed" ? (
            <ReportAction testId="download-report" label="Report" />
          ) : null}
        </>
      ) : null}
    </div>
  ) : (
    <button
      type="button"
      className="primary-action search-download"
      data-testid="result-download"
      onClick={onDownload}
    >
      Download to library
    </button>
  );

  return (
    <div className="search-sheet-backdrop" onClick={close}>
      <section
        className="search-sheet"
        role="dialog"
        aria-modal="true"
        aria-label="Result details"
        data-testid="result-detail"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="search-sheet-head">
          <div>
            <p className="kicker">On the front desk</p>
            <h2>{result.title}</h2>
            <p className="search-sheet-author">
              {result.authors.join("; ") || "Author unknown"}
            </p>
          </div>
          <button
            type="button"
            className="sheet-close"
            data-testid="result-detail-close"
            aria-label="Close result details"
            onClick={close}
          >
            ×
          </button>
        </header>

        <ResultCoverPreview result={result} />

        <div className="search-sheet-action" data-testid="result-action">
          {action}
        </div>

        <dl className="search-detail-list">
          <div>
            <dt>Year</dt>
            <dd>{result.year ?? "Unknown"}</dd>
          </div>
          <div>
            <dt>Publisher</dt>
            <dd>{result.publisher ?? "Unknown"}</dd>
          </div>
          <div>
            <dt>Language</dt>
            <dd>{result.language ?? "Unknown"}</dd>
          </div>
          <div>
            <dt>Pages</dt>
            <dd>{result.pages ?? "Unknown"}</dd>
          </div>
          <div>
            <dt>Format</dt>
            <dd>{audio ? "Audiobook" : result.extension.toUpperCase()}</dd>
          </div>
          {duration ? (
            <div>
              <dt>Duration</dt>
              <dd>{duration}</dd>
            </div>
          ) : null}
          {parts > 1 ? (
            <div>
              <dt>Parts</dt>
              <dd>{parts}</dd>
            </div>
          ) : null}
          {audio && result.bitrateKbps ? (
            <div>
              <dt>Bitrate</dt>
              <dd>{result.bitrateKbps} kbps</dd>
            </div>
          ) : null}
          {audio && result.narrator ? (
            <div>
              <dt>Narrator</dt>
              <dd>{result.narrator}</dd>
            </div>
          ) : null}
          <div>
            <dt>Size</dt>
            <dd>{result.sizeText || "Unknown"}</dd>
          </div>
        </dl>

        <dl className="search-detail-diagnostics">
          <div>
            <dt>Source</dt>
            <dd>{result.source}</dd>
          </div>
          <div>
            <dt>MD5</dt>
            <dd>{result.md5}</dd>
          </div>
        </dl>

        <details className="search-mirrors" data-testid="result-mirrors">
          <summary>
            Mirrors <span aria-hidden="true">·</span> {result.mirrors.length}
          </summary>
          {result.mirrors.length === 0 ? (
            <p className="settings-note">No mirror links were listed.</p>
          ) : (
            <ul>
              {result.mirrors.map((mirror) => (
                <li key={mirror.url} data-testid="mirror-row">
                  <span className="mirror-label">{mirror.label}</span>
                  <span className="mirror-url">{mirror.url}</span>
                </li>
              ))}
            </ul>
          )}
        </details>

        <p className="settings-note">
          The file is fetched inside the app, checked for duplicates, named
          “Author - Title (Year)” and placed on the lowest shelf with room.
        </p>
      </section>
    </div>
  );
}
