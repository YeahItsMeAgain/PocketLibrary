/**
 * The Books whose player the listener has put away.
 *
 * The bar is a reminder as much as a transport, so putting it away has to mean
 * something after the app is closed: a decision made once should not be undone
 * by a relaunch. The set is small, per Book, and cleared the moment the Book is
 * played again or asked for from the listening room, because that is a fresh
 * request for the transport.
 *
 * Storage is read through these helpers only, so a corrupt or foreign value
 * costs the decisions at worst and never the room. The pure half is exported
 * for the Node tests, which have no `window`.
 */

/** Which Books the bar stays away from, newest last. */
const STORAGE_KEY = "pocketlibrary.playerDismissed";

/** Book ids kept, newest last. A life of reading fits in this many. */
export const DISMISSED_LIMIT = 200;

/** Parse a stored value into ids, dropping anything that is not one. */
export function parseDismissed(raw: string | null): number[] {
  if (!raw) return [];
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(value)) return [];
  const ids: number[] = [];
  for (const entry of value) {
    if (typeof entry !== "number" || !Number.isInteger(entry) || entry <= 0) {
      continue;
    }
    if (!ids.includes(entry)) ids.push(entry);
  }
  return ids.slice(-DISMISSED_LIMIT);
}

/** The stored value for a set of ids, newest last. */
export function serializeDismissed(ids: readonly number[]): string {
  return JSON.stringify(ids.slice(-DISMISSED_LIMIT));
}

/** Add one Book to the list, keeping the newest at the end. */
export function withDismissed(ids: readonly number[], bookId: number): number[] {
  return [...ids.filter((id) => id !== bookId), bookId].slice(-DISMISSED_LIMIT);
}

/** Remove one Book from the list. */
export function withoutDismissed(
  ids: readonly number[],
  bookId: number,
): number[] {
  return ids.filter((id) => id !== bookId);
}

function read(): number[] {
  if (typeof window === "undefined") return [];
  try {
    return parseDismissed(window.localStorage.getItem(STORAGE_KEY));
  } catch {
    return [];
  }
}

function write(ids: number[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(STORAGE_KEY, serializeDismissed(ids));
  } catch {
    // Storage full or blocked: the bar falls back to its in-page memory.
  }
}

export function dismissedBooks(): number[] {
  return read();
}

export function isPlayerDismissed(bookId: number): boolean {
  return read().includes(bookId);
}

/** Put this Book's player away until it is played again. */
export function dismissPlayer(bookId: number): void {
  write(withDismissed(read(), bookId));
}

/** A fresh play, or the listening room, is a fresh request for the bar. */
export function restorePlayer(bookId: number): void {
  const ids = read();
  if (!ids.includes(bookId)) return;
  write(withoutDismissed(ids, bookId));
}
