/**
 * The Assets route gate (ticket 05) — deliberately localized here so the
 * ticket-06 completion re-query only has to touch the `onAllReady` seam.
 *
 * Mounted by `App.tsx` around the library wall once the library is ready.
 * Missing-ness is re-derived from `pack_status` on every mount and poll —
 * never from a persisted flag — so an upgrade over installed packs falls
 * straight through to the wall and starts no download. `dismissed` is the
 * shell's in-memory per-launch state: once the reader continues without
 * downloading, the gate stays open for the rest of the launch.
 */
import { useEffect, useRef, useState, type ReactNode } from "react";

import { AssetsPage } from "./AssetsPage";
import { usePackStatuses } from "./PacksPanel";

interface AssetsGateProps {
  /** In-memory per-launch dismissal, owned by the shell. */
  dismissed: boolean;
  onDismiss: () => void;
  /**
   * Ticket 06 seam: fired once when the packs transition from not-all-ready
   * to all-ready while this gate is mounted, so the shell can re-query the
   * spine status (queued spines must generate without a relaunch).
   */
  onAllReady?: () => void;
  children: ReactNode;
}

export function AssetsGate({
  dismissed,
  onDismiss,
  onAllReady,
  children,
}: AssetsGateProps) {
  const [settled, setSettled] = useState(false);
  const { packs, busyId, onDownload, onPause, onCancel } =
    usePackStatuses(!dismissed && !settled);
  const wasNotReady = useRef(false);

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

  if (dismissed || allReady) return <>{children}</>;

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
      onContinue={onDismiss}
    />
  );
}
