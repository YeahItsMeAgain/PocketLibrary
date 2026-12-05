/**
 * Find text in the open book.
 *
 * foliate already walks every section and hands back a CFI per match, so this is
 * the UI and the lifecycle around that, not a second search engine. A search
 * runs section by section and reports as it goes — a fifteen-hour book must not
 * look frozen while the last section is walked — and it highlights every hit
 * with the reader's own outline so a match is visible when its page arrives.
 *
 * Closing the panel clears the outlines; a search is a temporary lens on the
 * text, not an annotation, so nothing is written to the library.
 */
import { useCallback, useEffect, useRef, useState } from "react";

import type { FoliateExcerpt, FoliateView } from "./foliate";

export interface SearchHit {
  cfi: string;
  /** The line as the reader would see it, with the match in its context. */
  excerpt: string;
  /** The section it was found in, for a human "where" beside the excerpt. */
  label: string;
}

export interface SearchState {
  /**
   * Exactly what the reader typed, spaces and all.
   *
   * Kept separate from the text that is actually searched: `query.trim()` is the
   * term handed to foliate, but the field must hold the raw value or a trailing
   * space is deleted as it is typed and a second word can never be entered.
   */
  query: string;
  /** The trimmed term the current results belong to. Empty means no search. */
  term: string;
  results: SearchHit[];
  /** 0..1 while walking the book; 1 when a section's sweep is done. */
  progress: number;
  running: boolean;
  /** The index of the result the reader is standing on, or -1. */
  active: number;
}

/** foliate's excerpt object as one plain line, match included. */
function excerptLine(excerpt: FoliateExcerpt | undefined): string {
  if (!excerpt) return "";
  return `${excerpt.pre}${excerpt.match}${excerpt.post}`.replace(/\s+/g, " ").trim();
}

const EMPTY: SearchState = {
  query: "",
  term: "",
  results: [],
  progress: 0,
  running: false,
  active: -1,
};

/** How many hits to keep: a one-letter query can match thousands of times. */
const MAX_HITS = 200;

/**
 * Search the open book, keeping the hits and the reader's place in them.
 *
 * `view` is read through a ref so a search that is still walking does not hold a
 * stale foliate instance after a reflow replaces it.
 */
export function useBookSearch(view: () => FoliateView | null) {
  const [state, setState] = useState<SearchState>(EMPTY);
  const runId = useRef(0);
  const viewRef = useRef(view);
  viewRef.current = view;

  const clear = useCallback(() => {
    runId.current += 1;
    const live = viewRef.current();
    try {
      live?.clearSearch();
    } catch {
      // A replaced view has nothing to clear.
    }
    setState(EMPTY);
  }, []);

  // A search is temporary: clearing the outlines when the panel closes keeps
  // the page clean. The caller owns the open/closed state, so this only clears
  // on unmount here; closing is handled by `clear` from the panel.
  useEffect(() => {
    return () => {
      const live = viewRef.current();
      try {
        live?.clearSearch();
      } catch {
        // best effort
      }
    };
  }, []);

  const search = useCallback(async (query: string) => {
    const trimmed = query.trim();
    if (!trimmed) {
      // Whitespace is not a search, but it is still what the reader typed:
      // drop the results and the outlines, keep the field's text so deleting
      // back to a space does not make the field empty itself.
      runId.current += 1;
      try {
        viewRef.current()?.clearSearch();
      } catch {
        // A replaced view has nothing to clear.
      }
      setState({ ...EMPTY, query });
      return;
    }
    const live = viewRef.current();
    if (!live) return;
    const id = (runId.current += 1);
    // Display the raw input; search the trimmed term.
    setState({ ...EMPTY, query, term: trimmed, running: true });
    const hits: SearchHit[] = [];
    let active = -1;
    try {
      for await (const result of live.search({ query: trimmed })) {
        if (id !== runId.current) return; // superseded by a newer query
        if (typeof result === "string") continue;
        if (Array.isArray(result.subitems)) {
          const label = result.label ?? "";
          for (const item of result.subitems) {
            if (!item.cfi) continue;
            hits.push({
              cfi: item.cfi,
              excerpt: excerptLine(item.excerpt),
              label,
            });
          }
        } else if (result.cfi) {
          hits.push({
            cfi: result.cfi,
            excerpt: excerptLine(result.excerpt),
            label: "",
          });
        }
        setState({
          query,
          term: trimmed,
          results: hits.slice(0, MAX_HITS),
          progress: typeof result.progress === "number" ? result.progress : 0,
          running: true,
          active,
        });
      }
      if (id !== runId.current) return;
      setState({
        query,
        term: trimmed,
        results: hits.slice(0, MAX_HITS),
        progress: 1,
        running: false,
        active,
      });
    } catch {
      if (id !== runId.current) return;
      setState({
        query,
        term: trimmed,
        results: hits.slice(0, MAX_HITS),
        progress: 1,
        running: false,
        active,
      });
    }
  }, [clear]);

  /** Move the page to a hit and remember it as the active result. */
  const jump = useCallback(async (index: number) => {
    const live = viewRef.current();
    const hit = state.results[index];
    if (!live || !hit) return;
    setState((current) => ({ ...current, active: index }));
    try {
      await live.goTo(hit.cfi);
    } catch {
      // A structural CFI can miss after a reflow; the page stays put.
    }
  }, [state.results]);

  /** Step to the next or previous hit, wrapping, for the on-page arrows. */
  const step = useCallback(
    async (delta: number) => {
      const total = state.results.length;
      if (total === 0) return;
      const base = state.active < 0 ? (delta > 0 ? -1 : 0) : state.active;
      const next = ((base + delta) % total + total) % total;
      const live = viewRef.current();
      const hit = state.results[next];
      if (!live || !hit) return;
      setState((current) => ({ ...current, active: next }));
      try {
        await live.goTo(hit.cfi);
      } catch {
        // A structural CFI can miss after a reflow; the page stays put.
      }
    },
    [state.results, state.active],
  );

  return { state, search, clear, jump, step };
}
