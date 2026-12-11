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

import { AssetsPage } from "./AssetsPage";
import { usePackStatuses } from "./PacksPanel";

interface AssetsGateProps {
  /**
   * Ticket 06 seam: fired once when the packs transition from not-all-ready
   * to all-ready while this gate is mounted, so the shell can re-query the
   * spine status (queued spines must generate without a relaunch).
   */
  onAllReady?: () => void;
  children: ReactNode;
}

export function AssetsGate({ onAllReady, children }: AssetsGateProps) {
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

  // Game-style first launch: start every missing pack without a tap, but
  // only on a connection known to be online and unmetered. The shell's
  // supervisor runs one transfer at a time and queues the rest; a pack
  // that later becomes missing again is not re-started (autoStarted), and
  // paused/failed packs wait for their explicit controls rather than
  // looping retries.
  useEffect(() => {
    if (!packs || allReady) return;
    for (const pack of packs) {
      if (
        pack.state === "missing" &&
        pack.online &&
        !pack.metered &&
        !autoStarted.current.has(pack.bundleId)
      ) {
        autoStarted.current.add(pack.bundleId);
        onDownload(pack, false);
      }
    }
  }, [packs, allReady, onDownload]);

  if (allReady) return <>{children}</>;

  if (packs === null) {
    return (
      <main
        id="library-main"
        className="placeholder"
        data-testid="assets-loading"
        aria-busy="true"
      >
        <section className="placeholder-card">
          <p>Reading your downloads…</p>
        </section>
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
