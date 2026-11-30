import type { BookDetail } from "../../platform";
import { Section } from "./Section";

const SOURCE_COPY: Record<string, string> = {
  embedded: "The cover embedded in this book.",
  rendered: "The cover rendered from this PDF.",
  generated: "The generated cover used when a book has no image.",
  open_library: "A cover chosen from Open Library.",
  internet_archive: "A cover chosen from a linked Internet Archive scan.",
  device: "A cover chosen from this device.",
  audiobookbay: "The cover AudiobookBay printed for this audiobook.",
};

interface CoverSectionProps {
  title: string;
  detail: BookDetail;
  onOpenCover: () => void;
}

export function CoverSection({
  title,
  detail,
  onOpenCover,
}: CoverSectionProps) {
  const source = detail.enrichment.coverSource ?? "generated";
  return (
    <Section id="cover" title={title}>
      <div className="edit-cover-row">
        <button
          type="button"
          className="edit-cover-art"
          data-testid="edit-cover-art"
          aria-haspopup="dialog"
          aria-label={`Change the cover of ${detail.title}`}
          onClick={() => void onOpenCover()}
        >
          {detail.coverDataUrl ? (
            <img src={detail.coverDataUrl} alt="" />
          ) : (
            <div className="cover" aria-hidden="true">
              <span className="cov-frame" />
              <span className="cov-title">{detail.title}</span>
              <span className="cov-orn">❦</span>
              <span className="cov-author">
                {detail.authors.join(" · ") || "Unknown"}
              </span>
              <span className="cov-imprint">Pocket Library</span>
            </div>
          )}
          <span className="edit-cover-art-label" aria-hidden="true">
            Change
          </span>
        </button>
        <div className="edit-cover-copy">
          <p className="edit-cover-source" data-testid="edit-cover-source">
            {SOURCE_COPY[source] ?? "The cover shown on the shelf."}
          </p>
          <p>
            {detail.enrichment.coverManual
              ? "Your chosen cover is protected from refreshes."
              : "Find a cover online, choose an image from this device, or go back to the original."}
          </p>
          <button
            type="button"
            className="secondary-action"
            data-testid="edit-change-cover"
            aria-haspopup="dialog"
            onClick={() => void onOpenCover()}
          >
            Change cover…
          </button>
        </div>
      </div>
    </Section>
  );
}
