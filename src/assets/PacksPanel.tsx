/**
 * The shared pack list and its polling hook (ticket 05).
 *
 * One list drives the Assets page, the Settings panel and the pairing-time
 * alignment status, so every surface issues the same tap-first commands and
 * and discloses the same exact sizes. Progress is re-read from `pack_status`
 * on a short poll while a surface is mounted; leaving a surface never stops
 * a started download (the shell's service owns the bytes).
 */
import { useCallback, useEffect, useRef, useState } from "react";

import { platform, type PackStatus } from "../platform";
import {
  formatPackSize,
  packDescription,
  packPercent,
  packShortId,
  packStateLine,
} from "./packCopy";
import "./packs.css";

const POLL_MS = 450;

export interface PackActions {
  busyId: string | null;
  onDownload: (pack: PackStatus, allowMetered: boolean) => void;
  onPause: (pack: PackStatus) => void;
  onCancel: (pack: PackStatus) => void;
}

/**
 * Poll `pack_status` while enabled. A failed read fails open to `[]` on the
 * first attempt (the library must never be trapped behind the gate by an
 * unreadable pack list) and keeps the last good rows afterwards.
 */
export function usePackStatuses(enabled = true) {
  const [packs, setPacks] = useState<PackStatus[] | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const aliveRef = useRef(true);

  const refresh = useCallback(async (): Promise<PackStatus[] | null> => {
    try {
      const rows = await platform.packStatus();
      if (aliveRef.current) setPacks(rows);
      return rows;
    } catch {
      if (aliveRef.current) setPacks((current) => current ?? []);
      return null;
    }
  }, []);

  useEffect(() => {
    aliveRef.current = true;
    if (!enabled) return;
    void refresh();
    const timer = window.setInterval(() => void refresh(), POLL_MS);
    return () => {
      aliveRef.current = false;
      window.clearInterval(timer);
    };
  }, [enabled, refresh]);

  const act = useCallback(
    async (
      bundleId: string,
      run: () => Promise<PackStatus>,
    ): Promise<void> => {
      setBusyId(bundleId);
      try {
        const row = await run();
        setPacks((current) =>
          current
            ? current.map((pack) =>
                pack.bundleId === row.bundleId ? row : pack,
              )
            : current,
        );
      } catch {
        await refresh();
      } finally {
        setBusyId(null);
      }
    },
    [refresh],
  );

  const onDownload = useCallback(
    (pack: PackStatus, allowMetered: boolean) => {
      void act(pack.bundleId, () =>
        platform.packDownload(pack.bundleId, allowMetered),
      );
    },
    [act],
  );
  const onPause = useCallback(
    (pack: PackStatus) => {
      void act(pack.bundleId, () => platform.packPause(pack.bundleId));
    },
    [act],
  );
  const onCancel = useCallback(
    (pack: PackStatus) => {
      void act(pack.bundleId, () => platform.packCancel(pack.bundleId));
    },
    [act],
  );

  return { packs, busyId, refresh, onDownload, onPause, onCancel };
}

function PackProgress({ pack, short }: { pack: PackStatus; short: string }) {
  const showBar =
    pack.state === "downloading" ||
    ((pack.state === "paused" || pack.state === "failed") &&
      pack.receivedBytes > 0);
  if (!showBar) return null;
  const percent = packPercent(pack);
  return (
    <div
      className="pack-progress"
      role="progressbar"
      data-testid={`pack-progress-${short}`}
      aria-valuemin={0}
      aria-valuemax={pack.totalBytes}
      aria-valuenow={Math.min(pack.receivedBytes, pack.totalBytes)}
      aria-valuetext={`${percent}%`}
    >
      <div
        className="pack-progress-fill"
        style={{ width: `${percent}%` }}
      />
    </div>
  );
}

