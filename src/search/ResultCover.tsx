import { useEffect, useState, type Ref } from "react";

import type { LibgenResult } from "../platform";
import {
  peekCover,
  useResultCover,
  type CoverState,
} from "./useResultCover";

/**
 * The row thumbnail.
 *
 * Decorative by design: the title is right next to it, so the image must not
 * add a second announcement. It is rendered inside the row button and never
 * becomes a separate tap target.
 */
export function ResultThumbnail({
  result,
  enabled,
  innerRef,
}: {
  result: LibgenResult;
  enabled: boolean;
  innerRef: Ref<HTMLSpanElement>;
}) {
  const { cover } = useResultCover(result, "thumb", enabled);
  return (
    <span
      ref={innerRef}
      className="search-result-cover"
      data-testid="search-result-cover"
      data-state={cover.state}
      aria-hidden="true"
    >
      <CoverArt cover={cover} />
    </span>
  );
}

/**
 * The one jacket in the detail sheet. It opens instantly: the cached row
 * thumbnail stands in while the full image arrives, and neither ever shows a
 * broken-image icon.
 */
export function ResultCoverPreview({ result }: { result: LibgenResult }) {
  const { cover, retry } = useResultCover(result, "full");
  // The full jacket is slow (p50 ~4.7 s, p95 ~34 s); ask for the row thumbnail
  // in parallel so the sheet can show it while the full image lands.
  const thumbCover = useResultCover(result, "thumb", cover.state === "loading");
  const thumb =
    thumbCover.cover.state === "found"
      ? thumbCover.cover
      : peekCover(result.md5, "thumb");
  const display: CoverState =
    cover.state === "found"
      ? cover
      : thumb?.state === "found"
        ? thumb
        : cover;
  const [broken, setBroken] = useState(false);
  const identity = display.state === "found" ? display.dataUrl : display.state;
  useEffect(() => {
    setBroken(false);
  }, [identity]);
  const shown: CoverState = broken
    ? { state: "unavailable", message: "The jacket image could not be read." }
    : display;
  const alt = `Cover of ${result.title}${
    result.authors.length > 0 ? ` by ${result.authors.join("; ")}` : ""
  }`;

  return (
    <figure
      className="search-detail-jacket"
      data-testid="result-cover-preview"
      data-state={shown.state}
      aria-busy={shown.state === "loading"}
    >
      <div className="search-detail-jacket-frame">
        <CoverArt cover={shown} alt={alt} onFail={() => setBroken(true)} />
      </div>
      <figcaption className="search-detail-jacket-caption">
        {shown.state === "found"
          ? `Jacket from ${shown.source}`
          : shown.state === "loading"
            ? "Looking for a jacket…"
            : shown.state === "none"
              ? "No jacket for this edition"
              : "Jacket unavailable"}
      </figcaption>
      {shown.state === "unavailable" ? (
        <button
          type="button"
          className="secondary-action search-cover-retry"
          data-testid="result-cover-retry"
          onClick={() => {
            setBroken(false);
            retry();
          }}
        >
          Try the cover again
        </button>
      ) : null}
    </figure>
  );
}

function CoverArt({
  cover,
  alt = "",
  onFail,
}: {
  cover: CoverState;
  alt?: string;
  onFail?: () => void;
}) {
  const dataUrl = cover.state === "found" ? cover.dataUrl : null;
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [dataUrl]);

  if (cover.state === "found" && !failed) {
    return (
      <img
        src={cover.dataUrl}
        alt={alt}
        width={cover.width}
        height={cover.height}
        draggable={false}
        onError={() => {
          setFailed(true);
          onFail?.();
        }}
      />
    );
  }
  if (cover.state === "loading") {
    return (
      <span
        className="cover-skeleton"
        role="status"
        aria-label="Loading cover"
      />
    );
  }
  if (cover.state === "unavailable" || failed) {
    return (
      <span className="cover-plate is-unavailable">
        <span className="cover-plate-mark" aria-hidden="true">
          !
        </span>
      </span>
    );
  }
  return (
    <span className="cover-plate">
      <span className="cover-plate-mark" aria-hidden="true">
        ❧
      </span>
    </span>
  );
}
