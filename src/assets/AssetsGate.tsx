/**
 * The Assets route gate (ticket 05, mandatory since the game-style
 * first-launch change) — deliberately localized here so the ticket-06
 * completion re-query only has to touch the `onAllReady` seam.
 *
 * Mounted by `App.tsx` around the library wall once the library is ready.
 * Missing-ness is re-derived from `pack_status` on every mount and poll —
 * never from a persisted flag — so an upgrade over installed packs falls
 * straight through to the wall and starts no download. While any pinned
 * pack is not ready the gate stays up: there is no dismissal or skip.
 * Missing packs auto-start on an unmetered connection (the shell queues
 * them one at a time); on a metered connection the page's sized tap is
 * the start, exactly as before.
 */
import { useEffect, useRef, useState, type ReactNode } from "react";

import { AssetsPage, AssetsStageTitle } from "./AssetsPage";
import { usePackStatuses } from "./PacksPanel";

interface AssetsGateProps {
  /**
   * Ticket 06 seam: fired once when the packs transition from not-all-ready
   * to all-ready while this gate is mounted, so the shell can re-query the
   * spine status (queued spines must generate without a relaunch).
   */
  onAllReady?: () => void;
  /**
   * Fired when the gate starts/stops covering the library, so the shell
   * can stand its global activity chips and the app-update banner down
   * behind the mandatory page.
   */
  onGateActiveChange?: (active: boolean) => void;
  children: ReactNode;
}

export function AssetsGate({
  onAllReady,
  onGateActiveChange,
  children,
}: AssetsGateProps) {
  const [settled, setSettled] = useState(false);
  const { packs, busyId, onDownload, onPause, onCancel } =
    usePackStatuses(!settled);
  const wasNotReady = useRef(false);
  const autoStarted = useRef<Set<string>>(new Set());

  const allReady =
    packs !== null && packs.every((pack) => pack.state === "ready");

  useEffect(() => {
    if (packs === null) return;
    if (allReady) {
      // Installed packs stay installed this launch; stop polling them.
      setSettled(true);
      if (wasNotReady.current) {
        wasNotReady.current = false;
        onAllReady?.();
      }
      return;
    }
    wasNotReady.current = true;
  }, [packs, allReady, onAllReady]);

  // Game-style first launch: start every missing pack without a tap. The
  // call itself is the safe move on any connection: the shell supervisor
  // spends no bytes on a metered or lost connection (the pack parks in
  // Waiting-for-Wi-Fi/Network for its sized override) and runs one
  // transfer at a time on an unmetered one, queuing the rest. Gating this
  // on the reported online/metered flags deadlocked on device, where both
  // read as boot-time Unknown until a download starts the service. A pack
  // that becomes missing again is not re-started (autoStarted), and
  // paused/failed packs wait for the page's single action rather than
  // looping retries.
  useEffect(() => {
    if (!packs || allReady) return;
    for (const pack of packs) {
      if (
        pack.state === "missing" &&
        !autoStarted.current.has(pack.bundleId)
      ) {
        autoStarted.current.add(pack.bundleId);
        onDownload(pack, false);
      }
    }
  }, [packs, allReady, onDownload]);

  useEffect(() => {
    onGateActiveChange?.(!allReady);
    return () => onGateActiveChange?.(false);
  }, [allReady, onGateActiveChange]);

  if (allReady) return <>{children}</>;

  if (packs === null) {
    // The opening moment of the same loading stage, before the pack
    // totals are known: title block and one honest status line only.
    return (
      <main
        id="library-main"
        className="assets-stage"
        data-testid="assets-loading"
        aria-busy="true"
      >
        <div className="assets-stage-inner">
          <AssetsStageTitle />
          <p className="assets-status" role="status">
            Reading your downloads…
          </p>
        </div>
      </main>
    );
  }

  return (
    <AssetsPage
      packs={packs}
      busyId={busyId}
      onDownload={onDownload}
      onPause={onPause}
      onCancel={onCancel}
    />
  );
}
