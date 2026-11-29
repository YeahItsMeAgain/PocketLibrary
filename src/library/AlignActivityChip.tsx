import { usePlayback } from "../player/PlaybackProvider";
import { useAlignActivity } from "./alignActivity";

const STAGE_LABELS = {
  preparing: "Preparing the narration",
  transcribing: "Transcribing the chapter",
  matching: "Matching sentences",
} as const;

/**
 * A quiet global line for automatic alignment. It names a real stage and can
 * be stopped; completed chapters are already on disk. Hidden in the reader,
 * where Follow has its own explanation.
 */
export function AlignActivityChip() {
  const { status, stop, resume } = useAlignActivity();
  const { readerOpen } = usePlayback();
  if (readerOpen || !status) return null;

  const queue = status.queue;
  const active =
    queue.running ||
    queue.pending > 0 ||
    queue.currentBookId !== null ||
    status.model.state === "downloading";
  if (!active) return null;

  const total =
    queue.completed + queue.pending + (queue.currentBookId !== null ? 1 : 0);
  const stage =
    queue.stage !== null
      ? STAGE_LABELS[queue.stage]
      : status.model.state === "downloading"
        ? "Downloading the model"
        : "Preparing the narration";

  return (
    <div
      className={`spine-activity align-activity${queue.paused ? " is-paused" : ""}`}
      data-testid="align-activity"
      data-paused={queue.paused}
      data-stage={queue.stage ?? status.model.state}
      data-running={queue.running}
      role="status"
      aria-live="polite"
    >
      <span className="spine-activity-text">
        {stage} · {queue.completed} of {total}
      </span>
      <button
        type="button"
        className="spine-activity-action"
        data-testid={queue.paused ? "align-resume" : "align-stop"}
        onClick={queue.paused ? resume : stop}
      >
        {queue.paused ? "Resume" : "Stop aligning"}
      </button>
    </div>
  );
}
