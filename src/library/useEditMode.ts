import {
  useCallback,
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";

import type { Book } from "../platform";

interface UseEditModeOptions {
  /** A tap that starts an edit is also the end of the first-run hint. */
  dismissHint: () => void;
  /** The drag hook suppresses the click that ends a drag; honour it here. */
  suppressClickRef: RefObject<number>;
  setOpenBookId: Dispatch<SetStateAction<number | null>>;
}

/**
 * The wall's Edit mode: one state for every case, and what a spine press means.
 *
 * This is deliberately separate from the drag hook. Edit mode never lifts a
 * book here and owns no pointer lifecycle: the drag hook poses the book under
 * the finger. This hook only decides whether the wall is posing and keeps a tap
 * from opening a book while it is on. The wall is the unit: entering from any
 * case's plate edits every shelf, and the wall shows one bar.
 */
export function useEditMode({
  dismissHint,
  suppressClickRef,
  setOpenBookId,
}: UseEditModeOptions) {
  const [editMode, setEditMode] = useState(false);
  // The tap handler is ref-stable because the memoised spines keep their
  // callbacks; reading the mode from a ref keeps the decision current without
  // re-rendering every spine when the mode changes.
  const editRef = useRef(false);
  editRef.current = editMode;

  const exitEditMode = useCallback(() => {
    setEditMode(false);
  }, []);

  /** Any case's Edit plate enters the wall's one Edit mode; pressing again leaves. */
  const toggleEditMode = useCallback(() => {
    dismissHint();
    setEditMode((current) => !current);
  }, [dismissHint]);

  /**
   * A tap in the mode does nothing: the mode is explicit, and the drag is the
   * control. Outside it, a tap opens the book as always.
   */
  const openOrChooseBook = useCallback(
    (book: Book) => {
      if (performance.now() < suppressClickRef.current) return;
      if (editRef.current) return;
      setOpenBookId(book.id);
    },
    [setOpenBookId, suppressClickRef],
  );

  return {
    editMode,
    exitEditMode,
    toggleEditMode,
    openOrChooseBook,
  };
}
