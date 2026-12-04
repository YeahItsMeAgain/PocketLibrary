/**
 * Leave the numbers behind a Follow that cannot run, every few seconds.
 *
 * A report that only says "Follow is off" cannot tell a stale player (the
 * screen thinks the voice is somewhere else) from a window the map does not
 * cover, and those are different bugs. This writes the voice's position as the
 * screen knows it, plus the map's chapter, confidence and first sentence
 * there, so one Copy logs answers it.
 */
import { useEffect, useRef } from "react";

import type { AlignmentArtifact } from "../platform/types";
import { chapterAt, type FollowAvailability } from "./follow";

export function useFollowProbe(
  ready: boolean,
  availability: FollowAvailability,
  artifact: AlignmentArtifact | null,
  positionMs: number,
  note: (level: "info", decision: string) => void,
): void {
  const last = useRef(0);
  useEffect(() => {
    if (!ready || availability.state === "ready") return;
    const now = performance.now();
    if (now - last.current < 5_000) return;
    last.current = now;
    const chapter =
      artifact && positionMs >= 0 ? chapterAt(artifact, positionMs) : null;
    note(
      "info",
      `state=${availability.state} chapter=${chapter?.index ?? "none"} confidence=${
        chapter ? chapter.confidence.toFixed(2) : "none"
      } first=${chapter?.sentences[0]?.startMs ?? "none"}`,
    );
  }, [ready, availability.state, artifact, positionMs, note]);
}
