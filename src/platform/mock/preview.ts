import type { Platform } from "../types";

import { mockAudioPreview } from "./audioFixtures";
import type { MockConfig } from "./fixtures";

/** The torrent sample in the browser mock: a canned clip, or a failure. */
export function previewMock(
  config: MockConfig,
): Pick<Platform, "audioPreview" | "cancelAudioPreview"> {
  return {
    audioPreview: (result, seconds) =>
      mockAudioPreview(result, seconds ?? 45, config.preview),
    cancelAudioPreview: async () => {},
  };
}
