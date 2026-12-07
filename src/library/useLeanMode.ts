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
 * The shelf's lean mode: which case is posing, which book is chosen, and what
 * a spine tap means while the mode is on.
 *
 * This is deliberately separate from the drag hook. Lean mode never lifts a
 * book and owns no pointer lifecycle: a tap selects, a drag still moves, and
 * the strip commits through `useLeanState`. Keeping the state here rather than
 * in the wall leaves the wall's composition readable and stops the mode from
 * growing another branch in the gesture code.
 */
export function useLeanMode({
  dismissHint,
  suppressClickRef,
  setOpenBookId,
}: UseLeanModeOptions) {
  const [shelfId, setShelfId] = useState<number | null>(null);
  const [bookId, setBookId] = useState<number | null>(null);
  // The tap handler is ref-stable because the memoised spines keep their
  // callbacks; reading the mode from a ref keeps the decision current without
  // re-rendering every spine when the mode changes.
  const shelfRef = useRef<number | null>(null);
  shelfRef.current = shelfId;

  const exitLeanMode = useCallback(() => {
    setShelfId(null);
    setBookId(null);
  }, []);

  /**
   * Pressing a case's Lean plate enters that case's lean mode; pressing it
   * again leaves. Switching cases clears the chosen book, so the strip never
   * offers to pose a book on a shelf that is no longer in mode.
   */
  const toggleLeanShelf = useCallback(
    (nextShelfId: number) => {
      dismissHint();
      setShelfId((current) => (current === nextShelfId ? null : nextShelfId));
      setBookId(null);
    },
    [dismissHint],
  );

  /** One tap does one thing: choose a book to pose, or open the book. */
  const openOrChooseBook = useCallback(
    (book: Book) => {
      if (performance.now() < suppressClickRef.current) return;
      if (shelfRef.current !== null && book.shelfId === shelfRef.current) {
        setBookId(book.id);
        return;
      }
      // Reading leaves lean mode behind: the strip is a shelf tool, and the
      // detail panel would cover it.
      setShelfId(null);
      setBookId(null);
      setOpenBookId(book.id);
    },
    [setOpenBookId, suppressClickRef],
  );

  return {
    leanShelfId: shelfId,
    leanBookId: bookId,
    exitLeanMode,
    toggleLeanShelf,
    openOrChooseBook,
  };
}
