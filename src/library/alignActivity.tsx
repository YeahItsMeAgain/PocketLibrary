/**
 * One subscription to the alignment worker for the chip, the Flip and the
 * reader. The shell owns queue order and the artifact cache; this context only
 * mirrors the last snapshot and fetches a Book's map when it changes.
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  platform,
  type AlignStatus,
  type AlignmentArtifact,
} from "../platform";

export interface AlignActivityValue {
  status: AlignStatus | null;
  /** Present once a Book's artifact has been read; `null` means none. */
  artifacts: Record<number, AlignmentArtifact | null>;
  /**
   * The last failure the worker reported while this Book was the one it was
   * aligning. The shell keeps a single error string with no Book attached, so
   * it is pinned here, where the transition is still known.
   */
  errors: Record<number, string>;
  reload(bookId: number): Promise<AlignmentArtifact | null>;
  stop(): void;
  resume(): void;
}

const fallback: AlignActivityValue = {
  status: null,
  artifacts: {},
  errors: {},
  reload: async () => null,
  stop: () => {
    void platform.alignStop().catch(() => {});
  },
  resume: () => {
    void platform.alignPause(false).catch(() => {});
  },
};

const AlignActivityContext = createContext<AlignActivityValue>(fallback);

export function useAlignActivity(): AlignActivityValue {
  return useContext(AlignActivityContext);
}

export function AlignActivityProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AlignStatus | null>(null);
  const [artifacts, setArtifacts] = useState<
    Record<number, AlignmentArtifact | null>
  >({});
  const [errors, setErrors] = useState<Record<number, string>>({});
  const previous = useRef<AlignStatus | null>(null);
  const artifactsRef = useRef(artifacts);
  artifactsRef.current = artifacts;
  // The newest read for each Book. Reloads can overlap (a completion, a
  // visibility refresh and the reader's slow poll), and an older read that
  // resolves last must not put the map back before the window that just
  // finished — that is what made Follow jump forward and then back.
  const readSeq = useRef(new Map<number, number>());

  const reload = useCallback(
    async (bookId: number): Promise<AlignmentArtifact | null> => {
      const seq = (readSeq.current.get(bookId) ?? 0) + 1;
      readSeq.current.set(bookId, seq);
      try {
        const artifact = await platform.alignArtifact(bookId);
        if (readSeq.current.get(bookId) !== seq) {
          return artifactsRef.current[bookId] ?? null;
        }
        setArtifacts((current) => ({ ...current, [bookId]: artifact }));
        return artifact;
      } catch {
        // Leave the last known map in place; the next queue event retries.
        return artifactsRef.current[bookId] ?? null;
      }
    },
    [],
  );

  const handleStatus = useCallback(
    (next: AlignStatus) => {
      const before = previous.current;
      previous.current = next;
      setStatus(next);
      // A completion is the one event that makes a map newer. Reload every map
      // this session has ever shown, not only the Book the previous snapshot
      // called current: a WebView that was suspended for the "current" tick
      // still has to see the window that finished while it was away.
      const completed = next.queue.completed > (before?.queue.completed ?? 0);
      if (completed) {
        const books = new Set<number>(
          Object.keys(artifactsRef.current).map((key) => Number(key)),
        );
        const current = before?.queue.currentBookId ?? next.queue.currentBookId;
        if (current !== null && current !== undefined) books.add(current);
        for (const bookId of books) void reload(bookId);
        if (current !== null && current !== undefined) {
          // A completed pass is a fresh truth: this Book is not failed.
          setErrors((existing) => {
            if (!(current in existing)) return existing;
            const cleared = { ...existing };
            delete cleared[current];
            return cleared;
          });
        }
      }
      if (before?.queue.currentBookId != null) {
        const bookId = before.queue.currentBookId;
        const failure = next.queue.error;
        if (failure && failure !== before.queue.error) {
          setErrors((existing) => ({ ...existing, [bookId]: failure }));
        }
      }
    },
    [reload],
  );

  useEffect(() => {
    let alive = true;
    let off: (() => void) | null = null;
    void platform
      .onAlignQueue((next) => {
        if (alive) handleStatus(next);
      })
      .then((unsubscribe) => {
        off = unsubscribe;
        if (!alive) unsubscribe();
      });
    void platform
      .alignStatus()
      .then((next) => {
        if (alive) handleStatus(next);
      })
      .catch(() => {});
    return () => {
      alive = false;
      off?.();
    };
  }, [handleStatus]);

  // A phone WebView is suspended with the screen off, while alignment keeps
  // running in the foreground service. No queue event may have survived that:
  // ask once for the truth on the way back and refresh every map this page
  // shows, so a finished window is not invisible until the app is restarted.
  useEffect(() => {
    const refresh = () => {
      if (document.visibilityState !== "visible") return;
      void platform
        .alignStatus()
        .then((next) => {
          handleStatus(next);
          for (const key of Object.keys(artifactsRef.current)) {
            void reload(Number(key));
          }
        })
        .catch(() => {});
    };
    document.addEventListener("visibilitychange", refresh);
    window.addEventListener("focus", refresh);
    return () => {
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, [handleStatus, reload]);

  const stop = useCallback(() => {
    void platform
      .alignStop()
      .then(() => platform.alignStatus())
      .then(handleStatus)
      .catch(() => {});
  }, [handleStatus]);

  const resume = useCallback(() => {
    void platform
      .alignPause(false)
      .then(() => platform.alignStatus())
      .then(handleStatus)
      .catch(() => {});
  }, [handleStatus]);

  const value = useMemo<AlignActivityValue>(
    () => ({ status, artifacts, errors, reload, stop, resume }),
    [status, artifacts, errors, reload, stop, resume],
  );

  return (
    <AlignActivityContext.Provider value={value}>
      {children}
    </AlignActivityContext.Provider>
  );
}
