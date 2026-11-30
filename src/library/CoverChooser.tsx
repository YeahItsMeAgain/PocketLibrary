import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";

import {
  isApiError,
  platform,
  type BookDetail,
  type CoverChoices,
  type CoverOption,
} from "../platform";
import { useLayerExit } from "../navigation";
import { useSpineActivity } from "./spineActivity";

interface CoverChooserProps {
  bookId: number;
  bookTitle: string;
  onClose: () => void;
  onChanged: (detail: BookDetail) => void;
}

interface DeviceChoice {
  token: string;
  option: CoverOption;
  warning: string | null;
}

type Lookup =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "found"; options: CoverOption[] }
  | { kind: "empty"; reason: string }
  | { kind: "error"; message: string };

const SOURCE_LABELS: Record<string, string> = {
  embedded: "From this book",
  rendered: "From this book",
  generated: "Generated plate",
  open_library: "Open Library",
  internet_archive: "Internet Archive",
  device: "This device",
  audiobookbay: "AudiobookBay",
};

function sourceLabel(option: CoverOption): string {
  return SOURCE_LABELS[option.source] ?? option.source;
}

function optionAria(option: CoverOption, current: boolean): string {
  const base = current
    ? `Current jacket, ${sourceLabel(option)}: ${option.label}`
    : `Preview ${sourceLabel(option)} jacket: ${option.label}`;
  return option.detail ? `${base}. ${option.detail}` : base;
}

/** Two cover options are the same jacket when their cached bytes match. */
function sameCover(left: CoverOption | null, right: CoverOption | null) {
  return Boolean(
    left?.previewDataUrl &&
      right?.previewDataUrl &&
      left.previewDataUrl === right.previewDataUrl,
  );
}

/** Honest copy for each kind of "nothing to show". */
function emptyCopy(reason: string): { title: string; body: string } {
  switch (reason) {
    case "covers_rejected":
      return {
        title: "Jackets came back, but none could be used.",
        body: "Open Library listed jackets for this book and every one was unreadable, too small or not jacket-shaped. Nothing was saved.",
      };
    case "covers_unavailable":
      return {
        title: "Jackets were listed, but none could be downloaded.",
        body: "The records are there; the images were not. Try again in a moment, or choose an image from this device.",
      };
    case "no_result":
      return {
        title: "Open Library has no record of this book.",
        body: "The title or author may be spelled differently there. Check them in Edit, or choose an image from this device.",
      };
    case "no_cover":
      return {
        title: "Open Library knows this book but lists no jacket.",
        body: "Nothing was downloaded, so nothing was rejected. Choose an image from this device, or keep the current jacket.",
      };
    default:
      return {
        title: "No online jacket matched this edition.",
        body: "Choose an image from this device, or keep the current jacket.",
      };
  }
}

