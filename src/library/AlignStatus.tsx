/**
 * One honest line about this Book's alignment.
 *
 * Follow is the reader's promise that the text keeps up with the voice, and
 * until now the only place that said anything about it was inside the reader.
 * The Flip is where a reader asks "is this recording aligned, and if not why",
 * so it answers here: the window in flight with its own clock and a
 * conservative ETA, how far the map already reaches, the window it is missing
 * and why, or the failure the worker reported — which used to exist only as a
 * log line.
 */
import { platform, type AlignStage } from "../platform";
import { usePlayback } from "../player/PlaybackProvider";
import {
  alignedAt,
  alignedEnd,
  formatClock as clock,
  formatEta,
  owedSummary,
} from "../reader/follow";
import { useAlignActivity } from "./alignActivity";
import { ALIGN_BUNDLE_ID } from "../alignSpec";
import { PackAction } from "../assets/PacksPanel";

const STAGE: Record<AlignStage, string> = {
  preparing: "reading the narration",
  transcribing: "listening to the window",
  matching: "matching the text",
};

function Line({
  state,
  text,
}: {
  state: string;
  text: string;
}) {
  return (
    <p
      className={`detail-align is-${state}`}
      data-testid="detail-align-status"
      data-state={state}
      role="status"
    >
      {text}
    </p>
  );
}

export function AlignStatus({ bookId }: { bookId: number }) {
  const { status, artifacts, errors, resume } = useAlignActivity();
  const { state: playback } = usePlayback();
  if (!status) return null;
  const queue = status.queue;
  const artifact = artifacts[bookId] ?? null;

  // A pause has no current window (it went back to the front of the queue), so
  // this has to come before the per-Book branches: otherwise the Flip falls
  // through to "waiting to align" while nothing is allowed to run.
  if (queue.paused) {
    return (
      <p
        className="detail-align is-paused"
        data-testid="detail-align-status"
        data-state="paused"
        role="status"
      >
        <span>Alignment is paused. Play this book to carry on.</span>
        <button
          type="button"
          className="detail-align-action"
          data-testid="detail-align-resume"
          onClick={() => resume()}
        >
          Resume
        </button>
      </p>
    );
  }

  // The worker is on this Book right now.
  if (queue.currentBookId === bookId) {
    if (queue.window) {
      const { alignedMs, durationMs, etaMs } = queue.window;
      return (
        <Line
          state="running"
          text={`Aligning your place · ${clock(alignedMs)} of ${clock(
            durationMs,
          )} · about ${formatEta(etaMs)} left`}
        />
      );
    }
    return (
      <Line
        state="running"
        text={`Aligning · ${STAGE[queue.stage ?? "preparing"]}`}
      />
    );
  }

  const end = alignedEnd(artifact);
  const owed = queue.owed.filter((item) => item.bookId === bookId);
  const hole = owedSummary(owed, end);
  if (hole) {
    return (
      <p
        className={`detail-align is-${hole.state}`}
        data-testid="detail-align-status"
        data-state={hole.state}
        role="status"
      >
        <span>{hole.text}</span>
        {owed.some((item) => item.exhausted) ? (
          <button
            type="button"
            className="detail-align-action"
            data-testid="detail-align-retry"
            onClick={() => {
              void platform.alignBook(bookId).catch(() => {});
            }}
          >
            Try again
          </button>
        ) : null}
      </p>
    );
  }
  if (end !== null && end > 0 && artifact?.pairing !== "mismatch") {
    // "Aligned up to" is the map's far edge, which is not the same question as
    // "is this place aligned". When the Book is playing and the voice sits
    // before the map or in a hole between windows, the reader's Follow is off
    // there; saying "More follows your place" here would contradict it.
    const position = playback?.bookId === bookId ? playback.positionMs : null;
    // Only a live voice can be "your place". With nothing playing, the far
    // edge is all this line knows, and claiming more would contradict the
    // reader the moment the Book opens somewhere the map does not cover.
    const here =
      artifact?.complete ||
      (position !== null &&
        (alignedAt(artifact, position) || position >= end - 1_000));
    return (
      <Line
        state={here ? "ready" : "queued"}
        text={
          artifact?.complete
            ? `Aligned through the whole recording, to ${clock(end)}.`
            : here
              ? `Aligned up to ${clock(end)}. More follows your place.`
              : position === null
                ? `Aligned up to ${clock(end)}.`
                : `Aligned up to ${clock(end)}. This place is not matched to the text.`
        }
      />
    );
  }

  const failure = errors[bookId];
  if (failure) {
    return (
      <p
        className="detail-align is-failed"
        data-testid="detail-align-status"
        data-state="failed"
        role="status"
      >
        <span>Alignment stopped: {failure}</span>
        <button
          type="button"
          className="detail-align-action"
          data-testid="detail-align-retry"
          onClick={() => {
            void platform.alignBook(bookId).catch(() => {});
          }}
        >
          Try again
        </button>
      </p>
    );
  }

  if (status.model.state === "downloading") {
    const percent = Math.round(
      (status.model.receivedBytes / Math.max(1, status.model.totalBytes)) * 100,
    );
    return (
      <Line state="model" text={`Downloading the alignment model · ${percent}%`} />
    );
  }
  if (status.model.state === "missing") {
    return (
      <>
        <Line
          state="model"
          text="The alignment model is not installed, so Follow cannot start."
        />
        {/* Ticket 05: offer the align pack download in place. */}
        <PackAction bundleId={ALIGN_BUNDLE_ID} />
      </>
    );
  }
  if (status.model.state === "error") {
    return (
      <Line
        state="model"
        text="The alignment model could not be loaded, so Follow cannot start."
      />
    );
  }
  if (queue.stopped) {
    return (
      <Line
        state="stopped"
        text="Alignment is stopped. Play to start it again."
      />
    );
  }
  if (queue.pending > 0) {
    return <Line state="queued" text="Waiting to align your place." />;
  }
  if (queue.currentBookId !== null) {
    return (
      <Line
        state="queued"
        text="Another Book is aligning. This one follows it."
      />
    );
  }
  return (
    <Line
      state="idle"
      text="Not aligned yet. Play this book and the text follows your place."
    />
  );
}
