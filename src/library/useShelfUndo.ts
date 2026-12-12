import { useCallback, useEffect, useRef, useState } from "react";

import {
  isApiError,
  platform,
  type Shelf,
  type ShelfObject,
  type ShelfStack,
} from "../platform";
import { objectScalePct } from "./shelfObjectPlan";
import {
  trimHistory,
  type ObjectUndo,
  type ObjectsUndo,
  type UndoEntry,
  type WallUndo,
} from "./shelfUndo";

interface UseShelfUndoArgs {
  /** Re-read books, piles and objects after an undo has written. */
  refreshWall: () => Promise<void>;
  /** Re-read shelves and repaint the wall's structure. */
  refreshShelves: () => Promise<Shelf[]>;
  /** The wall's one notice line. */
  say: (message: string | null, holdMs?: number) => void;
}

interface UndoContext {
  refreshWall: () => Promise<void>;
  refreshShelves: () => Promise<Shelf[]>;
  say: (message: string | null, holdMs?: number) => void;
}

/** A pile may drop a band, or be lifted whole, so dissolve by re-reading. */
async function dissolveTouchedStacks(bookIds: Set<number>) {
  const stacks: ShelfStack[] = await platform.listStacks();
  const touched = stacks.filter((stack) =>
    stack.bands.some((band) => bookIds.has(band.bookId)),
  );
  for (const stack of touched) {
    const bands = [...stack.bands].sort(
      (left, right) => right.position - left.position,
    );
    for (const band of bands) {
      const stillThere = (await platform.listStacks()).some(
        (candidate) => candidate.stackId === stack.stackId,
      );
      if (!stillThere) break;
      await platform.liftStackBand(band.bookId);
    }
  }
}

async function applyWall(entry: WallUndo, context: UndoContext) {
  const currentBooks = await platform.listBooks();
  const live = new Set(currentBooks.map((book) => book.id));
  if (entry.bookIds.some((id) => !live.has(id))) {
    context.say(
      "A book in that change is no longer on the wall, so it cannot be undone.",
    );
    return;
  }

  if (entry.stacksChanged) {
    await dissolveTouchedStacks(new Set(entry.bookIds));
  }

  for (const placement of entry.books) {
    if (placement.shelfId === null || placement.slotIndex === null) continue;
    await platform.moveBook(
      placement.id,
      placement.shelfId,
      placement.slotIndex,
    );
  }

  for (const stack of entry.stacks) {
    const bandIds = [...stack.bands]
      .sort((left, right) => left.position - right.position)
      .map((band) => band.bookId);
    if (bandIds.length < 2) continue;
    await platform.formStack(bandIds);
    for (const band of stack.bands) {
      await platform.poseStackBand(
        band.bookId,
        band.yawDeg,
        band.dxPx,
        band.dzPx,
      );
    }
  }

  for (const placement of entry.books) {
    const current = currentBooks.find((book) => book.id === placement.id);
    if (current && (current.leanDeg ?? 0) !== placement.leanDeg) {
      await platform.setBookLean(placement.id, placement.leanDeg);
    }
  }

  await context.refreshWall();
}

/** Put an object's scale back where the snapshot had it, if it drifted. */
async function restoreObjectScale(live: ShelfObject, before: ShelfObject) {
  if (objectScalePct(live) !== objectScalePct(before)) {
    await platform.resizeShelfObject(before.id, objectScalePct(before));
  }
}

async function applyObject(entry: ObjectUndo, context: UndoContext) {
  const objects = await platform.listShelfObjects();
  const before = entry.before;
  const after = entry.after;

  if (before && after) {
    const live = objects.find((object) => object.id === before.id);
    if (!live) {
      context.say(
        "That decoration is no longer on the shelf, so it cannot be undone.",
      );
      return;
    }
    await platform.moveShelfObject(
      before.id,
      before.depth,
      before.bookId,
      before.x,
      before.afterBookId ?? null,
      before.shelfId,
    );
    await restoreObjectScale(live, before);
  } else if (before) {
    // A removed object comes back with a new id (at catalogue size);
    // resize the fresh row back to its snapshot scale if it had one.
    const placed = await platform.placeShelfObject(
      before.shelfId,
      before.kind,
      before.depth,
      before.bookId,
      before.x,
      before.afterBookId ?? null,
    );
    await restoreObjectScale(placed, before);
  } else if (after) {
    if (!objects.some((object) => object.id === after.id)) {
      context.say("That decoration is already gone.");
      return;
    }
    await platform.removeShelfObject(after.id);
  }

  await context.refreshWall();
}

/** Do two object rows name the same seat? */
function sameObjectSeat(left: ShelfObject, right: ShelfObject): boolean {
  return (
    left.shelfId === right.shelfId &&
    left.depth === right.depth &&
    left.bookId === right.bookId &&
    left.x === right.x &&
    (left.afterBookId ?? null) === (right.afterBookId ?? null)
  );
}