function PackRow({ pack, actions }: { pack: PackStatus; actions: PackActions }) {
  const short = packShortId(pack.bundleId);
  const busy = actions.busyId === pack.bundleId;
  const size = formatPackSize(pack.downloadBytes);
  const meteredNote =
    pack.metered && pack.online ? (
      <p className="pack-note settings-note" data-testid={`pack-metered-${short}`}>
        This connection is metered, so nothing downloads until you say so.
      </p>
    ) : null;

  const controls = (() => {
    switch (pack.state) {
      case "ready":
        return null;
      case "missing":
        return (
          <div className="pack-actions">
            <button
              type="button"
              className="primary-action"
              data-testid={`pack-download-${short}`}
              disabled={busy}
              onClick={() => actions.onDownload(pack, false)}
            >
              Download
            </button>
          </div>
        );
      case "paused":
        return (
          <div className="pack-actions">
            <button
              type="button"
              className="primary-action"
              data-testid={`pack-resume-${short}`}
              disabled={busy}
              onClick={() => actions.onDownload(pack, false)}
            >
              Resume
            </button>
          </div>
        );
      case "failed":
        return (
          <div className="pack-actions">
            <button
              type="button"
              className="primary-action"
              data-testid={`pack-download-${short}`}
              disabled={busy}
              onClick={() => actions.onDownload(pack, false)}
            >
              Download again
            </button>
          </div>
        );
      case "waitingForWifi":
        return (
          <>
            <p className="pack-note settings-note">
              Nothing downloads on this connection until you say so. On Wi-Fi
              it carries on by itself.
            </p>
            <div className="pack-actions">
              <button
                type="button"
                className="primary-action"
                data-testid={`pack-download-anyway-${short}`}
                disabled={busy}
                onClick={() => actions.onDownload(pack, true)}
              >
                {`Download anyway · ${size}`}
              </button>
              <button
                type="button"
                className="secondary-action"
                data-testid={`pack-cancel-${short}`}
                disabled={busy}
                onClick={() => actions.onCancel(pack)}
              >
                Cancel
              </button>
            </div>
          </>
        );
      case "waitingForNetwork":
        return (
          <>
            <p className="pack-note settings-note">
              It carries on by itself when a connection returns.
            </p>
            <div className="pack-actions">
              <button
                type="button"
                className="secondary-action"
                data-testid={`pack-cancel-${short}`}
                disabled={busy}
                onClick={() => actions.onCancel(pack)}
              >
                Cancel
              </button>
            </div>
          </>
        );
      case "queued":
        return (
          <div className="pack-actions">
            <button
              type="button"
              className="secondary-action"
              data-testid={`pack-pause-${short}`}
              disabled={busy}
              onClick={() => actions.onPause(pack)}
            >
              Pause
            </button>
            <button
              type="button"
              className="secondary-action"
              data-testid={`pack-cancel-${short}`}
              disabled={busy}
              onClick={() => actions.onCancel(pack)}
            >
              Cancel
            </button>
          </div>
        );
      case "downloading":
        return (
          <div className="pack-actions">
            <button
              type="button"
              className="secondary-action"
              data-testid={`pack-pause-${short}`}
              disabled={busy}
              onClick={() => actions.onPause(pack)}
            >
              Pause
            </button>
            <button
              type="button"
              className="secondary-action"
              data-testid={`pack-cancel-${short}`}
              disabled={busy}
              onClick={() => actions.onCancel(pack)}
            >
              Cancel
            </button>
          </div>
        );
    }
  })();

  return (
    <li
      className="pack-row"
      data-testid={`pack-${short}`}
      data-bundle-id={pack.bundleId}
      data-state={pack.state}
    >
      <div className="pack-head">
        <h3 className="pack-title">{pack.title}</h3>
        <p className="pack-size" data-testid={`pack-size-${short}`}>
          {size}
        </p>
      </div>
      {packDescription(pack.bundleId) ? (
        <p className="pack-description settings-note">
          {packDescription(pack.bundleId)}
        </p>
      ) : null}
      <p className="pack-state" data-testid={`pack-state-${short}`} role="status">
        {packStateLine(pack)}
      </p>
      {pack.state === "failed" && pack.error ? (
        <p className="action-error" role="alert" data-testid={`pack-error-${short}`}>
          {pack.error}
        </p>
      ) : null}
      <PackProgress pack={pack} short={short} />
      {pack.state === "missing" ? meteredNote : null}
      {controls}
    </li>
  );
}

/** Every pack, in catalog order, with the controls its state affords. */
export function PackList({
  packs,
  busyId,
  onDownload,
  onPause,
  onCancel,
}: { packs: PackStatus[] } & PackActions) {
  const actions: PackActions = { busyId, onDownload, onPause, onCancel };
  return (
    <ul className="pack-list">
      {packs.map((pack) => (
        <PackRow key={pack.bundleId} pack={pack} actions={actions} />
      ))}
    </ul>
  );
}

/**
 * The pairing-time affordance: one pack's controls beside the alignment
 * status. Renders nothing once the pack is ready, so the existing honest
 * "model is not installed" line is unchanged in every other state.
 */
export function PackAction({ bundleId }: { bundleId: string }) {
  const { packs, busyId, onDownload, onPause, onCancel } =
    usePackStatuses(true);
  const pack = packs?.find((candidate) => candidate.bundleId === bundleId);
  if (!pack || pack.state === "ready") return null;
  return (
    <PackList
      packs={[pack]}
      busyId={busyId}
      onDownload={onDownload}
      onPause={onPause}
      onCancel={onCancel}
    />
  );
}

/** The Settings → Model downloads panel; the same commands as the Assets page. */
export function PacksSection() {
  const { packs, busyId, onDownload, onPause, onCancel } =
    usePackStatuses(true);
  return (
    <section
      className="settings-section"
      aria-labelledby="settings-packs"
      data-testid="settings-packs"
    >
      <h3 id="settings-packs">Model downloads</h3>
      <p className="settings-note">
        Optional packs, fetched once on tap and kept across upgrades. Nothing
        downloads on a metered connection without the sized override, and the
        library works without them.
      </p>
      {packs && packs.length > 0 ? (
        <PackList
          packs={packs}
          busyId={busyId}
          onDownload={onDownload}
          onPause={onPause}
          onCancel={onCancel}
        />
      ) : (
        <p className="settings-note" data-testid="settings-packs-loading">
          Reading downloads…
        </p>
      )}
    </section>
  );
}
