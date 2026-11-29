import { useEffect, useMemo, useRef, useState } from "react";

import type { Download } from "../platform";

interface Snapshot {
  bytes: number;
  at: number;
  changedAt: number;
  rate: number | null;
}

function sameRates(
  left: Record<number, number>,
  right: Record<number, number>,
): boolean {
  const keys = Object.keys(left);
  if (keys.length !== Object.keys(right).length) return false;
  return keys.every((key) => left[Number(key)] === right[Number(key)]);
}

/**
 * Smoothed bytes-per-second for every running row, keyed by download id.
 *
 * The queue polls the byte counter; the rate is the derivative of that
 * counter, smoothed over successive polls. A row that stops changing loses its
 * rate after 2.5s rather than showing a stale speed. The whole map is rebuilt
 * in one effect so the manager can show an aggregate rate without a second
 * poller or one timer per row.
 */
export function useDownloadRates(
  downloads: Download[],
): ReadonlyMap<number, number> {
  const [rates, setRates] = useState<Record<number, number>>({});
  const snapshots = useRef(new Map<number, Snapshot>());

  useEffect(() => {
    const now = performance.now();
    const seen = snapshots.current;
    const next: Record<number, number> = {};
    const live = new Set<number>();

    for (const download of downloads) {
      if (download.state !== "running") continue;
      live.add(download.id);
      const previous = seen.get(download.id);
      if (previous) {
        if (download.bytes > previous.bytes) {
          const seconds = (now - previous.at) / 1000;
          if (seconds > 0.05) {
            const instant = (download.bytes - previous.bytes) / seconds;
            const smoothed =
              previous.rate == null
                ? instant
                : previous.rate * 0.5 + instant * 0.5;
            seen.set(download.id, {
              bytes: download.bytes,
              at: now,
              changedAt: now,
              rate: smoothed,
            });
            next[download.id] = smoothed;
            continue;
          }
        }
        // A stalled mirror has no rate to report; show bytes only.
        if (now - previous.changedAt > 2500) {
          seen.set(download.id, { ...previous, at: now, rate: null });
          continue;
        }
        seen.set(download.id, { ...previous, at: now });
        if (previous.rate != null) next[download.id] = previous.rate;
        continue;
      }
      seen.set(download.id, {
        bytes: download.bytes,
        at: now,
        changedAt: now,
        rate: null,
      });
    }

    for (const id of seen.keys()) {
      if (!live.has(id)) seen.delete(id);
    }
    setRates((current) => (sameRates(current, next) ? current : next));
  }, [downloads]);

  return useMemo(
    () =>
      new Map(
        Object.entries(rates).map(([id, rate]) => [Number(id), rate] as const),
      ),
    [rates],
  );
}

/** One row's rate; a thin wrapper so the inline progress stays self-contained. */
export function useDownloadRate(download: Download): number | null {
  const rows = useMemo(() => [download], [download]);
  const rates = useDownloadRates(rows);
  return rates.get(download.id) ?? null;
}
