/**
 * Who owns the reading page while Follow moves it.
 *
 * Follow has two movers — the jump to a new sentence and the re-anchor inside a
 * long one — and both must announce that the scroll they are about to cause is
 * ours, so `stopFollowByScroll` does not read it as the listener taking the page
 * back. The original code had one boolean and one timer, and the two movers
 * cleared each other's timer. A later fix added a deadline, but the second mover
 * still only set the boolean, so an earlier hold could expire while its scroll
 * was in flight — the same bug on one path.
 *
 * The rule is one deadline that can only ever be extended, behind one function
 * so a caller cannot get it half right.
 */
import { useCallback, useRef, type MutableRefObject } from "react";

/** One scroll guard's worth: long enough for foliate's scroll event to land. */
export const PAGE_HOLD_MS = 600;

export interface PageOwnership {
  /** Whether a move of ours is in flight or still settling. */
  ours: boolean;
  /** When our claim lapses, on the caller's clock. */
  until: number;
}

/**
 * Extend the claim to at least `ms` from `now`, or to one guard if `ms` is zero.
 *
 * A shorter later hold can never pull the deadline backwards, which is what
 * makes two overlapping moves safe.
 */
export function holdPage(
  now: number,
  current: PageOwnership,
  ms: number,
): PageOwnership {
  return {
    ours: true,
    until: Math.max(current.until, now + Math.max(ms, PAGE_HOLD_MS)),
  };
}

/** Release the claim if its deadline has passed. */
export function releasePage(now: number, current: PageOwnership): PageOwnership {
  if (now < current.until) return current;
  return { ours: false, until: current.until };
}

export interface PageOwnershipHandle {
  /** Read by the scroll guard: true while a move of ours is settling. */
  owns: MutableRefObject<boolean>;
  /** The deadline, for the guard's cheap comparison. */
  until: MutableRefObject<number>;
  /** Take or extend the claim; one timer releases it at the furthest deadline. */
  hold: (ms: number) => void;
  /** Drop the claim and its timer (unmount). */
  cancel: () => void;
}

/**
 * The reader's ownership state, with the single release timer.
 *
 * Kept as a hook so both chases share one implementation and the reader only
 * passes the handle around.
 */
export function usePageOwnership(): PageOwnershipHandle {
  const owns = useRef(false);
  const until = useRef(0);
  const timer = useRef(0);
  const hold = useCallback((ms: number) => {
    const next = holdPage(performance.now(), { ours: owns.current, until: until.current }, ms);
    owns.current = next.ours;
    until.current = next.until;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      const released = releasePage(performance.now(), {
        ours: owns.current,
        until: until.current,
      });
      owns.current = released.ours;
      until.current = released.until;
    }, Math.max(0, until.current - performance.now()));
  }, []);
  const cancel = useCallback(() => {
    window.clearTimeout(timer.current);
    owns.current = false;
    until.current = 0;
  }, []);
  return { owns, until, hold, cancel };
}