export function CoverChooser({
  bookId,
  bookTitle,
  onClose,
  onChanged,
}: CoverChooserProps) {
  const [choices, setChoices] = useState<CoverChoices | null>(null);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [device, setDevice] = useState<DeviceChoice | null>(null);
  const [lookup, setLookup] = useState<Lookup>({ kind: "idle" });
  const [applyBusy, setApplyBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  const sheetRef = useRef<HTMLElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const close = useLayerExit(true, onClose);
  const { enqueue: enqueueSpine } = useSpineActivity();

  useEffect(() => {
    let alive = true;
    platform
      .coverChoices(bookId)
      .then((next) => {
        if (!alive) return;
        setChoices(next);
        setSelectedKey(next.current?.key ?? next.original.key);
      })
      .catch((error) => {
        if (!alive) return;
        setNotice(
          isApiError(error)
            ? error.message
            : "The cover choices could not be opened just now.",
        );
      });
    return () => {
      alive = false;
    };
  }, [bookId]);

  // The sheet is the only layer above the Flip; keep focus inside it and put
  // it on the close control, so Escape, Tab and a screen reader all agree
  // about where the reader is.
  useEffect(() => {
    closeRef.current?.focus();
  }, []);

  const onKeyDown = useCallback((event: ReactKeyboardEvent) => {
    if (event.key !== "Tab" || !sheetRef.current) return;
    const focusable = Array.from(
      sheetRef.current.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), [href], [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.offsetParent !== null);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    } else if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    }
  }, []);

  const current = choices?.current ?? null;
  const original = choices?.original ?? null;

  /**
   * The jackets the reader may choose. The file's own cover is an action
   * ("Original"), not a tile, so the grid never repeats the hero image.
   */
  const options = useMemo(() => {
    const found = lookup.kind === "found" ? lookup.options : [];
    return [...found, ...(device ? [device.option] : [])];
  }, [lookup, device]);

  const selected =
    (selectedKey && options.find((option) => option.key === selectedKey)) ||
    (selectedKey === current?.key ? current : null) ||
    (selectedKey === original?.key ? original : null) ||
    null;
  const selectionIsCurrent = Boolean(
    selected && (selected.key === current?.key || sameCover(selected, current)),
  );
  const warning =
    device && selected?.key === device.option.key
      ? device.warning
      : (selected?.warning ?? null);
  const needsAcknowledgement = Boolean(warning) && !acknowledged;

  const pick = useCallback(
    (option: CoverOption) => {
      setSelectedKey(
        sameCover(option, current) && current ? current.key : option.key,
      );
      setAcknowledged(false);
      setNotice(null);
    },
    [current],
  );

  const keepCurrent = useCallback(() => {
    setSelectedKey(current?.key ?? original?.key ?? null);
    setAcknowledged(false);
    setNotice(null);
  }, [current, original]);

  const findCovers = useCallback(async () => {
    setLookup({ kind: "loading" });
    setNotice(null);
    try {
      const outcome = await platform.lookupCoverCandidates(bookId);
      if (outcome.state === "found") {
        setLookup({ kind: "found", options: outcome.candidates });
        setChoices((previous) =>
          previous ? { ...previous, online: outcome.candidates } : previous,
        );
      } else if (outcome.state === "noMatch") {
        setLookup({ kind: "empty", reason: outcome.reason });
      } else if (outcome.state === "cancelled") {
        setLookup({
          kind: "error",
          message:
            "That search was interrupted before it finished. Try again.",
        });
      } else {
        setLookup({ kind: "error", message: outcome.message });
      }
    } catch (error) {
      setLookup({
        kind: "error",
        message: isApiError(error)
          ? error.message
          : "Open Library could not answer just now. The current jacket is unchanged.",
      });
    }
  }, [bookId]);

  const chooseFromDevice = useCallback(async () => {
    setNotice(null);
    try {
      const preview = await platform.chooseDeviceCover(bookId);
      if (!preview) return;
      const option: CoverOption = {
        key: `device:${preview.token}`,
        source: "device",
        label: "Image from this device",
        detail: `${preview.width} × ${preview.height} image, kept on this device.`,
        previewDataUrl: preview.previewDataUrl,
        isCurrent: false,
        isOriginal: false,
        warning: preview.warning ?? undefined,
      };
      setDevice({
        token: preview.token,
        option,
        warning: preview.warning,
      });
      pick(option);
    } catch (error) {
      setNotice(
        isApiError(error)
          ? error.message
          : "That image could not be used. The current jacket is unchanged.",
      );
    }
  }, [bookId, pick]);

  const useSelected = useCallback(async () => {
    if (!selected || selectionIsCurrent || !selected.previewDataUrl) return;
    if (needsAcknowledgement) return;
    setApplyBusy(true);
    setNotice(null);
    try {
      if (device && selected.key === device.option.key) {
        await platform.applyDeviceCover(bookId, device.token, acknowledged);
      } else {
        await platform.applyCoverChoice(bookId, selected, acknowledged);
      }
      const detail = await platform.getBookDetail(bookId);
      onChanged(detail);
      enqueueSpine([bookId]);
      close();
    } catch (error) {
      if (isApiError(error) && error.code === "cover_needs_acknowledgement") {
        setNotice(error.message);
      } else {
        setNotice(
          isApiError(error)
            ? error.message
            : "That jacket could not be saved. The old jacket is unchanged.",
        );
      }
    } finally {
      setApplyBusy(false);
    }
  }, [
    selected,
    selectionIsCurrent,
    needsAcknowledgement,
    device,
    bookId,
    acknowledged,
    onChanged,
    close,
    enqueueSpine,
  ]);

  const restoreOriginal = useCallback(async () => {
    setApplyBusy(true);
    setNotice(null);
    try {
      await platform.resetCover(bookId);
      const detail = await platform.getBookDetail(bookId);
      onChanged(detail);
      enqueueSpine([bookId]);
      close();
    } catch (error) {
      setNotice(
        isApiError(error)
          ? error.message
          : "The original jacket could not be restored just now.",
      );
    } finally {
      setApplyBusy(false);
    }
  }, [bookId, onChanged, close, enqueueSpine]);

  const foundCount = lookup.kind === "found" ? lookup.options.length : 0;
  // Four jackets of one work share one edition line; repeating it under every
  // thumbnail reads as four copies of the same record. Show it only when it
  // actually tells the jackets apart.
  const detailIsShared =
    options.length > 1 &&
    Boolean(options[0].detail) &&
    options.every((option) => option.detail === options[0].detail);
  const originalIsCurrent = sameCover(original, current);
  const originalAction =
    original?.source === "generated" ? "Use generated plate" : "Use original";

  return (
    <>
      <button
        type="button"
        className="cover-sheet-scrim"
        aria-label="Close cover chooser"
        onClick={close}
      />
      <section
        ref={sheetRef}
        className="cover-sheet cover-sheet-v2"
        role="dialog"
        aria-modal="true"
        aria-labelledby="cover-sheet-title"
        data-testid="cover-chooser"
        onKeyDown={onKeyDown}
      >
        <div className="cover-sheet-head">
          <div>
            <p className="cover-sheet-kicker">The jacket</p>
            <h2 id="cover-sheet-title">Change cover</h2>
            <p className="cover-sheet-book">{bookTitle}</p>
          </div>
          <button
            ref={closeRef}
            type="button"
            className="cover-sheet-close"
            aria-label="Close cover chooser"
            data-testid="cover-close"
            onClick={close}
          >
            <span aria-hidden="true">×</span>
          </button>
        </div>

        <div className="cover-sheet-body">
          <div className="cover-hero">
            <div
              className={`cover-hero-art${selectionIsCurrent ? "" : " is-selected"}`}
              data-testid="cover-preview"
            >
              {selected?.previewDataUrl ? (
                <img
                  src={selected.previewDataUrl}
                  alt={
                    selectionIsCurrent
                      ? `The current jacket of ${bookTitle}`
                      : `Preview of the ${sourceLabel(selected)} jacket: ${selected.label}`
                  }
                />
              ) : (
                <span className="cover-hero-blank" aria-hidden="true">
                  No preview
                </span>
              )}
            </div>
            <div className="cover-hero-meta" data-testid="cover-selected">
              <span
                className={`cover-hero-state${selectionIsCurrent ? " is-current" : ""}`}
                data-testid="cover-current"
              >
                {selectionIsCurrent ? "Current jacket" : "Selected"}
              </span>
              <p className="cover-hero-name">
                {selectionIsCurrent && selected
                  ? sourceLabel(selected)
                  : selected?.label}
              </p>
              {!selectionIsCurrent && selected?.detail ? (
                <p className="cover-hero-detail">{selected.detail}</p>
              ) : null}
              {!selectionIsCurrent && current?.previewDataUrl ? (
                <span className="cover-hero-was">
                  <img src={current.previewDataUrl} alt="" aria-hidden="true" />
                  <span>Now</span>
                </span>
              ) : null}
              {warning ? (
                <p className="cover-hero-warning" role="alert">
                  {warning}
                </p>
              ) : null}
            </div>
          </div>

          <div className="cover-actions">
            <button
              type="button"
              className={`cover-action is-primary${
                foundCount > 0 ? " is-quiet" : ""
              }`}
              data-testid="cover-find"
              disabled={lookup.kind === "loading" || applyBusy}
              onClick={() => void findCovers()}
            >
              {lookup.kind === "loading"
                ? "Looking for jackets…"
                : foundCount > 0
                  ? "Find more jackets"
                  : "Find covers"}
            </button>
            <button
              type="button"
              className="cover-action"
              data-testid="cover-device"
              disabled={applyBusy}
              onClick={() => void chooseFromDevice()}
            >
              From device
            </button>
            <button
              type="button"
              className="cover-action"
              data-testid="cover-reset"
              aria-label={originalAction}
              disabled={applyBusy || originalIsCurrent}
              onClick={() => void restoreOriginal()}
            >
              {original?.source === "generated" ? "Generated plate" : "Original"}
            </button>
          </div>

          <section
            className="cover-results"
            aria-labelledby="cover-results-head"
            aria-busy={lookup.kind === "loading"}
          >
            <div className="cover-results-head">
              <h3 id="cover-results-head">
                {foundCount === 0 && device ? "From this device" : "From Open Library"}
              </h3>
              <span
                className="cover-results-count"
                data-testid="cover-count"
                aria-live="polite"
              >
                {lookup.kind === "found"
                  ? `${foundCount} found`
                  : lookup.kind === "loading"
                    ? "searching…"
                    : ""}
              </span>
            </div>

            {lookup.kind === "loading" ? (
              <div className="cover-results-loading" aria-hidden="true">
                {[0, 1, 2].map((index) => (
                  <span key={index} className="cover-skeleton" />
                ))}
              </div>
            ) : null}

            {lookup.kind === "empty" || lookup.kind === "error" ? (
              <div
                className="cover-sheet-state"
                data-testid="cover-state"
                role={lookup.kind === "error" ? "alert" : "status"}
              >
                <h4>
                  {lookup.kind === "error"
                    ? lookup.message
                    : emptyCopy(lookup.reason).title}
                </h4>
                {lookup.kind === "empty" ? (
                  <p>{emptyCopy(lookup.reason).body}</p>
                ) : null}
                <button
                  type="button"
                  className="cover-retry"
                  data-testid="cover-retry"
                  disabled={applyBusy}
                  onClick={() => void findCovers()}
                >
                  Try again
                </button>
              </div>
            ) : null}

            {options.length > 0 ? (
              <div className="cover-grid" data-testid="cover-candidates">
                {options.map((option) => (
                  <CoverTile
                    key={option.key}
                    option={option}
                    selected={selectedKey === option.key}
                    current={sameCover(option, current)}
                    meta={detailIsShared ? null : option.detail}
                    onPick={pick}
                  />
                ))}
              </div>
            ) : lookup.kind === "idle" ? (
              <p className="cover-results-hint">
                {choices && choices.online.length > 0
                  ? `${choices.online.length} jackets were listed for this book earlier. Find covers loads them.`
                  : "Open Library is asked only when you tap Find covers."}
              </p>
            ) : null}
          </section>

          {notice ? (
            <p className="cover-sheet-notice" role="status" data-testid="cover-notice">
              {notice}
            </p>
          ) : null}
        </div>

        {!selectionIsCurrent && selected ? (
          <div className="cover-sheet-footer">
            {warning ? (
              <label className="cover-sheet-ack">
                <input
                  type="checkbox"
                  checked={acknowledged}
                  data-testid="cover-ack"
                  onChange={(event) => setAcknowledged(event.target.checked)}
                />
                <span>Use this jacket anyway</span>
              </label>
            ) : null}
            <button
              type="button"
              className="primary-action"
              data-testid="cover-use"
              disabled={applyBusy || needsAcknowledgement}
              onClick={() => void useSelected()}
            >
              {applyBusy ? "Saving jacket…" : "Use this jacket"}
            </button>
            <button
              type="button"
              className="settings-back"
              data-testid="cover-cancel"
              disabled={applyBusy}
              onClick={keepCurrent}
            >
              Cancel
            </button>
          </div>
        ) : null}
      </section>
    </>
  );
}

