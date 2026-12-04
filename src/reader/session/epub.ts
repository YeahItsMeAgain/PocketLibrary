/**
 * The EPUB adapter: a CFI with a quote for repairing a stale CFI.
 *
 * The saved JSON is the format every EPUB bookmark and reading position
 * already contains: `{"v":1,"cfi":…,"quote":…,"progress":…}` (undefined keys
 * dropped by JSON.stringify). Do not reorder it; this is saved user data.
 */
import type { LocatorAdapter, ReadingPosition } from "./index.ts";

export interface EpubLocator extends ReadingPosition {
  v: 1;
  cfi?: string;
  quote?: string;
}

export const epubLocator: LocatorAdapter<EpubLocator> = {
  parse(raw) {
    if (!raw) return null;
    try {
      const value = JSON.parse(raw) as Partial<EpubLocator>;
      if (value && value.v === 1) {
        return {
          v: 1,
          cfi: typeof value.cfi === "string" ? value.cfi : undefined,
          quote: typeof value.quote === "string" ? value.quote : undefined,
          progress:
            typeof value.progress === "number" ? value.progress : undefined,
        };
      }
    } catch {
      // A stale or non-reader locator is ignored; the book opens at its start.
    }
    return null;
  },

  serialise(position) {
    return JSON.stringify({
      v: 1,
      cfi: position.cfi,
      quote: position.quote,
      progress: position.progress,
    });
  },

  samePlace(a, b) {
    // foliate reports a *range* (two offsets) for the visible page. Two visits
    // to the same place can end on different characters, so compare the range's
    // start: `epubcfi(parent,start,end)` shares the parent and start.
    const start = (cfi?: string) => {
      if (!cfi) return cfi;
      const comma = cfi.indexOf(",");
      return comma < 0 ? cfi : cfi.slice(0, comma);
    };
    return start(a.cfi) === start(b.cfi);
  },

  canMark(position) {
    return Boolean(position.cfi);
  },
};
