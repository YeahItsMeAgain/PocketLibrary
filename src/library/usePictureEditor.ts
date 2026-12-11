import { useCallback, useState, type Dispatch, type SetStateAction } from "react";

import {
  isApiError,
  platform,
  type ShelfObject,
  type ShelfPictureStyle,
} from "../platform";
import { objectsUndo, type UndoEntry } from "./shelfUndo";

/**
 * The Edit picture page's state, owned beside the wall's other notices so
 * LibraryWall stays a composition. The page edits either a standing photo
 * (Done writes it through `updateShelfObjectPicture`, undoable like any
 * placement) or a fresh framing (Done hands the dressing to `onDraft`, which
 * puts the photo in hand for the usual placement). Cancel writes nothing.
 */
export type PictureEditorState =
  | { object: ShelfObject }
  | { draft: true }
  | null;

interface UsePictureEditorArgs {
  setShelfObjects: Dispatch<SetStateAction<ShelfObject[]>>;
  recordUndo: (entry: UndoEntry) => void;
  sayObject: (message: string | null, holdMs?: number) => void;
  onDraft: (style: ShelfPictureStyle) => void;
}

export function usePictureEditor({
  setShelfObjects,
  recordUndo,
  sayObject,
  onDraft,
}: UsePictureEditorArgs) {
  const [pictureEditor, setPictureEditor] =
    useState<PictureEditorState>(null);

  const savePicture = useCallback(
    async (style: ShelfPictureStyle) => {
      if (pictureEditor && "draft" in pictureEditor) {
        setPictureEditor(null);
        onDraft(style);
        return;
      }
      if (!pictureEditor || !("object" in pictureEditor)) return;
      const object = pictureEditor.object;
      try {
        const before = await platform.listShelfObjects();
        await platform.updateShelfObjectPicture(object.id, style);
        const after = await platform.listShelfObjects();
        setShelfObjects(after);
        // The Undo toast is the save's only receipt; errors still speak.
        recordUndo(objectsUndo(before, after, "Edited a framed picture"));
      } catch (error) {
        sayObject(
          isApiError(error) ? error.message : "That picture could not be saved.",
        );
        return;
      }
      setPictureEditor(null);
    },
    [onDraft, pictureEditor, recordUndo, sayObject, setShelfObjects],
  );

  return { pictureEditor, setPictureEditor, savePicture };
}
