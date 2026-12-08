import {
  useCallback,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";

import type { Book } from "../platform";

interface UseLeanModeOptions {
  /** A tap that starts setting a lean is also the end of the first-run hint. */
  dismissHint: () => void;
  /** The drag hook suppresses the click that ends a drag; honour it here. */
  suppressClickRef: RefObject<number>;
  setOpenBookId: Dispatch<SetStateAction<number | null>>;
}

/**
 * The shelf's lean mode: which case is posing, and what a spine press means.
 *
 * This is deliberately separate from the drag hook. Lean mode never lifts a
 * book and owns no pointer lifecycle: the drag hook poses the book under the
 * finger; this hook only decides which case is in the mode and keeps a tap
 * from opening a book while it is on.
 */
export function useLeanMode({
  dismissHint,
  suppressClickRef,
  setOpenBookId,
}: UseLeanModeOptions) {
  const [shelfId, setShelfId] = useState<number | null>(null);
  // The tap handler is ref-stable because the memoised spines keep their
  // callbacks; reading the mode from a ref keeps the decision current without
  // re-rendering every spine when the mode changes.
  const shelfRef = useRef<number | null>(null);
  shelfRef.current = shelfId;

  const exitLeanMode = useCallback(() => {
    setShelfId(null);
  }, []);

  /**
   * Pressing a case's Lean plate enters that case's lean mode; pressing it
   * again leaves. Switching cases simply moves the mode.
   */
  const toggleLeanShelf = useCallback(
    (nextShelfId: number) => {
      dismissHint();
      setShelfId((current) => (current === nextShelfId ? null : nextShelfId));
    },
    [dismissHint],
  );

  /**
   * A tap in the mode does nothing: the mode is explicit, and the drag is the
   * control. Outside it, a tap opens the book as always.
   */
  const openOrChooseBook = useCallback(
    (book: Book) => {
      if (performance.now() < suppressClickRef.current) return;
      if (shelfRef.current !== null && book.shelfId === shelfRef.current) return;
      setShelfId(null);
      setOpenBookId(book.id);
    },
    [setOpenBookId, suppressClickRef],
  );

  return {
    leanShelfId: shelfId,
    exitLeanMode,
    toggleLeanShelf,
    openOrChooseBook,
  };
}
