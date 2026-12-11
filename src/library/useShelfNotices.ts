import { useCallback, useEffect, useRef, useState } from "react";

/**
 * The wall's two small transient states, kept out of the wall component.
 *
 * `objectNotice` is the one fixed notice line Decorate, Delete and Undo share;
 * `addedObjectId` is the piece that just landed and should flash. A timed note
 * must never clear a later explanation, so `sayObject` owns its timer.
 */
export function useShelfNotices() {
  const [objectNotice, setObjectNotice] = useState<string | null>(null);
  const [addedObjectId, setAddedObjectId] = useState<number | null>(null);
  const noticeTimer = useRef<number | null>(null);
  const flashTimer = useRef<number | null>(null);

  const sayObject = useCallback((message: string | null, holdMs = 0) => {
    if (noticeTimer.current !== null) {
      window.clearTimeout(noticeTimer.current);
      noticeTimer.current = null;
    }
    setObjectNotice(message);
    if (message && holdMs > 0) {
      noticeTimer.current = window.setTimeout(() => {
        noticeTimer.current = null;
        setObjectNotice(null);
      }, holdMs);
    }
  }, []);

  // A drag's own explanation is drawn on its shelf, next to the object it is
  // about. Mirroring it in the wall's notice would print the sentence twice.
  const ignoreObjectNotice = useCallback(() => {}, []);

  const flashAdded = useCallback((objectId: number) => {
    if (flashTimer.current !== null) window.clearTimeout(flashTimer.current);
    setAddedObjectId(objectId);
    flashTimer.current = window.setTimeout(() => {
      flashTimer.current = null;
      setAddedObjectId(null);
    }, 900);
  }, []);

  useEffect(
    () => () => {
      if (noticeTimer.current !== null) window.clearTimeout(noticeTimer.current);
      if (flashTimer.current !== null) window.clearTimeout(flashTimer.current);
    },
    [],
  );

  return { objectNotice, addedObjectId, sayObject, ignoreObjectNotice, flashAdded };
}
