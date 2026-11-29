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
  reload(bookId: number): Promise<AlignmentArtifact | null>;
  stop(): void;
  resume(): void;
}

const fallback: AlignActivityValue = {
  status: null,
  artifacts: {},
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
      if (
        before?.queue.currentBookId != null &&
        next.queue.completed > before.queue.completed
      ) {
        void reload(before.queue.currentBookId);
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
    () => ({ status, artifacts, reload, stop, resume }),
    [status, artifacts, reload, stop, resume],
  );

  return (
    <AlignActivityContext.Provider value={value}>
      {children}
    </AlignActivityContext.Provider>
  );
}
