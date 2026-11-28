import type { Download } from "../platform";

/**
 * Seed the download poller's "already seen" sets from its first snapshot.
 *
 * Only terminal rows are remembered. A queued or running row is exactly the
 * work still owed a spine when it lands, so keeping it unseen lets the next
 * poll treat its completion as fresh. Remembering it here used to swallow the
 * completion of any download that was already in flight at launch.
 */
export function seedDownloadTracking(
  rows: readonly Download[],
  announced: Set<number>,
  failed: Set<number>,
): void {
  for (const row of rows) {
    if (row.state === "completed" || row.state === "cancelled") {
      announced.add(row.id);
    }
    if (row.state === "failed") failed.add(row.id);
  }
}
