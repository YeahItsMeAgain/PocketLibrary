/**
 * Audio preview: at most one clip at a time, fetched as a bounded range and
 * stopped by the clock, the close button, or the next preview. Bytes are never
 * handed to the library; a preview cannot become a book.
 */
import type { AudioPreview, LibgenResult } from "../platform";

/** Same rule as `isAudioResult` in ./query, kept runtime-free for the tests. */
function audioRow(result: LibgenResult): boolean {
  if (result.media !== undefined) return result.media !== "book";
  return ["audio", "mp3", "m4b", "m4a"].includes(
    result.extension.trim().toLowerCase(),
  );
}

/** Long enough to judge a narrator, short enough to stay a range request. */
export const PREVIEW_SECONDS = 45;
/** A torrent sample is read from the swarm, where the first minute is enough. */
export const TORRENT_PREVIEW_SECONDS = 60;

export type PreviewStatus = "loading" | "playing" | "unavailable" | "failed";

export interface PreviewState {
  key: string;
  status: PreviewStatus;
  reason: string | null;
}

/** The slice of `HTMLAudioElement` the controller needs, so tests can fake it. */
export interface PreviewAudio {
  src: string;
  loop: boolean;
  onended: ((this: GlobalEventHandlers, event: Event) => unknown) | null;
  play: () => Promise<void> | void;
  pause: () => void;
}

export interface PreviewOptions {
  fetchPreview: (result: LibgenResult, seconds: number) => Promise<AudioPreview>;
  createAudio: (src: string) => PreviewAudio;
  onState: (state: PreviewState | null) => void;
  setTimer?: (callback: () => void, ms: number) => number;
  clearTimer?: (handle: number) => void;
  /** Stop a preparation that has not reached the player yet. */
  cancelPreview?: (key: string) => void;
}

export function previewKey(result: LibgenResult): string {
  return result.md5;
}

/** Whether this row is a torrent rather than a reachable audio URL. */
export function isTorrentResult(result: LibgenResult): boolean {
  return (
    result.media === "torrent" ||
    Boolean(result.infohash) ||
    result.md5.startsWith("torrent:")
  );
}

/** The window to ask for; torrents get the full minute the owner asked for. */
export function previewSeconds(result: LibgenResult): number {
  return isTorrentResult(result) ? TORRENT_PREVIEW_SECONDS : PREVIEW_SECONDS;
}

/**
 * Whether a row can offer a preview at all. A torrent can: the backend reads
 * its container index and opening audio from the swarm without landing the
 * book. A reading file cannot, because it is not audio.
 */
export function previewSupport(
  result: LibgenResult,
): { available: true } | { available: false; reason: string } {
  if (!audioRow(result)) {
    return {
      available: false,
      reason: "This row is a reading file, not a recording.",
    };
  }
  if (isTorrentResult(result)) {
    // The sample is read from the swarm; no part URL exists before it.
    return { available: true };
  }
  if (result.md5.startsWith("ia:") || result.source.includes("archive")) {
    // The first track is resolved from the item metadata on demand.
    return { available: true };
  }
  const direct =
    result.parts?.some((part) => part.url) ??
    result.mirrors.some((link) => /\.(mp3|m4a|m4b|ogg|opus)(\?|$)/i.test(link.url));
  if (!direct) {
    return {
      available: false,
      reason: "This source listed no playable part for a preview.",
    };
  }
  return { available: true };
}

/** One preview player for the whole desk. */
export class AudioPreviewController {
  private readonly options: PreviewOptions;
  private current: { key: string; audio: PreviewAudio } | null = null;
  private pendingKey: string | null = null;
  private timer: number | null = null;
  private generation = 0;

  constructor(options: PreviewOptions) {
    this.options = options;
  }

  /** Play this row, or stop it when it is already the active preview. */
  async toggle(result: LibgenResult, key: string): Promise<void> {
    if (this.current?.key === key) {
      this.stop();
      return;
    }
    this.stop();
    const generation = (this.generation += 1);
    this.pendingKey = key;
    this.options.onState({ key, status: "loading", reason: null });
    try {
      const preview = await this.options.fetchPreview(result, previewSeconds(result));
      this.pendingKey = null;
      if (generation !== this.generation) return;
      if (preview.state === "unavailable") {
        this.options.onState({
          key,
          status: "unavailable",
          reason: preview.reason,
        });
        return;
      }
      const audio = this.options.createAudio(preview.dataUrl);
      audio.loop = true;
      audio.onended = () => this.stop();
      this.current = { key, audio };
      this.options.onState({ key, status: "playing", reason: null });
      await audio.play();
      if (generation !== this.generation) return;
      const seconds = Math.min(60, Math.max(30, preview.seconds));
      const timer = (this.options.setTimer ?? ((cb, ms) => window.setTimeout(cb, ms)))(
        () => this.stop(),
        seconds * 1000,
      );
      this.timer = timer;
    } catch (error) {
      this.pendingKey = null;
      if (generation !== this.generation) return;
      this.current = null;
      this.options.onState({
        key,
        status: "failed",
        reason:
          error instanceof Error
            ? error.message
            : "The preview could not be played.",
      });
    }
  }

  /** Stop the clip, cancel a pending one, and clear the timer. */
  stop(): void {
    this.generation += 1;
    if (this.timer !== null) {
      (this.options.clearTimer ?? window.clearTimeout)(this.timer);
      this.timer = null;
    }
    if (this.current) {
      this.current.audio.pause();
      this.current.audio.onended = null;
      this.current = null;
    }
    if (this.pendingKey) {
      this.options.cancelPreview?.(this.pendingKey);
      this.pendingKey = null;
    }
    this.options.onState(null);
  }

  dispose(): void {
    this.stop();
  }
}
