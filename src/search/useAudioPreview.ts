import { useEffect, useRef, useState } from "react";

import { platform, type LibgenResult } from "../platform";
import {
  AudioPreviewController,
  previewKey,
  type PreviewState,
} from "./preview";

/** One preview player for the desk, stopped when the view or the sheet closes. */
export function useAudioPreview() {
  const [state, setState] = useState<PreviewState | null>(null);
  const controller = useRef<AudioPreviewController | null>(null);
  if (!controller.current) {
    controller.current = new AudioPreviewController({
      fetchPreview: (result, seconds) =>
        platform.audioPreview(result, seconds),
      createAudio: (src) => new Audio(src),
      onState: setState,
      cancelPreview: (key) => {
        void platform.cancelAudioPreview(key);
      },
    });
  }
  useEffect(() => {
    const current = controller.current;
    return () => current?.dispose();
  }, []);
  return {
    state,
    toggle: (result: LibgenResult) => {
      void controller.current?.toggle(result, previewKey(result));
    },
    stop: () => controller.current?.stop(),
  };
}