function CoverTile({
  option,
  selected,
  current,
  meta,
  onPick,
}: {
  option: CoverOption;
  selected: boolean;
  current: boolean;
  meta: string | null;
  onPick: (option: CoverOption) => void;
}) {
  return (
    <button
      type="button"
      className={`cover-tile${selected ? " is-selected" : ""}${
        current ? " is-current" : ""
      }`}
      aria-pressed={selected}
      aria-label={optionAria(option, current)}
      data-testid={`cover-option-${option.key.replace(/[^a-z0-9]+/gi, "-")}`}
      onClick={() => onPick(option)}
    >
      <span className="cover-tile-art">
        {option.previewDataUrl ? (
          <img src={option.previewDataUrl} alt="" loading="lazy" />
        ) : (
          <span className="cover-tile-blank" aria-hidden="true">
            ?
          </span>
        )}
        {current ? <span className="cover-tile-badge">Current</span> : null}
        {selected && !current ? (
          <span className="cover-tile-tick" aria-hidden="true">
            ✓
          </span>
        ) : null}
      </span>
      <span className="cover-tile-name">{option.label}</span>
      <span className="cover-tile-source">
        {sourceLabel(option)}
        {meta ? ` · ${meta}` : ""}
      </span>
      {option.warning ? (
        <span className="cover-tile-flag">Soft on a large screen</span>
      ) : null}
    </button>
  );
}