/**
 * Undo one placement as a list: a piece may have bumped another object's seat,
 * so removing the new row alone is not enough. Remove what appeared first
 * (freeing the anchor), put every changed object back, then re-place anything
 * that vanished. The wall is re-read once at the end.
 */
async function applyObjects(entry: ObjectsUndo, context: UndoContext) {
  const current = await platform.listShelfObjects();
  const beforeIds = new Set(entry.before.map((object) => object.id));

  for (const object of entry.after) {
    if (beforeIds.has(object.id)) continue;
    if (!current.some((candidate) => candidate.id === object.id)) continue;
    await platform.removeShelfObject(object.id);
  }

  for (const before of entry.before) {
    const live = current.find((object) => object.id === before.id);
    if (!live) {
      const placed = await platform.placeShelfObject(
        before.shelfId,
        before.kind,
        before.depth,
        before.bookId,
        before.x,
        before.afterBookId ?? null,
      );
      await restoreObjectScale(placed, before);
      continue;
    }
    if (sameObjectSeat(live, before)) {
      await restoreObjectScale(live, before);
      continue;
    }
    await platform.moveShelfObject(
      before.id,
      before.depth,
      before.bookId,
      before.x,
      before.afterBookId ?? null,
      before.shelfId,
    );
    await restoreObjectScale(live, before);
  }

  await context.refreshWall();
}

async function applyEntry(entry: UndoEntry, context: UndoContext) {
  switch (entry.kind) {
    case "wall":
      await applyWall(entry, context);
      return;
    case "object":
      await applyObject(entry, context);
      return;
    case "objects":
      await applyObjects(entry, context);
      return;
    case "lean": {
      const books = await platform.listBooks();
      if (!books.some((book) => book.id === entry.bookId)) {
        context.say(
          "That book is no longer on the wall, so its lean cannot be undone.",
        );
        return;
      }
      await platform.setBookLean(entry.bookId, entry.previousLean);
      await context.refreshWall();
      return;
    }
    case "shelf-add": {
      const shelves = await platform.listShelves();
      if (!shelves.some((shelf) => shelf.id === entry.shelfId)) {
        context.say("That shelf is already gone.");
        return;
      }
      // Only an empty shelf can come back off the wall. If the reader decorated
      // it in the meantime, the normal delete refusal carries the counts.
      await platform.deleteShelf(entry.shelfId);
      await context.refreshShelves();
      return;
    }
    case "shelf-delete": {
      const shelves = await platform.listShelves();
      if (shelves.some((shelf) => shelf.id === entry.shelfId)) {
        context.say("That shelf is already back on the wall.");
        return;
      }
      await platform.createShelfAt(entry.widthPx, entry.ordinal);
      await context.refreshShelves();
      return;
    }
  }
}

/**
 * The wall's one Undo ledger.
 *
 * History is wall-wide and survives leaving and re-entering Edit in the same
 * wall session. It holds both Edit poses and the plain-wall moves, stacks and
 * object changes, is capped at twenty entries, and has no Redo. Applying an
 * entry disables recording until it finishes; a stale entry whose book or
 * object has since gone is said aloud and dropped rather than writing a guess.
 */
export function useShelfUndo({
  refreshWall,
  refreshShelves,
  say,
}: UseShelfUndoArgs) {
  const [history, setHistory] = useState<UndoEntry[]>([]);
  const historyRef = useRef(history);
  historyRef.current = history;
  const [applying, setApplying] = useState(false);
  const applyingRef = useRef(false);
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);

  const clearToast = useCallback(() => {
    if (toastTimer.current !== null) {
      window.clearTimeout(toastTimer.current);
      toastTimer.current = null;
    }
    setToast(null);
  }, []);

  useEffect(() => () => clearToast(), [clearToast]);

  const record = useCallback(
    (entry: UndoEntry, showToast = false) => {
      if (applyingRef.current) return;
      setHistory((current) => trimHistory([...current, entry]));
      if (!showToast) return;
      if (toastTimer.current !== null) {
        window.clearTimeout(toastTimer.current);
      }
      setToast(entry.label);
      toastTimer.current = window.setTimeout(() => {
        toastTimer.current = null;
        setToast(null);
      }, 4200);
    },
    [],
  );

  const undo = useCallback(async () => {
    if (applyingRef.current) return;
    const entry = historyRef.current[historyRef.current.length - 1];
    if (!entry) return;
    applyingRef.current = true;
    setApplying(true);
    clearToast();
    setHistory((current) => current.slice(0, -1));
    try {
      await applyEntry(entry, { refreshWall, refreshShelves, say });
    } catch (error) {
      say(
        isApiError(error)
          ? error.message
          : "That change could not be undone. The wall is unchanged.",
      );
    } finally {
      applyingRef.current = false;
      setApplying(false);
    }
  }, [clearToast, refreshShelves, refreshWall, say]);

  const nextLabel = history.length
    ? history[history.length - 1].label
    : null;

  return {
    record,
    undo,
    applying,
    canUndo: history.length > 0 && !applying,
    nextLabel,
    toast,
    dismissToast: clearToast,
  };
}
