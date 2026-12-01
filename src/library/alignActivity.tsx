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

  const reload = useCallback(
    async (bookId: number): Promise<AlignmentArtifact | null> => {
      try {
        const artifact = await platform.alignArtifact(bookId);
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
      if (before?.queue.currentBookId != null) {
        const bookId = before.queue.currentBookId;
        if (next.queue.completed > before.queue.completed) {
          void reload(bookId);
          // A completed pass is a fresh truth: this Book is not failed.
          setErrors((current) => {
            if (!(bookId in current)) return current;
            const cleared = { ...current };
            delete cleared[bookId];
            return cleared;
          });
        }
        const failure = next.queue.error;
        if (failure && failure !== before.queue.error) {
          setErrors((current) => ({ ...current, [bookId]: failure }));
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
