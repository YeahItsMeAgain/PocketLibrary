/**
 * The browser mock's alignment worker and cache.
 *
 * Tests supply an artifact and a queue snapshot; nothing downloads or runs
 * inference in the browser. The seam matches the shell's commands so the reader
 * and Flip exercise the same states a device would produce.
 */
import { ALIGN_BUNDLE_ID } from "../../alignSpec";
import type {
  AlignModelStatus,
  AlignProgress,
  AlignProgressListener,
  AlignQueueListener,
  AlignQueueState,
  AlignStatus,
  AlignmentArtifact,
  Platform,
} from "../types";

/** A test can report a worker failure the way the shell does. */
export function installAlignHook(mock: MockAlign) {
  if (typeof window === "undefined") return;
  (
    window as unknown as {
      __POCKETLIBRARY_ALIGN__?: {
        fail: (message: string) => void;
        grow: (bookId: number, artifact: AlignmentArtifact) => void;
        growQuiet: (bookId: number, artifact: AlignmentArtifact) => void;
      };
    }
  ).__POCKETLIBRARY_ALIGN__ = {
    fail: (message) => mock.fail(message),
    grow: (bookId, artifact) => mock.complete(bookId, artifact),
    growQuiet: (bookId, artifact) => mock.completeQuiet(bookId, artifact),
  };
}

export interface MockAlignConfig {
  /** Cached maps keyed by book id. */
  artifacts?: Record<number, AlignmentArtifact>;
  /** Override the worker's initial snapshot. */
  queue?: Partial<AlignQueueState>;
  /** Override the bundle status. */
  model?: Partial<AlignModelStatus>;
  /** Emit one progress event immediately after a listener subscribes. */
  progress?: AlignProgress | null;
}

export interface MockAlign {
  status(): AlignStatus;
  artifact(bookId: number): AlignmentArtifact | null;
  book(bookId: number): void;
  pause(paused: boolean): void;
  stop(): void;
  /** Report the failure the shell would record after its item broke. */
  fail(message: string): void;
  /** Replace one Book's map and report the completion the shell would. */
  complete(bookId: number, artifact: AlignmentArtifact): void;
  /**
   * The same completion when the WebView missed the "current Book" tick: the
   * artifact and the counter move, but no snapshot names the Book.
   */
  completeQuiet(bookId: number, artifact: AlignmentArtifact): void;
  invalidate(bookId: number): void;
  subscribeQueue(handler: AlignQueueListener): () => void;
  subscribeProgress(handler: AlignProgressListener): () => void;
}

function emptyQueue(overrides: Partial<AlignQueueState> = {}): AlignQueueState {
  return {
    running: false,
    paused: false,
    stopped: false,
    pending: 0,
    priority: 0,
    completed: 0,
    failed: 0,
    owed: [],
    currentBookId: null,
    currentChapter: null,
    stage: null,
    window: null,
    error: null,
    ...overrides,
  };
}

export function createMockAlign(config: MockAlignConfig): MockAlign {
  const artifacts = new Map<number, AlignmentArtifact>(
    Object.entries(config.artifacts ?? {}).map(([id, artifact]) => [
      Number(id),
      { ...artifact },
    ]),
  );
  const listeners = new Set<AlignQueueListener>();
  const progressListeners = new Set<AlignProgressListener>();
  let queue = emptyQueue(config.queue);
  const model: AlignModelStatus = {
    state: "ready",
    receivedBytes: 95_213_443,
    totalBytes: 95_213_443,
    error: null,
    ...config.model,
  };

  const status = (): AlignStatus => ({
    queue: { ...queue },
    model: { ...model },
  });

  const emit = () => {
    const next = status();
    for (const listener of [...listeners]) listener(next);
  };

  return {
    status,
    artifact: (bookId) => {
      const artifact = artifacts.get(bookId);
      return artifact ? { ...artifact } : null;
    },
    book: (bookId) => {
      queue = emptyQueue({
        ...queue,
        stopped: false,
        pending: Math.max(1, queue.pending),
        currentBookId: bookId,
        stage: "preparing",
      });
      emit();
    },
    pause: (paused) => {
      queue = { ...queue, paused };
      emit();
    },
    stop: () => {
      queue = { ...queue, stopped: true, paused: false, pending: 0 };
      emit();
    },
    fail: (message) => {
      queue = emptyQueue({
        ...queue,
        currentBookId: null,
        stage: null,
        running: false,
        failed: queue.failed + 1,
        error: message,
      });
      emit();
    },
    complete: (bookId, artifact) => {
      artifacts.set(bookId, { ...artifact });
      // The shell reports the Book as current on one tick and its completed
      // count on the next; the provider reloads on that second transition.
      queue = {
        ...queue,
        running: true,
        currentBookId: bookId,
        stage: "matching",
      };
      emit();
      queue = {
        ...queue,
        running: false,
        currentBookId: null,
        stage: null,
        completed: queue.completed + 1,
      };
      emit();
    },
    completeQuiet: (bookId, artifact) => {
      artifacts.set(bookId, { ...artifact });
      // Only the completion tick, with no snapshot naming the Book: the
      // suspended-WebView case the provider must survive.
      queue = {
        ...queue,
        running: false,
        currentBookId: null,
        stage: null,
        completed: queue.completed + 1,
      };
      emit();
    },
    invalidate: (bookId) => {
      artifacts.delete(bookId);
      if (queue.currentBookId === bookId) {
        queue = { ...queue, currentBookId: null, stage: null };
      }
      emit();
    },
    subscribeQueue: (handler) => {
      listeners.add(handler);
      handler(status());
      return () => {
        listeners.delete(handler);
      };
    },
    subscribeProgress: (handler) => {
      progressListeners.add(handler);
      if (config.progress) handler(config.progress);
      return () => {
        progressListeners.delete(handler);
      };
    },
  };
}

/** The alignment command group, spread into the one mock adapter. */
export function mockAlignCommands(
  align: MockAlign,
): Pick<
  Platform,
  | "alignStatus"
  | "alignPause"
  | "alignStop"
  | "alignBook"
  | "alignArtifact"
  | "onAlignQueue"
  | "onAlignProgress"
> {
  return {
    alignStatus: async () => align.status(),
    alignPause: async (paused) => {
      align.pause(paused);
    },
    alignStop: async () => {
      align.stop();
    },
    alignBook: async (bookId) => {
      align.book(bookId);
    },
    alignArtifact: async (bookId) => align.artifact(bookId),
    onAlignQueue: async (handler) => align.subscribeQueue(handler),
    onAlignProgress: async (handler) => align.subscribeProgress(handler),
  };
}

/** A fixture artifact with the same bundle id the shell writes. */
export function mockAlignmentArtifact(
  bookId: number,
  overrides: Partial<AlignmentArtifact> = {},
): AlignmentArtifact {
  return {
    schema: 1,
    bookId,
    textHash: `mock-text-${bookId}`,
    narrationId: `mock-narration-${bookId}`,
    bundleId: ALIGN_BUNDLE_ID,
    complete: true,
    bookConfidence: 0.9,
    pairingConfidence: null,
    pairing: null,
    chapters: [],
    updatedAt: 1_700_000_000,
    ...overrides,
  };
}
