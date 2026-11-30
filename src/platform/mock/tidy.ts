import type { Platform } from "../types";

/** The tidy action in the browser mock: nothing is on a real disk here. */
export const tidyMock: Pick<Platform, "tidyLibrary" | "onTidyProgress"> = {
  tidyLibrary: async () => ({
    total: 0,
    moved: 0,
    already: 0,
    failed: 0,
    pending: 0,
    failures: [],
  }),
  onTidyProgress: async () => () => {},
};
