/**
 * The Assets screen (ticket 05): the mandatory first-launch gate for
 * missing packs, game-style. It stays up until every pinned pack is
 * ready — there is no skip or continue. On an unmetered connection the
 * gate auto-starts the downloads (see AssetsGate) and this page is a
 * loading bar; on a metered connection the sized tap starts them. Every
 * size is the pack's exact wire bytes.
 */
import type { PackStatus } from "../platform";
import { PackList, type PackActions } from "./PacksPanel";
import { formatPackSize, overallAssetsPercent } from "./packCopy";

interface AssetsPageProps extends PackActions {
  packs: PackStatus[];
}

export function AssetsPage({
  packs,
  busyId,
  onDownload,
  onPause,
  onCancel,
}: AssetsPageProps) {
  const percent = overallAssetsPercent(packs);
  const receivedBytes = packs.reduce(
    (sum, pack) => sum + Math.min(pack.receivedBytes, pack.totalBytes),
    0,
  );
  const totalBytes = packs.reduce((sum, pack) => sum + pack.totalBytes, 0);
  const waiting = packs.filter((pack) => pack.state === "waitingForWifi");
  const actionable = packs.filter(
    (pack) =>
      pack.state === "missing" ||
      pack.state === "paused" ||
      pack.state === "failed",
  );
  const started = packs.some(
    (pack) =>
      pack.state === "downloading" ||
      pack.state === "queued" ||
      pack.state === "waitingForWifi" ||
      pack.state === "waitingForNetwork",
  );

  const downloadAll = () => {
    const targets = waiting.length > 0 ? waiting : actionable;
    const allowMetered = waiting.length > 0;
    for (const pack of targets) onDownload(pack, allowMetered);
  };
  const allTargets = waiting.length > 0 ? waiting : actionable;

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

        <PackList
          packs={packs}
          busyId={busyId}
          onDownload={onDownload}
          onPause={onPause}
          onCancel={onCancel}
        />

        {allTargets.length > 0 ? (
          <div className="assets-actions">
            <button
              type="button"
              className="primary-action"
              data-testid="assets-download-all"
              disabled={busyId !== null}
              onClick={downloadAll}
            >
              {waiting.length > 0
                ? `Download anyway · ${formatPackSize(allTargets.reduce((sum, pack) => sum + pack.downloadBytes, 0))}`
                : `Download all · ${formatPackSize(allTargets.reduce((sum, pack) => sum + pack.downloadBytes, 0))}`}
            </button>
          </div>
        ) : null}

        {started ? (
          <p className="settings-note">
            You can leave the app — downloads keep going in the background
            and this page carries on where they left off.
          </p>
        ) : null}
      </section>
    </main>
  );
}
