import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";

import {
  isApiError,
  platform,
  type Book,
  type BookDetail,
  type EnrichmentMode,
  type EnrichmentOutcome,
  type Label,
  type Narration,
  type NarrationCandidate,
  type PlaybackState,
  type ReadingStatus,
} from "../platform";
import { useLayerExit } from "../navigation";
import { useSpineActivity } from "./spineActivity";
import { STATUS_LABELS } from "./spine";

// Editing and enrichment review are not on the read path. Loading them only
// when opened keeps the first tap's chunk smaller; both are idle-prefetched
// after the detail has settled.
const EditBook = lazy(() =>
  import("./EditBook").then((module) => ({ default: module.EditBook })),
);
const EnrichmentReview = lazy(() =>
  import("./EnrichmentReview").then((module) => ({
    default: module.EnrichmentReview,
  })),
);
const CoverChooser = lazy(() =>
  import("./CoverChooser").then((module) => ({
    default: module.CoverChooser,
  })),
);

export interface DetailPanelProps {
  bookId: number;
  shelfLabel: string;
  onClose: () => void;
  onRead: (book: Book) => void;
  onBookChanged: (patch: {
    id: number;
    title?: string;
    authors?: string[];
    pageCount?: number | null;
    readingStatus?: ReadingStatus;
    labels?: Label[];
    spineStyle?: BookDetail["spineStyle"];
  }) => void;
  onLabelsChanged: () => void;
  onDeleted: (bookId: number) => void;
  /** The shelf changed behind the Flip (a pairing merged or split rows). */
  onShelfChanged?: () => void;
}

