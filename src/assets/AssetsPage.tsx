/**
 * The Assets screen (ticket 05): the mandatory first-launch gate for
 * missing packs, game-style — one overall loading bar and at most one
 * plain action. It stays up until every pinned pack is ready; there are
 * no per-pack rows or download options here (Settings keeps those).
 *
 * Missing packs auto-start from AssetsGate; this page only ever offers
 * the single sensible action for the current aggregate state (Pause while
 * moving, Resume, Try again, or the metered sized override). Per-pack
 * detail lives in Settings.
 */
import type { PackStatus } from "../platform";
import type { PackActions } from "./PacksPanel";
import { formatPackSize, overallAssetsPercent } from "./packCopy";

interface AssetsPageProps extends PackActions {
  packs: PackStatus[];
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
  const missing = packs.filter((pack) => pack.state === "missing");
  const busy = busyId !== null;
  const wireBytes = (rows: PackStatus[]) =>
    rows.reduce((sum, pack) => sum + pack.downloadBytes, 0);

  let statusLine = "Getting your library ready…";
  let primary: { label: string; testId: string; run: () => void } | null =
    null;
  if (active.length > 0) {
    statusLine =
      "Downloading… you can leave the app; it carries on in the background.";
    primary = {
      label: "Pause",
      testId: "assets-pause",
      run: () => active.forEach((pack) => onPause(pack)),
    };
  } else if (failed.length > 0) {
    statusLine = failed[0].error ?? "Something stopped. Try again.";
    primary = {
      label: "Try again",
      testId: "assets-primary-action",
      run: () => failed.forEach((pack) => onDownload(pack, false)),
    };
  } else if (paused.length > 0) {
    statusLine = "Paused — resume whenever you're ready.";
    primary = {
      label: "Resume",
      testId: "assets-primary-action",
      run: () => paused.forEach((pack) => onDownload(pack, false)),
    };
  } else if (waitingWifi.length > 0) {
    statusLine = "Waiting for Wi-Fi — or download now on this connection.";
    primary = {
      label: `Download anyway · ${formatPackSize(wireBytes(waitingWifi))}`,
      testId: "assets-primary-action",
      run: () => waitingWifi.forEach((pack) => onDownload(pack, true)),
    };
  } else if (waitingNetwork.length > 0) {
    statusLine = "Waiting for a connection…";
  } else if (missing.length > 0) {
    primary = {
      label: `Download · ${formatPackSize(wireBytes(missing))}`,
      testId: "assets-primary-action",
      run: () => missing.forEach((pack) => onDownload(pack, false)),
    };
  }

  return (
    <main id="library-main" className="placeholder" data-testid="assets-page">
      <section className="placeholder-card">
        <p className="kicker">Assets</p>
        <h2>Downloading your library assets</h2>
        <div className="rule" aria-hidden="true">
          <span>❧</span>
        </div>
        <p>
          PocketLibrary is fetching its spine-art and narration models —
          about{" "}
          {formatPackSize(
            packs.reduce((sum, pack) => sum + pack.downloadBytes, 0),
          )}{" "}
          in total, once only. They are kept across upgrades, and your
          shelves open as soon as they arrive.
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
        <p className="assets-progress-label" role="status">
          Downloading assets · {percent}%
        </p>
        <p className="settings-note" data-testid="assets-status">
          {statusLine}
        </p>

        {primary ? (
          <div className="assets-actions">
            <button
              type="button"
              className="primary-action"
              data-testid={primary.testId}
              disabled={busy}
              onClick={primary.run}
            >
              {primary.label}
            </button>
          </div>
        ) : null}
      </section>
    </main>
  );
}
