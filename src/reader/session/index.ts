/**
 * One reading session, shared by both Readers.
 *
 * The session owns the reading-position protocol: when a place is written, how
 * a pending place is flushed, which place a bookmark points at, and where the
 * Finished threshold sits. The two formats differ only in the locator document
 * they save, so EPUB and PDF are adapters behind this interface; their locator
 * shapes never reach the session itself.
 */
import type { Bookmark } from "../../platform";

/** The only thing a session needs to know about a saved place. */
export interface ReadingPosition {
  /** 0..1 through the book, as the engine records it. */
  progress?: number;
}

/**
 * How one book format reads, writes and compares a saved locator.
 *
 * `serialise` is the on-disk contract: its key order is the format existing
 * libraries already contain, so changing it changes saved user data.
 */
export interface LocatorAdapter<P extends ReadingPosition> {
  /** A stored locator from this format, or null when it belongs to another. */
  parse(raw: string | null | undefined): P | null;
  serialise(position: P): string;
  /** Whether two places are the same bookmarkable point. */
  samePlace(a: P, b: P): boolean;
  /** Whether this place can carry a bookmark at all. */
  canMark(position: P): boolean;
}

/** The durable reading commands the session needs from the platform seam. */
export interface ReadingSessionStore {
  readingState(bookId: number): Promise<{ locator: string | null }>;
  recordOpen(bookId: number): Promise<void>;
  recordProgress(
    bookId: number,
    progress: number,
    locator: string | null,
  ): Promise<unknown>;
  listBookmarks(bookId: number): Promise<Bookmark[]>;
  addBookmark(bookId: number, locator: string): Promise<Bookmark>;
  deleteBookmark(bookId: number, bookmarkId: number): Promise<void>;
}

/** The timer seam; tests pass a fake clock and drive it by hand. */
export interface SessionClock {
  after(callback: () => void, delay: number): number;
  cancel(handle: number): void;
}

/**
 * The one debounce period for both Readers. Writes that land inside it
 * collapse into one; the previous EPUB timer was 650 ms and the PDF one 450 ms,
 * and no Reader may now write more often than this.
 */
export const PERSIST_DELAY_MS = 650;

/**
 * Core and the mock mark a book Finished at this progress
 * (`core/src/service/reading.rs`); the session is the only reader-side copy.
 */
export const FINISHED_PROGRESS = 0.98;

/** Whether a progress value is at or past the Finished threshold. */
export function isFinishedProgress(progress: number | undefined): boolean {
  return (progress ?? 0) >= FINISHED_PROGRESS;
}

const browserClock: SessionClock = {
  after: (callback, delay) => window.setTimeout(callback, delay),
  cancel: (handle) => window.clearTimeout(handle),
};

/** The reading-session interface both Readers consume. */
export interface ReadingSession<P extends ReadingPosition> {
  /** Read the saved place, then mark the book open. */
  open(): Promise<P | null>;
  /** Record the place the Reader is showing; the write is coalesced. */
  goTo(position: P): void;
  /** The place the Reader was last showing. */
  current(): P | null;
  /** Write the current place now and drop any pending write. */
  persist(): void;
  /** Load the bookmarks, newest first as the library ordered them. */
  marks(): Promise<Bookmark[]>;
  /** The bookmark at a place, if there is one. */
  markAt(position: P): Bookmark | null;
  /** Add or remove the bookmark at a place; returns the new list. */
  toggleMark(position: P): Promise<Bookmark[]>;
  /** Whether a place (default: the current one) counts as Finished. */
  finished(position?: P | null): boolean;
  /** Flush the pending write and stop the timer. */
  close(): void;
}

/**
 * Build the one session both Readers use, with a format adapter behind it.
 *
 * Dependencies are arguments, so the session is testable without React, the
 * platform singleton or real timers.
 */
export function createReadingSession<P extends ReadingPosition>(
  bookId: number,
  adapter: LocatorAdapter<P>,
  options: {
    store: ReadingSessionStore;
    clock?: SessionClock;
    delay?: number;
  },
): ReadingSession<P> {
  const { store, clock = browserClock, delay = PERSIST_DELAY_MS } = options;
  let latest: P | null = null;
  let timer: number | null = null;
  let bookmarks: Bookmark[] = [];

  const cancel = () => {
    if (timer === null) return;
    clock.cancel(timer);
    timer = null;
  };

  const write = (position: P) => {
    void store
      .recordProgress(
        bookId,
        position.progress ?? 0,
        adapter.serialise(position),
      )
      .catch(() => {});
  };

  const loadMarks = async (): Promise<Bookmark[]> => {
    try {
      bookmarks = await store.listBookmarks(bookId);
    } catch {
      bookmarks = [];
    }
    return bookmarks;
  };

  const markAt = (position: P): Bookmark | null => {
    for (const bookmark of bookmarks) {
      const saved = adapter.parse(bookmark.locator);
      if (saved && adapter.samePlace(saved, position)) return bookmark;
    }
    return null;
  };

  return {
    async open() {
      const state = await store.readingState(bookId);
      const saved = adapter.parse(state.locator);
      await store.recordOpen(bookId);
      return saved;
    },

    goTo(position) {
      latest = position;
      cancel();
      // The end of the book is resolved now, not after the debounce, so a
      // Reader closed on its last page still records Finished.
      if (isFinishedProgress(position.progress)) {
        write(position);
        return;
      }
      timer = clock.after(() => {
        timer = null;
        write(position);
      }, delay);
    },

    current() {
      return latest;
    },

    persist() {
      cancel();
      if (latest) write(latest);
    },

    marks() {
      return loadMarks();
    },

    markAt,

    async toggleMark(position) {
      if (!adapter.canMark(position)) return bookmarks;
      const existing = markAt(position);
      if (existing) await store.deleteBookmark(bookId, existing.id);
      else await store.addBookmark(bookId, adapter.serialise(position));
      return loadMarks();
    },

    finished(position = latest) {
      return isFinishedProgress(position?.progress);
    },

    close() {
      cancel();
      if (latest) write(latest);
    },
  };
}
