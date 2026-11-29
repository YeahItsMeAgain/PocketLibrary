import type { Download } from "../platform";
import { useSpineReaderOpen } from "../library/spineActivity";
import {
  aggregateDownloadRate,
  downloadActiveCount,
  downloadSummaryText,
} from "./manager";
import { useDownloadRates } from "./useDownloadRate";

/**
 * A quiet shelf-side notice while a transfer runs, so the person can see the
 * delivery hatch without opening the drawer. The manager screen does the
 * detailed work; this is only an entrance and a count.
 */
export function DownloadsChip({
  downloads,
  onOpen,
}: {
  downloads: Download[];
  onOpen: () => void;
}) {
  const rates = useDownloadRates(downloads);
  const readerOpen = useSpineReaderOpen();
  const active = downloadActiveCount(downloads);
  if (readerOpen || active === 0) return null;

  const rate = aggregateDownloadRate(downloads, rates);
  const detail = downloadSummaryText(downloads, rate);
  return (
    <div className="downloads-chip" data-testid="downloads-chip">
      <span className="downloads-chip-text">
        Delivery <span aria-hidden="true">·</span> {detail}
      </span>
      <button
        type="button"
        className="downloads-chip-action"
        data-testid="downloads-chip-open"
        aria-label="Open downloads"
        onClick={onOpen}
      >
        Open
      </button>
    </div>
  );
}
