/**
 * The PDF adapter: a one-based page number with the same progress and quote.
 *
 * The saved JSON is the format every PDF bookmark and reading position already
 * contains: `{"v":1,"page":…,"progress":…,"quote":…}`. Do not reorder it;
 * this is saved user data.
 */
import type { LocatorAdapter, ReadingPosition } from "./index.ts";

export interface PdfLocator extends ReadingPosition {
  v: 1;
  page: number;
  quote?: string;
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

/** The place a Reader shows on a page of a book of `total` pages. */
export function pdfPosition(page: number, total: number): PdfLocator {
  const progress = total > 0 ? clamp(page / total, 0, 1) : 0;
  return { v: 1, page, progress, quote: `Page ${page}` };
}

export const pdfLocator: LocatorAdapter<PdfLocator> = {
  parse(raw) {
    if (!raw) return null;
    try {
      const value = JSON.parse(raw) as Partial<PdfLocator>;
      if (value && value.v === 1 && typeof value.page === "number") {
        const page = Math.floor(value.page);
        if (page >= 1) {
          return {
            v: 1,
            page,
            progress:
              typeof value.progress === "number" ? value.progress : undefined,
            quote: typeof value.quote === "string" ? value.quote : undefined,
          };
        }
      }
    } catch {
      // A locator from another engine is ignored; the PDF opens at page one.
    }
    return null;
  },

  serialise(position) {
    return JSON.stringify({
      v: 1,
      page: position.page,
      progress: position.progress,
      quote: position.quote,
    });
  },

  samePlace(a, b) {
    return a.page === b.page;
  },

  canMark(position) {
    return position.page >= 1;
  },
};
