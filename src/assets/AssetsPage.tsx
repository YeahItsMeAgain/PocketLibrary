/**
 * The Assets screen (ticket 05): the first-launch gate for missing packs.
 *
 * Shown only while a pinned pack is not ready; dismissal is the parent's
 * in-memory per-launch state (`onContinue`), never persisted. Every size is
 * the pack's exact wire bytes, and nothing downloads until a tap.
 */
import type { PackStatus } from "../platform";
import { PackList, type PackActions } from "./PacksPanel";
import { formatPackSize } from "./packCopy";

interface AssetsPageProps extends PackActions {
  packs: PackStatus[];
  onContinue: () => void;
}

export function AssetsPage({
  packs,
  busyId,
  onDownload,
  onPause,
  onCancel,
  onContinue,
}: AssetsPageProps) {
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
        <h2>Optional model downloads</h2>
        <div className="rule" aria-hidden="true">
          <span>❧</span>
        </div>
        <p>
          Your library works without these. Download a pack now or fetch it
          later from Settings — nothing downloads until you tap, and a pack
          fetched once is kept across upgrades.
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
            Downloads you started keep going in the background. Their
            progress stays visible here and in Settings.
          </p>
        ) : null}

        <div className="assets-actions">
          <button
            type="button"
            className="secondary-action"
            data-testid="assets-continue"
            onClick={onContinue}
          >
            Continue without downloading
          </button>
        </div>
      </section>
    </main>
  );
}
