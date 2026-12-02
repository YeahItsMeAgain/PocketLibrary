/**
 * Follow's per-Book switch: on by default once the map is usable, off when the
 * listener scrolls or chooses, and held in step with the room's copy.
 *
 * The listener's choice lives in a ref as well as storage. A window finishing
 * changes `availability.state`, and that must never re-enable a Follow the
 * listener deliberately turned off.
 */
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type MutableRefObject,
} from "react";

import {
  followStorageKey,
  initialFollowEnabled,
  loadFollowPreference,
  saveFollowPreference,
  type FollowAvailability,
} from "./follow";
import type { FollowLogLevel } from "./followChase";

export interface FollowPreference {
  enabled: boolean;
  enabledRef: MutableRefObject<boolean>;
  /** The listener's stored choice; null means "follow by default". */
  preferenceRef: MutableRefObject<boolean | null>;
  /** Apply a choice made here: state, ref and storage together. */
  remember: (enabled: boolean) => void;
  setEnabled: (enabled: boolean) => void;
}

export function useFollowPreference(
  bookId: number,
  availabilityRef: MutableRefObject<FollowAvailability>,
  onDecision: (level: FollowLogLevel, decision: string) => void,
): FollowPreference {
  const [enabled, setEnabled] = useState(false);
  const enabledRef = useRef(false);
  const preferenceRef = useRef<boolean | null>(null);
  const previousState = useRef<FollowAvailability["state"] | null>(null);
  enabledRef.current = enabled;
  const state = availabilityRef.current.state;

  useEffect(() => {
    preferenceRef.current = loadFollowPreference(bookId);
  }, [bookId]);

  useEffect(() => {
    // The room and the bar write the same per-Book preference. `storage`
    // carries changes from another window; the custom event carries a change
    // from the room in this one, and focus catches a WebView that paused
    // events while backgrounded.
    const sync = () => {
      const stored = loadFollowPreference(bookId);
      preferenceRef.current = stored;
      const next = initialFollowEnabled(availabilityRef.current, stored);
      enabledRef.current = next;
      setEnabled(next);
    };
    const onStorage = (event: StorageEvent) => {
      if (event.key === null || event.key === followStorageKey(bookId)) {
        sync();
      }
    };
    const onPreference = (event: Event) => {
      const detail = (event as CustomEvent<{ bookId?: number }>).detail;
      if (!detail || detail.bookId === bookId) sync();
    };
    window.addEventListener("storage", onStorage);
    window.addEventListener("pocketlibrary:follow", onPreference);
    window.addEventListener("focus", sync);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener("pocketlibrary:follow", onPreference);
      window.removeEventListener("focus", sync);
    };
  }, [bookId, availabilityRef]);

  useEffect(() => {
    // Follow is on by default only once there is a usable map. The stored
    // choice is per Book and survives closing the reader.
    const next = initialFollowEnabled(availabilityRef.current, preferenceRef.current);
    const was = previousState.current;
    previousState.current = state;
    if (enabledRef.current && !next) {
      onDecision("info", `off: not ready (${state})`);
    } else if (was !== null && was !== "ready" && next) {
      onDecision("info", "on: resumed");
    }
    setEnabled(next);
    enabledRef.current = next;
  }, [availabilityRef, onDecision, state]);

  const remember = useCallback(
    (next: boolean) => {
      preferenceRef.current = next;
      enabledRef.current = next;
      setEnabled(next);
      saveFollowPreference(bookId, next);
    },
    [bookId],
  );

  return { enabled, enabledRef, preferenceRef, remember, setEnabled };
}
