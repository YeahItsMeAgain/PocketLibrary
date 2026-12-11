/**
 * The Assets screen (ticket 05): the mandatory first-launch gate for
 * missing packs, game-style — a full-screen loading moment in the
 * library's own gold-on-dark language: the masthead title block, one
 * big percent figure over one overall progress bar, one plain status
 * line that always matches reality, and at most one quiet action when
 * a state truly needs one (Pause while moving, Resume, Try again, or
 * the metered sized override). It stays up until every pinned pack is
 * ready; there are no per-pack rows or download options here (Settings
 * keeps those), and no manual start button on an ordinary connection —
 * the gate auto-started the packs and the supervisor owns the rest.
 */
import type { PackStatus } from "../platform";
import { CrestMark } from "../shell/Masthead";
import type { PackActions } from "./PacksPanel";
import { formatPackSize, overallAssetsPercent } from "./packCopy";

interface AssetsPageProps extends PackActions {
  packs: PackStatus[];
}

/** The masthead title block shared with the gate's opening moment. */
export function AssetsStageTitle() {
  return (
    <>
      <p className="assets-kicker">Bibliotheca Domestica</p>
      <CrestMark className="assets-crest" />
      <h1 className="assets-title">Pocket Library</h1>
      <div className="assets-rule" aria-hidden="true">
        <span>❦</span>
      </div>
    </>
  );
}

export function AssetsPage({
  packs,
  busyId,
  onDownload,
  onPause,
}: AssetsPageProps) {
  const percent = overallAssetsPercent(packs);
  const receivedBytes = packs.reduce(
    (sum, pack) => sum + Math.min(pack.receivedBytes, pack.totalBytes),
    0,
  );
  const totalBytes = packs.reduce((sum, pack) => sum + pack.totalBytes, 0);

  const active = packs.filter(
    (pack) => pack.state === "downloading" || pack.state === "queued",
  );
  const failed = packs.filter((pack) => pack.state === "failed");
  const paused = packs.filter((pack) => pack.state === "paused");
  const waitingWifi = packs.filter(
    (pack) => pack.state === "waitingForWifi",
  );
  const waitingNetwork = packs.filter(
    (pack) => pack.state === "waitingForNetwork",
  );
  const busy = busyId !== null;
  const wireBytes = (rows: PackStatus[]) =>
    rows.reduce((sum, pack) => sum + pack.downloadBytes, 0);

  // One status line, and it is the only status text on the page: the
  // big figure and the bar's own value carry the percent, so nothing
  // here can say "Downloading · 0%" while the pack is really waiting.
  // `waitingForWifi` splits on the wire flags: a classified metered
  // connection is online+metered (say so, offer the sized override);
  // the boot-time Unknown is offline+metered on the wire (say we are
  // preparing — the classification pull resolves it within a tick).
  let statusLine = "Preparing your library…";
  let statusFailed = false;
  let primary: {
    label: string;
    testId: string;
    className: string;
    run: () => void;
  } | null = null;
  if (active.length > 0) {
    statusLine =
      "Downloading… you can leave the app; it carries on in the background.";
    primary = {
      label: "Pause",
      testId: "assets-pause",
      className: "secondary-action assets-action",
      run: () => active.forEach((pack) => onPause(pack)),
    };
  } else if (failed.length > 0) {
    statusLine = failed[0].error ?? "Something stopped. Try again.";
    statusFailed = true;
    primary = {
      label: "Try again",
      testId: "assets-primary-action",
      className: "primary-action assets-action",
      run: () => failed.forEach((pack) => onDownload(pack, false)),
    };
  } else if (paused.length > 0) {
    statusLine = "Paused — resume whenever you're ready.";
    primary = {
      label: "Resume",
      testId: "assets-primary-action",
      className: "primary-action assets-action",
      run: () => paused.forEach((pack) => onDownload(pack, false)),
    };
  } else if (waitingWifi.length > 0) {
    // "Anyway" is only honest when the connection is KNOWN metered
    // (online+metered on the wire). While classification is still
    // resolving (boot-time Unknown), the tap is a plain Download.
    const knownMetered = waitingWifi.some((pack) => pack.online);
    if (knownMetered) {
      statusLine = "Waiting for Wi-Fi — or download now on this connection.";
    }
    primary = {
      label: `${knownMetered ? "Download anyway" : "Download"} · ${formatPackSize(wireBytes(waitingWifi))}`,
      testId: "assets-primary-action",
      className: "secondary-action assets-action",
      run: () => waitingWifi.forEach((pack) => onDownload(pack, true)),
    };
  } else if (waitingNetwork.length > 0) {
    statusLine = "Waiting for a connection…";
  }

  return (
    <main id="library-main" className="assets-stage" data-testid="assets-page">
      <div className="assets-stage-inner">
        <AssetsStageTitle />
        <p className="assets-percent" aria-hidden="true">
          {percent}
          <span>%</span>
        </p>
        <div
          className="assets-progress"
          role="progressbar"
          data-testid="assets-progress"
          aria-valuemin={0}
          aria-valuemax={totalBytes}
          aria-valuenow={receivedBytes}
          aria-valuetext={`${percent}%`}
        >
          <div
            className="assets-progress-fill"
            style={{ width: `${percent}%` }}
          />
        </div>
        <p
          className={`assets-status${statusFailed ? " assets-status-failed" : ""}`}
          role="status"
          data-testid="assets-status"
        >
          {statusLine}
        </p>

        {primary ? (
          <div className="assets-actions">
            <button
              type="button"
              className={primary.className}
              data-testid={primary.testId}
              disabled={busy}
              onClick={primary.run}
            >
              {primary.label}
            </button>
          </div>
        ) : null}
      </div>
    </main>
  );
}