export function DetailPanel({
  bookId,
  shelfLabel: shelfMarkLabel,
  onClose,
  onRead,
  onBookChanged,
  onLabelsChanged,
  onDeleted,
  onShelfChanged,
}: DetailPanelProps) {
  const [detail, setDetail] = useState<BookDetail | null>(null);
  const [narration, setNarration] = useState<Narration | null>(null);
  const [narrationCandidates, setNarrationCandidates] = useState<
    NarrationCandidate[]
  >([]);
  const [pairPicker, setPairPicker] = useState(false);
  const [pairConfirm, setPairConfirm] = useState<NarrationCandidate | null>(
    null,
  );
  const [pairBusy, setPairBusy] = useState(false);
  const [pairNotice, setPairNotice] = useState<string | null>(null);
  const [reading, setReading] = useState<Awaited<
    ReturnType<typeof platform.readingState>
  > | null>(null);
  const [playback, setPlayback] = useState<PlaybackState | null>(null);
  const [listenBusy, setListenBusy] = useState(false);
  const [listenNotice, setListenNotice] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [mode, setMode] = useState<EnrichmentMode>("off");
  const [enrichmentNotice, setEnrichmentNotice] = useState<string | null>(null);
  const [review, setReview] = useState<Extract<
    EnrichmentOutcome,
    { state: "needsReview" }
  > | null>(null);
  const [reviewBusy, setReviewBusy] = useState(false);
  const [reviewNotice, setReviewNotice] = useState<string | null>(null);
  const [blurbExpanded, setBlurbExpanded] = useState(false);
  const [blurbOverflowing, setBlurbOverflowing] = useState(false);
  const [blurbAnnouncement, setBlurbAnnouncement] = useState("");
  const [editOpen, setEditOpen] = useState(false);
  const [coverOpen, setCoverOpen] = useState(false);
  const blurbRef = useRef<HTMLParagraphElement>(null);
  const autoLookupDone = useRef<number | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const editRef = useRef<HTMLButtonElement>(null);
  const close = useLayerExit(true, onClose);
  const { enqueue: enqueueSpine } = useSpineActivity();

  useEffect(() => {
    let alive = true;
    setDetail(null);
    setReading(null);
    setFailed(false);
    setEnrichmentNotice(null);
    setReview(null);
    setReviewNotice(null);
    setBlurbExpanded(false);
    setBlurbOverflowing(false);
    setBlurbAnnouncement("");
    setEditOpen(false);
    setCoverOpen(false);
    setNarration(null);
    setNarrationCandidates([]);
    setPairPicker(false);
    setPairConfirm(null);
    setPairBusy(false);
    setPairNotice(null);
    setListenNotice(null);
    autoLookupDone.current = null;
    Promise.all([
      platform.getBookDetail(bookId),
      platform.readingState(bookId),
      platform.enrichmentSettings(),
      platform.narration(bookId),
      platform.narrationCandidates(bookId),
    ])
      .then(([next, state, settings, nextNarration, candidates]) => {
        if (!alive) return;
        setDetail(next);
        setReading(state);
        setMode(settings.mode);
        setNarration(nextNarration);
        setNarrationCandidates(candidates);
      })
      .catch(() => {
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
      // Leaving the Flip invalidates any in-flight lookup; a late result
      // writes nothing and cannot appear on another volume.
      void platform.cancelEnrichment(bookId).catch(() => {});
    };
  }, [bookId]);

  useEffect(() => {
    setBlurbExpanded(false);
  }, [detail?.description]);

  // The Flip only observes the native player; the service keeps reporting
  // while this panel, and even the WebView, is gone.
  useEffect(() => {
    let alive = true;
    const unsubscribe = platform.onPlayback((state) => {
      if (alive) setPlayback(state);
    });
    platform
      .playbackState()
      .then((state) => {
        if (alive) setPlayback(state);
      })
      .catch(() => {});
    return () => {
      alive = false;
      void unsubscribe.then((off) => off());
    };
  }, []);

  useLayoutEffect(() => {
    const el = blurbRef.current;
    if (!el || blurbExpanded) return;
    const measure = () => {
      setBlurbOverflowing(el.scrollHeight > el.clientHeight + 1);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    document.fonts?.addEventListener("loadingdone", measure);
    return () => {
      observer.disconnect();
      document.fonts?.removeEventListener("loadingdone", measure);
    };
  }, [detail?.description, blurbExpanded]);

  const toggleBlurb = useCallback(() => {
    setBlurbExpanded((expanded) => {
      setBlurbAnnouncement(expanded ? "Blurb collapsed." : "Blurb expanded.");
      return !expanded;
    });
  }, []);

  const openEdit = useCallback(() => {
    setEditOpen(true);
  }, []);

  const closeEdit = useCallback(() => {
    setEditOpen(false);
    requestAnimationFrame(() => editRef.current?.focus());
  }, []);

  const handleDetailChanged = useCallback((next: BookDetail) => {
    setDetail(next);
    setReading((current) =>
      current ? { ...current, status: next.readingStatus } : current,
    );
  }, []);

  const runLookup = useCallback(
    async (force: boolean) => {
      setEnrichmentNotice(null);
      try {
        const outcome = await platform.lookupEnrichment(bookId, force);
        if (outcome.state === "applied") {
          const next = await platform.getBookDetail(bookId);
          setDetail(next);
          enqueueSpine([bookId]);
          setEnrichmentNotice(
            `Added ${outcome.fields
              .map((field) => (field === "description" ? "blurb" : "cover"))
              .join(" and ")}.`,
          );
        } else if (outcome.state === "needsReview") {
          setReview(outcome);
          setReviewNotice(null);
        } else if (outcome.state === "noMatch") {
          setEnrichmentNotice(
            outcome.reason === "nothing_missing" ||
              outcome.reason === "nothing_changed"
              ? "Nothing was missing; the file's details are unchanged."
              : "No online match found for this edition.",
          );
        } else if (outcome.state === "unavailable") {
          setEnrichmentNotice(outcome.message);
        }
      } catch (error) {
        setEnrichmentNotice(
          isApiError(error)
            ? error.message
            : "The online source could not answer just now. The book is unchanged.",
        );
      }
    },
    [bookId, enqueueSpine],
  );

  useEffect(() => {
    if (
      !detail ||
      mode !== "automatic" ||
      !detail.enrichment.hasGap ||
      autoLookupDone.current === bookId
    ) {
      return;
    }
    // The entrance animation owns the first half second. An online lookup can
    // resolve with a new cover (and a spine job) mid-flight; wait until the
    // frame has settled so that work never lands on an animating layer.
    autoLookupDone.current = bookId;
    const timer = window.setTimeout(() => {
      void runLookup(false);
    }, 520);
    return () => window.clearTimeout(timer);
  }, [detail, mode, bookId, runLookup]);

  useEffect(() => {
    if (!detail) return;
    // Editing and review are not on the read path; warm their chunks once the
    // open has settled, so the first Edit tap is still instant.
    const timer = window.setTimeout(() => {
      void import("./EditBook");
      void import("./EnrichmentReview");
      void import("./CoverChooser");
    }, 900);
    return () => window.clearTimeout(timer);
  }, [detail]);

  const acceptCandidate = useCallback(
    async (candidateKey: string) => {
      setReviewBusy(true);
      setReviewNotice(null);
      try {
        const outcome = await platform.acceptEnrichmentCandidate(
          bookId,
          candidateKey,
        );
        if (outcome.state === "applied") {
          setDetail(await platform.getBookDetail(bookId));
          setReview(null);
          setEnrichmentNotice("The chosen edition was applied.");
          enqueueSpine([bookId]);
        } else if (outcome.state === "noMatch") {
          setReviewNotice("Nothing was missing for that edition.");
        } else if (outcome.state === "unavailable") {
          setReviewNotice(outcome.message);
        }
      } catch (error) {
        setReviewNotice(
          isApiError(error)
            ? error.message
            : "That match could not be applied. Nothing changed.",
        );
      } finally {
        setReviewBusy(false);
      }
    },
    [bookId, enqueueSpine],
  );

  useEffect(() => {
    // The frame mounts with its data, so focus moves at the same moment the
    // entrance animation starts rather than onto a transient shell.
    if (detail || failed) closeRef.current?.focus();
  }, [detail, failed]);

  const refreshPairing = useCallback(async () => {
    setNarration(await platform.narration(bookId));
    setNarrationCandidates(await platform.narrationCandidates(bookId));
  }, [bookId]);

  const runPair = useCallback(
    async (candidate: NarrationCandidate, confirm: boolean) => {
      setPairBusy(true);
      setPairNotice(null);
      try {
        const outcome = await platform.pairNarration(
          bookId,
          candidate.bookId,
          confirm,
        );
        if (outcome.state === "needsConfirmation") {
          setPairConfirm(candidate);
          setPairPicker(false);
          return;
        }
        setPairConfirm(null);
        setPairPicker(false);
        setDetail(await platform.getBookDetail(bookId));
        await refreshPairing();
        setPairNotice("Paired. This Book now offers Read and Listen.");
        onShelfChanged?.();
      } catch (error) {
        setPairNotice(
          isApiError(error)
            ? error.message
            : "That narration could not be paired. Nothing changed.",
        );
      } finally {
        setPairBusy(false);
      }
    },
    [bookId, onShelfChanged, refreshPairing],
  );

  const runUnpair = useCallback(async () => {
    setPairBusy(true);
    setPairNotice(null);
    try {
      await platform.unpairNarration(bookId);
      setDetail(await platform.getBookDetail(bookId));
      await refreshPairing();
      setPairNotice(
        "Unpaired. The narration is its own Audiobook again; both files stay where they are.",
      );
      onShelfChanged?.();
    } catch (error) {
      setPairNotice(
        isApiError(error)
          ? error.message
          : "That narration could not be unpaired. Nothing changed.",
      );
    } finally {
      setPairBusy(false);
    }
  }, [bookId, onShelfChanged, refreshPairing]);

  const choosePair = useCallback(
    (candidate: NarrationCandidate) => {
      void runPair(candidate, false);
    },
    [runPair],
  );

  const authors =
    detail && detail.authors.length > 0
      ? detail.authors.join(" · ")
      : "Unknown author";
  const editionYear = detail?.publishedDate?.slice(0, 4);
  const byline = [authors, editionYear, `Shelf ${shelfMarkLabel}`]
    .filter(Boolean)
    .join(" · ");
  const readLabel =
    detail?.readingStatus === "reading"
      ? "Continue reading"
      : detail?.readingStatus === "finished"
        ? "Read again"
        : "Read";
  const activePlayback = playback?.bookId === bookId ? playback : null;
  const isListening =
    activePlayback?.status === "playing" ||
    activePlayback?.status === "buffering";
  const listenLabel = isListening
    ? "Pause"
    : activePlayback?.status === "paused"
      ? "Resume"
      : "Listen";

  const toggleListen = async () => {
    if (!detail) return;
    setListenBusy(true);
    setListenNotice(null);
    try {
      if (isListening) {
        setPlayback(await platform.playbackPause());
      } else {
        setPlayback(
          await platform.playbackPlay(
            bookId,
            activePlayback?.status === "paused"
              ? activePlayback.positionMs
              : undefined,
          ),
        );
      }
    } catch (error) {
      setListenNotice(
        isApiError(error) ? error.message : "Playback could not be started.",
      );
    } finally {
      setListenBusy(false);
    }
  };
  const sticker =
    detail?.readingStatus === "finished"
      ? { kind: "gold" as const, text: "✓" }
      : detail?.readingStatus === "reading"
        ? {
            kind: "paper" as const,
            text: `${Math.round((reading?.progress ?? 0) * 100)}%`,
          }
        : null;

  const readingProgress = Math.round((reading?.progress ?? 0) * 100);
  return (
    <>
      <button
        type="button"
        className="detail-scrim"
        aria-label="Close book detail"
        onClick={close}
      />
      {failed || detail ? (
      <section
        className="detail d3 d4 is-open"
        role="dialog"
        aria-modal="true"
        aria-labelledby="detail-title"
        data-testid="book-detail"
      >
        <button
          ref={closeRef}
          type="button"
          className="close"
          aria-label="Back to shelf"
          onClick={close}
        >
          <span aria-hidden="true">×</span>
        </button>
        <div className="d3-wrap">
          <div className="detail-stage v3d-frame v4d-frame">
            <div className="detail-toolbar">
              <button
                type="button"
                className="btn-back"
                data-testid="detail-back"
                aria-label="Back to shelf"
                onClick={close}
              >
                <span className="arrow" aria-hidden="true">←</span>
                <span>Back to shelf</span>
              </button>
              {detail ? (
                <button
                  ref={editRef}
                  type="button"
                  className="detail-edit-action"
                  data-testid="detail-edit"
                  aria-haspopup="dialog"
                  onClick={() => openEdit()}
                >
                  Edit
                </button>
              ) : null}
            </div>

            {failed ? (
              <div className="detail-loading">
                <p className="v3d-top" aria-hidden="true">✦ ❦ ✦</p>
                <h2 id="detail-title">This volume is unavailable</h2>
                <p>The book could not be opened just now.</p>
              </div>
            ) : detail === null ? (
              <div className="detail-loading" aria-busy="true">
                <p className="v3d-top" aria-hidden="true">✦ ❦ ✦</p>
                <h2 id="detail-title">Opening…</h2>
              </div>
            ) : (
              <>
                <p className="v3d-top" aria-hidden="true">✦ ❦ ✦</p>
                <div className="v3d-coverwrap v4d-coverwrap">
                  <div className="v4-cover">
                    <div className="v4-cover-art">
                      {detail.coverDataUrl ? (
                        <img
                          data-testid="detail-cover"
                          src={detail.coverDataUrl}
                          alt={`Cover of ${detail.title}`}
                          loading="eager"
                          decoding="async"
                        />
                      ) : (
                        <div className="cover cov-lg" aria-hidden="true">
                          <span className="cov-frame" />
                          <span className="cov-title">{detail.title}</span>
                          <span className="cov-orn">❦</span>
                          <span className="cov-author">
                            {detail.authors.join(" · ") || "Unknown"}
                          </span>
                          <span className="cov-imprint">Pocket Library</span>
                        </div>
                      )}
                    </div>
                    <span className="v4-pages" aria-hidden="true" />
                    <span className="v4-hinge" aria-hidden="true" />
                    {sticker ? (
                      <span
                        className={`sticker sticker-${sticker.kind}`}
                        data-testid="detail-sticker"
                        data-sticker={sticker.kind}
                        aria-label={
                          sticker.kind === "gold"
                            ? "Finished"
                            : `${sticker.text} read`
                        }
                      >
                        {sticker.kind === "gold" ? (
                          <>
                            <span className="gstar" aria-hidden="true">✦</span>
                            <span className="gsub">Finished</span>
                          </>
                        ) : (
                          <>
                            <span className="pct">
                              {sticker.text.replace("%", "")}
                              <i>%</i>
                            </span>
                            <span className="psub" aria-hidden="true" />
                          </>
                        )}
                      </span>
                    ) : null}
                    <button
                      type="button"
                      className="v4-cover-hit"
                      data-testid="detail-change-cover"
                      aria-haspopup="dialog"
                      aria-label={`Change the cover of ${detail.title}`}
                      onClick={() => setCoverOpen(true)}
                    >
                      <span className="v4-cover-hit-label" aria-hidden="true">
                        Change cover
                      </span>
                    </button>
                  </div>
                </div>

                <h2 id="detail-title" data-testid="detail-title">
                  {detail.title}
                </h2>
                <p className="byline" data-testid="detail-author">
                  {byline}
                </p>
                {detail.series ? (
                  <p className="detail-series">{detail.series}</p>
                ) : null}
                <div className="orn-rule" aria-hidden="true">❧</div>

                <div className="blurb-block">
                  <div
                    className={`blurb-clamp${
                      blurbExpanded ? " is-expanded" : ""
                    }${blurbOverflowing ? " has-overflow" : ""}`}
                  >
                    <p
                      id="detail-blurb-text"
                      ref={blurbRef}
                      className="blurb"
                      data-testid="detail-blurb"
                    >
                      {detail.description ??
                        "No blurb was printed with this edition."}
                    </p>
                  </div>
                  {blurbOverflowing ? (
                    <button
                      type="button"
                      className="blurb-toggle"
                      data-testid="blurb-toggle"
                      aria-expanded={blurbExpanded}
                      aria-controls="detail-blurb-text"
                      onClick={toggleBlurb}
                    >
                      {blurbExpanded ? "Show less" : "Read more"}
                    </button>
                  ) : null}
                  <span
                    className="visually-hidden"
                    role="status"
                    aria-live="polite"
                    data-testid="blurb-announcement"
                  >
                    {blurbAnnouncement}
                  </span>
                </div>

                {detail.readingStatus === "reading" ? (
                  <div className="progress">
                    <div className="p-cap">
                      <span>Progress</span>
                      <span>{readingProgress}%</span>
                    </div>
                    <span className="bar">
                      <i style={{ width: `${readingProgress}%` }} />
                    </span>
                  </div>
                ) : null}

                <p className="detail-status-line" data-testid="detail-status">
                  <span>Status</span>
                  <b>{STATUS_LABELS[detail.readingStatus]}</b>
                </p>

                <div
                  className="detail-labels dlabels"
                  data-testid="detail-labels"
                >
                  {detail.labels.length > 0 ? (
                    detail.labels.map((label) => (
                      <span
                        key={label.id}
                        className="detail-label-chip dlabel is-static"
                        data-testid="detail-label-chip"
                        style={
                          {
                            "--lc": label.colour,
                            "--li": "#f8edd6",
                            backgroundColor: label.colour,
                          } as CSSProperties
                        }
                      >
                        {label.name}
                      </span>
                    ))
                  ) : (
                    <span className="detail-label-none">No labels</span>
                  )}
                </div>
                {enrichmentNotice ? (
                  <p
                    className="detail-note"
                    role="status"
                    data-testid="detail-enrichment-notice"
                  >
                    {enrichmentNotice}
                  </p>
                ) : null}

                <div className="meta-strip" data-testid="detail-meta">
                  <span>
                    <em>Edition</em>
                    <b>{detail.publishedDate?.slice(0, 4) ?? "—"}</b>
                  </span>
                  <span>
                    <em>Shelf</em>
                    <b>{shelfMarkLabel}</b>
                  </span>
                  <span>
                    <em>Format</em>
                    <b>{detail.format.toUpperCase()}</b>
                  </span>
                  <span>
                    <em>Labels</em>
                    <b>{detail.labels.length}</b>
                  </span>
                </div>
                <p className="detail-fine">
                  {[
                    detail.publisher,
                    detail.language ? `Language ${detail.language}` : null,
                    detail.pageCount ? `${detail.pageCount} pages` : null,
                    detail.identifier,
                  ]
                    .filter(Boolean)
                    .join(" · ") || "Pocket Library edition"}
                </p>

                {detail.format === "epub" ? (
                  <div className="detail-pairing" data-testid="detail-pairing">
                    {narration ? (
                      <>
                        <p className="detail-note" data-testid="detail-narration">
                          Narration paired · {narrationLength(narration)}
                          {narration.missing ? " · missing from the folder" : ""}
                        </p>
                        <button
                          type="button"
                          className="detail-pair-action"
                          data-testid="detail-unpair"
                          disabled={pairBusy}
                          onClick={() => void runUnpair()}
                        >
                          Unpair
                        </button>
                      </>
                    ) : (
                      <>
                        <button
                          type="button"
                          className="detail-pair-action"
                          data-testid="detail-pair-narration"
                          disabled={pairBusy || narrationCandidates.length === 0}
                          title={
                            narrationCandidates.length === 0
                              ? "No narration was found in this library."
                              : "Pair an audio Book with this Book."
                          }
                          onClick={() => {
                            if (narrationCandidates.length === 1) {
                              choosePair(narrationCandidates[0]);
                            } else {
                              setPairPicker((open) => !open);
                            }
                          }}
                        >
                          Pair narration
                        </button>
                        {narrationCandidates.length === 0 ? (
                          <p className="detail-note">
                            No narration was found in this library.
                          </p>
                        ) : null}
                        {pairPicker ? (
                          <div
                            className="detail-pair-choices"
                            data-testid="detail-pair-choices"
                          >
                            {narrationCandidates.map((candidate) => (
                              <button
                                key={candidate.bookId}
                                type="button"
                                className="detail-pair-choice"
                                data-testid="detail-pair-choice"
                                disabled={pairBusy}
                                onClick={() => choosePair(candidate)}
                              >
                                {candidate.title}
                                {candidate.durationMs
                                  ? ` · ${narrationLength(candidate)}`
                                  : ""}
                              </button>
                            ))}
                          </div>
                        ) : null}
                        {pairConfirm ? (
                          <div
                            className="detail-pair-confirm"
                            data-testid="detail-pair-confirm"
                          >
                            <p className="detail-note">
                              “{pairConfirm.title}” carries labels or a reading
                              position of its own. Pairing removes that row and
                              loses them.
                            </p>
                            <div className="detail-pair-confirm-actions">
                              <button
                                type="button"
                                className="detail-pair-action"
                                data-testid="detail-pair-confirm-yes"
                                disabled={pairBusy}
                                onClick={() => void runPair(pairConfirm, true)}
                              >
                                Pair anyway
                              </button>
                              <button
                                type="button"
                                className="detail-pair-action"
                                data-testid="detail-pair-confirm-no"
                                disabled={pairBusy}
                                onClick={() => setPairConfirm(null)}
                              >
                                Keep separate
                              </button>
                            </div>
                          </div>
                        ) : null}
                      </>
                    )}
                    {pairNotice ? (
                      <p
                        className="detail-note"
                        role="status"
                        data-testid="detail-pair-notice"
                      >
                        {pairNotice}
                      </p>
                    ) : null}
                  </div>
                ) : null}

                {detail.format !== "audio" ? (
                <button
                  type="button"
                  className="btn-read"
                  data-testid="detail-read"
                  onClick={() => onRead(detail)}
                >
                  <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
                    <path d="M10 4.4C8.3 3.2 6.2 2.9 3 3.1v12.1c3.2-.2 5.3.1 7 1.3 1.7-1.2 3.8-1.5 7-1.3V3.1c-3.2-.2-5.3.1-7 1.3z" stroke="currentColor" strokeWidth="1.3" strokeLinejoin="round" />
                    <path d="M10 4.6v11.9" stroke="currentColor" strokeWidth="1.1" />
                  </svg>
                  <span>{readLabel}</span>
                </button>
                ) : null}
                {narration ? (
                  <button
                    type="button"
                    className="btn-read btn-listen"
                    data-testid="detail-listen"
                    disabled={listenBusy}
                    onClick={() => void toggleListen()}
                  >
                    <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
                      <path d="M4 11a6 6 0 0 1 12 0" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
                      <path d="M4 11v3.2c0 .9.7 1.6 1.6 1.6h1.1V11H4zM16 11v3.2c0 .9-.7 1.6-1.6 1.6h-1.1V11H16z" stroke="currentColor" strokeWidth="1.2" strokeLinejoin="round" />
                    </svg>
                    <span>{listenLabel}</span>
                  </button>
                ) : null}
                {activePlayback && activePlayback.status !== "idle" ? (
                  <p
                    className="detail-note"
                    role="status"
                    data-testid="detail-playback"
                  >
                    {activePlayback.status === "playing"
                      ? "Playing"
                      : activePlayback.status === "buffering"
                        ? "Buffering"
                        : activePlayback.status === "paused"
                          ? "Paused"
                          : activePlayback.status === "ended"
                            ? "Finished"
                            : "Playback failed"}
                    {activePlayback.status === "playing" ||
                    activePlayback.status === "paused"
                      ? ` · ${playbackClock(activePlayback.positionMs)}`
                      : ""}
                  </p>
                ) : null}
                {listenNotice ? (
                  <p
                    className="detail-note"
                    role="status"
                    data-testid="detail-listen-notice"
                  >
                    {listenNotice}
                  </p>
                ) : null}
                <button
                  type="button"
                  className="btn-return"
                  data-testid="detail-return"
                  onClick={close}
                >
                  Return to shelf
                </button>
              </>
            )}
          </div>
          <p className="hint">Tap outside or press Esc to close</p>
        </div>
      </section>
      ) : null}
      <Suspense fallback={null}>
        {editOpen && detail ? (
          <EditBook
            bookId={bookId}
            initialDetail={detail}
            onClose={closeEdit}
            onDetailChanged={handleDetailChanged}
            onBookChanged={onBookChanged}
            onLabelsChanged={onLabelsChanged}
            onDeleted={onDeleted}
          />
        ) : null}
        {coverOpen && detail ? (
          <CoverChooser
            bookId={bookId}
            bookTitle={detail.title}
            onClose={() => setCoverOpen(false)}
            onChanged={(next) => {
              handleDetailChanged(next);
              enqueueSpine([bookId]);
            }}
          />
        ) : null}
        {review ? (
          <EnrichmentReview
            candidates={review.candidates}
            attribution={review.attribution}
            busy={reviewBusy}
            notice={reviewNotice}
            onChoose={(candidate) => void acceptCandidate(candidate.key)}
            onClose={() => {
              setReview(null);
              setReviewNotice(null);
            }}
          />
        ) : null}
      </Suspense>
    </>
  );
}

/** `m:ss` (or `h:mm:ss`) from a narration's milliseconds. */
function playbackClock(positionMs: number): string {
  const total = Math.max(0, Math.floor(positionMs / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(seconds)}`
    : `${minutes}:${pad(seconds)}`;
}

/** A short human duration for the Flip; a container may declare none. */
function narrationLength(narration: { durationMs: number | null }): string {
  const minutes = narration.durationMs
    ? Math.max(1, Math.round(narration.durationMs / 60_000))
    : 0;
  if (minutes === 0) return "duration unknown";
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return hours > 0 ? `${hours} h ${rest} min` : `${rest} min`;
}
