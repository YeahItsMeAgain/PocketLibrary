import type {
  BookDetail,
  Narration,
  NarrationCandidate,
  TextCandidate,
} from "../platform";
import { AlignStatus } from "./AlignStatus";
import { alignmentShipped } from "../reader/shipped";

/** The two directions of an explicit pairing request. */
export interface PairRequest {
  textBookId: number;
  narrationBookId: number;
  title: string;
}

interface NarrationBlockProps {
  bookId: number;
  detail: BookDetail;
  narration: Narration | null;
  narrationCandidates: NarrationCandidate[];
  textCandidates: TextCandidate[];
  alignVerdict: string;
  pairPicker: boolean;
  pairConfirm: PairRequest | null;
  pairBusy: boolean;
  pairNotice: string | null;
  onTogglePicker: () => void;
  onChoosePair: (candidate: NarrationCandidate) => void;
  onChooseText: (candidate: TextCandidate) => void;
  onLookAgain: () => void;
  onUnpair: () => void;
  onConfirmPair: () => void;
  onKeepSeparate: () => void;
}

/**
 * The Narration block under the blurb: the one visible place to connect a
 * recording and the text it belongs to, in either direction.
 */
export function NarrationBlock({
  bookId,
  detail,
  narration,
  narrationCandidates,
  textCandidates,
  alignVerdict,
  pairPicker,
  pairConfirm,
  pairBusy,
  pairNotice,
  onTogglePicker,
  onChoosePair,
  onChooseText,
  onLookAgain,
  onUnpair,
  onConfirmPair,
  onKeepSeparate,
}: NarrationBlockProps) {
  const isAudio = detail.format === "audio";
  const candidates = isAudio ? textCandidates : narrationCandidates;

  return (
    <div
      className="detail-pairing"
      data-testid="detail-pairing"
      data-align-verdict={alignVerdict}
    >
      <p className="detail-pair-kicker">Narration</p>
      {isAudio ? (
        <>
          <p className="detail-note" data-testid="detail-narration">
            {narration
              ? narration.missing
                ? "This audiobook's files are missing from the library folder."
                : `Audiobook · ${narrationLength(narration)}`
              : "This audio Book has no narration."}
          </p>
          {narration?.missing ? (
            <MissingFiles
              narration={narration}
              pairBusy={pairBusy}
              onLookAgain={onLookAgain}
            />
          ) : narration ? (
            <button
              type="button"
              className="detail-pair-action"
              data-testid="detail-pair-text"
              disabled={pairBusy}
              onClick={onTogglePicker}
            >
              Connect the text
            </button>
          ) : null}
        </>
      ) : narration ? (
        <>
          <p className="detail-note" data-testid="detail-narration">
            {narration.missing
              ? "The narration's files are missing from the library folder."
              : `Narration paired · ${narrationLength(narration)}`}
          </p>
          {narration.missing ? (
            <p className="detail-missing-files" data-testid="detail-missing-files">
              Expected:{" "}
              {narration.missingFiles.join(", ") || "the original recording"}
            </p>
          ) : alignmentShipped() ? (
            <AlignStatus bookId={bookId} />
          ) : null}
          {alignVerdict === "mismatch" ? (
            <p
              className="detail-note"
              role="alert"
              data-testid="detail-align-mismatch"
            >
              This narration does not match this text. Unpair it to choose
              another recording.
            </p>
          ) : null}
          <div className="detail-pair-actions">
            {narration.missing ? (
              <button
                type="button"
                className="detail-pair-action"
                data-testid="detail-look-again"
                disabled={pairBusy}
                onClick={onLookAgain}
              >
                Look again
              </button>
            ) : null}
            <button
              type="button"
              className="detail-pair-action"
              data-testid="detail-pair-narration"
              disabled={pairBusy}
              onClick={onTogglePicker}
            >
              {narration.missing ? "Choose another narration" : "Replace"}
            </button>
            <button
              type="button"
              className="detail-pair-action"
              data-testid="detail-unpair"
              disabled={pairBusy}
              onClick={onUnpair}
            >
              Unpair
            </button>
          </div>
        </>
      ) : (
        <button
          type="button"
          className="detail-pair-action"
          data-testid="detail-pair-narration"
          disabled={pairBusy}
          onClick={onTogglePicker}
        >
          Connect an audiobook
        </button>
      )}

      {pairPicker ? (
        <div className="detail-pair-choices" data-testid="detail-pair-choices">
          {isAudio
            ? textCandidates.map((candidate) => (
                <button
                  key={candidate.bookId}
                  type="button"
                  className="detail-pair-choice"
                  data-testid="detail-pair-choice"
                  disabled={pairBusy}
                  onClick={() => onChooseText(candidate)}
                >
                  <b>{candidate.title}</b>
                  {candidate.authors.length > 0 ? (
                    <span>{candidate.authors.join(", ")}</span>
                  ) : null}
                </button>
              ))
            : narrationCandidates.map((candidate) => (
                <button
                  key={candidate.bookId}
                  type="button"
                  className="detail-pair-choice"
                  data-testid="detail-pair-choice"
                  disabled={pairBusy}
                  onClick={() => onChoosePair(candidate)}
                >
                  <b>{candidate.title}</b>
                  <span>
                    {candidate.durationMs
                      ? narrationLength(candidate)
                      : "duration unknown"}
                    {candidate.missing ? " · files missing" : ""}
                  </span>
                </button>
              ))}
          {candidates.length === 0 ? (
            <p className="detail-note">
              {isAudio
                ? "No text Book in this library is waiting for a narration."
                : "No other audiobook in this library is waiting to be paired."}
            </p>
          ) : null}
        </div>
      ) : null}

      {pairConfirm ? (
        <div className="detail-pair-confirm" data-testid="detail-pair-confirm">
          <p className="detail-note">
            “
            {pairConfirm.narrationBookId === bookId
              ? detail.title
              : pairConfirm.title}
            ” carries labels or a reading position of its own. Pairing removes
            that row and loses them.
          </p>
          <div className="detail-pair-confirm-actions">
            <button
              type="button"
              className="detail-pair-action"
              data-testid="detail-pair-confirm-yes"
              disabled={pairBusy}
              onClick={onConfirmPair}
            >
              Pair anyway
            </button>
            <button
              type="button"
              className="detail-pair-action"
              data-testid="detail-pair-confirm-no"
              disabled={pairBusy}
              onClick={onKeepSeparate}
            >
              Keep separate
            </button>
          </div>
        </div>
      ) : null}

      {pairNotice ? (
        <p className="detail-note" role="status" data-testid="detail-pair-notice">
          {pairNotice}
        </p>
      ) : null}
    </div>
  );
}

function MissingFiles({
  narration,
  pairBusy,
  onLookAgain,
}: {
  narration: Narration;
  pairBusy: boolean;
  onLookAgain: () => void;
}) {
  return (
    <>
      <p className="detail-missing-files" data-testid="detail-missing-files">
        Expected: {narration.missingFiles.join(", ") || "the original recording"}
      </p>
      <button
        type="button"
        className="detail-pair-action"
        data-testid="detail-look-again"
        disabled={pairBusy}
        onClick={onLookAgain}
      >
        Look again
      </button>
    </>
  );
}

/** A short human duration; a container may declare none. */
export function narrationLength(narration: { durationMs: number | null }): string {
  const minutes = narration.durationMs
    ? Math.max(1, Math.round(narration.durationMs / 60_000))
    : 0;
  if (minutes === 0) return "duration unknown";
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return hours > 0 ? `${hours}h ${rest}m` : `${rest}m`;
}
