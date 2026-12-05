/**
 * Follow's pure decisions: when it may run, what the reader should say when it
 * cannot, and the per-Book preference that survives leaving the reader.
 *
 * The DOM work (finding a sentence in a foliate document and painting it) lives
 * beside the reader; everything here is testable without a browser.
 */
import { ALIGN_CONFIDENCE_THRESHOLD, ALIGN_BUNDLE_ID } from "../alignSpec.ts";
import type {
  AlignOwed,
  AlignStage,
  AlignStatus,
  AlignmentArtifact,
  AlignmentVerdict,
  SentenceAlignment,
} from "../platform";

export { ALIGN_BUNDLE_ID, ALIGN_CONFIDENCE_THRESHOLD };

export type FollowState =
  | "none"
  | "pending"
  | "mismatch"
  | "ready"
  /** The voice has reached the end of the aligned text; the next window is due. */
  | "ahead";

export interface FollowAvailability {
  state: FollowState;
  /** The worker's honest state when there is no alignment yet. */
  job: string | null;
}

/** True when the map may move the page; mismatch and partial never may. */
export function alignmentVerdict(
  artifact: AlignmentArtifact | null | undefined,
): AlignmentVerdict {
  if (!artifact) return "pending";
  if (artifact.pairing === "mismatch") return "mismatch";
  if (!artifact.complete) return "pending";
  if (artifact.bookConfidence < ALIGN_CONFIDENCE_THRESHOLD) return "mismatch";
  return "matched";
}

/**
 * The completed entry covering this Position, window or chapter alike.
 *
 * Windows can overlap: when an entry's text stops early, the next window may
 * start before the earlier entry's declared audio end. Prefer the entry whose
 * own sentence span covers the Position, so the old, text-less tail cannot
 * shadow the new map. When neither has a sentence there, the first covering
 * entry stays the answer and Follow reports its edge honestly.
 */
export function chapterAt(
  artifact: AlignmentArtifact,
  positionMs: number,
): AlignmentArtifact["chapters"][number] | null {
  const covering = artifact.chapters.filter(
    (chapter) =>
      positionMs >= chapter.startMs &&
      positionMs < chapter.startMs + Math.max(1, chapter.durationMs),
  );
  if (covering.length === 0) return null;
  if (covering.length > 1) {
    const withText = covering.find((chapter) => {
      if (chapter.sentences.length === 0) return false;
      const first = chapter.sentences[0].startMs;
      const last = chapter.sentences[chapter.sentences.length - 1].endMs;
      return positionMs >= first - 1_000 && positionMs < last;
    });
    if (withText) return withText;
    // Neither entry has a sentence exactly here. Follow holds the nearest one,
    // so pick the entry whose map is closest to the voice: the older window's
    // dead tail must not win over a newer window that still has text nearby.
    const distance = (chapter: AlignmentArtifact["chapters"][number]) => {
      const first = chapter.sentences[0]?.startMs ?? chapter.startMs;
      const last =
        chapter.sentences[chapter.sentences.length - 1]?.endMs ?? first;
      if (positionMs < first) return first - positionMs;
      if (positionMs > last) return positionMs - last;
      return 0;
    };
    const known = covering.filter(
      (chapter) =>
        chapter.confidence >= ALIGN_CONFIDENCE_THRESHOLD &&
        chapter.sentences.length > 0,
    );
    if (known.length > 1) {
      known.sort((left, right) => {
        const byDistance = distance(left) - distance(right);
        return byDistance !== 0 ? byDistance : right.startMs - left.startMs;
      });
      return known[0];
    }
  }
  return covering[0];
}

/**
 * Whether Follow may move the page at this Position.
 *
 * A partial map is usable where a confident window covers the Position. The
 * whole-book rule stays for a complete artifact, so a fully aligned book reads
 * exactly as it did before.
 */
export function alignedAt(
  artifact: AlignmentArtifact | null | undefined,
  positionMs: number,
): boolean {
  if (!artifact) return false;
  if (artifact.pairing === "mismatch") return false;
  if (artifact.complete) {
    return artifact.bookConfidence >= ALIGN_CONFIDENCE_THRESHOLD;
  }
  const chapter = chapterAt(artifact, positionMs);
  if (
    chapter === null ||
    chapter.confidence < ALIGN_CONFIDENCE_THRESHOLD ||
    chapter.sentences.length === 0
  ) {
    return false;
  }
  // A completed window is aligned from its first confident sentence to its
  // audio end. The kept sentences may not reach the very end (a low-confidence
  // tail), and refusing to follow there is what made a finished window say
  // "Follow is off until narration aligns" for its last minute; hold the last
  // sentence instead. The lead is not held: before the first matched sentence
  // the map genuinely does not know the words.
  const first = chapter.sentences[0].startMs;
  return (
    positionMs >= first - 1_000 &&
    positionMs < chapter.startMs + Math.max(1, chapter.durationMs)
  );
}

/** The far edge of the aligned *text*, or null before anything is aligned. */
export function alignedEnd(
  artifact: AlignmentArtifact | null | undefined,
): number | null {
  if (!artifact) return null;
  const ends = artifact.chapters
    .filter((chapter) => chapter.sentences.length > 0)
    .map((chapter) => chapter.sentences[chapter.sentences.length - 1].endMs);
  return ends.length > 0 ? Math.max(...ends) : null;
}

/**
 * The far edge of the aligned *audio*: the end of the last completed window.
 *
 * Follow may run anywhere inside a window, so this — not the last matched
 * sentence — is where the reader is truly past the map.
 */
export function coveredEnd(
  artifact: AlignmentArtifact | null | undefined,
): number | null {
  if (!artifact) return null;
  const ends = artifact.chapters
    .filter((chapter) => chapter.sentences.length > 0)
    .map((chapter) => chapter.startMs + Math.max(1, chapter.durationMs));
  return ends.length > 0 ? Math.max(...ends) : null;
}

/** "0:42", "1:12:40": a position in the recording. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(seconds)}`
    : `${minutes}:${pad(seconds)}`;
}

export interface OwedSummary {
  /** `gap` is a hole the policy stopped trying; `retrying` is still owed. */
  state: "gap" | "retrying";
  text: string;
}

/**
 * One honest line about a window the map is missing.
 *
 * The Flip must never answer "Aligned up to 3:40" while a window behind that
 * point has no map: Follow stops there, so the Book is not aligned through it.
 * The line names the first hole, how many follow and, while the worker still
 * owes it, when the next attempt is due.
 */
export function owedSummary(
  owed: readonly AlignOwed[],
  end: number | null,
): OwedSummary | null {
  if (owed.length === 0) return null;
  const first = owed.find((item) => item.exhausted) ?? owed[0];
  const more = owed.length > 1 ? ` and ${owed.length - 1} more` : "";
  const label = first.window
    ? `a window from ${formatClock(first.window.startMs)}–${formatClock(
        first.window.startMs + first.window.durationMs,
      )}${more}`
    : `chapter ${first.chapterIndex + 1}${more}`;
  const named = label.charAt(0).toUpperCase() + label.slice(1);
  if (first.exhausted) {
    const reach = end !== null ? ` Aligned up to ${formatClock(end)}.` : "";
    return { state: "gap", text: `${named} could not be aligned.${reach}` };
  }
  const wait =
    first.dueInMs > 0
      ? `trying again in ${formatEta(first.dueInMs)}`
      : "trying again now";
  const reach =
    end !== null
      ? `Aligned up to ${formatClock(end)}, but `
      : "";
  const verb = owed.length > 1 ? "are" : "is";
  return {
    state: "retrying",
    text: `${reach}${label} ${verb} still to align · ${wait}.`,
  };
}

function stageLabel(stage: AlignStage | null): string {
  switch (stage) {
    case "preparing":
      return "preparing the chapter";
    case "transcribing":
      return "transcribing";
    case "matching":
      return "matching sentences";
    default:
      return "working";
  }
}

/** "40s", "2m 30s": what the UI shows after "/ ~" or "~". */
export function formatEta(ms: number): string {
  const seconds = Math.max(1, Math.ceil(ms / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  return rest === 0 ? `${minutes}m` : `${minutes}m ${rest}s`;
}

/** One line about this Book's job, or the queue's nearest honest state. */
export function alignJobLabel(
  status: AlignStatus | null,
  bookId: number,
  failure?: string | null,
): string | null {
  if (!status) return null;
  const queue = status.queue;
  if (queue.currentBookId === bookId) {
    if (queue.window) {
      return `${stageLabel(queue.stage)} · ~${formatEta(queue.window.etaMs)} left`;
    }
    return `${stageLabel(queue.stage)} · chapter ${(queue.currentChapter ?? 0) + 1}`;
  }
  if (queue.stopped) return "alignment was stopped";
  if (queue.paused) return "alignment is paused";
  if (status.model.state === "downloading") return "downloading the alignment model";
  if (status.model.state === "missing") return "the alignment model is not installed";
  if (status.model.state === "error") return "the alignment model failed to load";
  const owed = status.queue.owed.filter((item) => item.bookId === bookId);
  if (owed.length > 0) {
    return owed.some((item) => item.exhausted)
      ? "a window could not be aligned here"
      : "retrying a window that failed";
  }
  if (queue.pending > 0) return "waiting to align";
  if (queue.currentBookId !== null) return "another Book is aligning";
  // The worker's last failure on this Book. The shell keeps one error string,
  // so the caller pins it to a Book before asking.
  if (failure) return `alignment stopped: ${failure}`;
  return null;
}

export function followAvailability(
  artifact: AlignmentArtifact | null | undefined,
  status: AlignStatus | null,
  bookId: number,
  positionMs = 0,
  failure?: string | null,
): FollowAvailability {
  const verdict = alignmentVerdict(artifact);
  if (verdict === "mismatch") {
    return { state: "mismatch", job: null };
  }
  if (alignedAt(artifact, positionMs)) {
    return { state: "ready", job: null };
  }
  const job = alignJobLabel(status, bookId, failure);
  if (artifact && artifact.chapters.length > 0) {
    const end = coveredEnd(artifact);
    // Past the edge the page should stop with an honest "ahead" note rather
    // than the blanket "still aligning" refusal.
    if (end !== null && positionMs >= end - 1_000) {
      return { state: "ahead", job };
    }
    return { state: "pending", job };
  }
  return { state: artifact ? "pending" : job ? "pending" : "none", job };
}

/** What the reader says while Follow cannot chase the voice. */
export function followExplanation(
  availability: FollowAvailability,
  enabled: boolean,
): string | null {
  switch (availability.state) {
    case "mismatch":
      return "This narration does not match this text.";
    case "pending":
      // With a job running, say so and show its clock. With nothing running,
      // claiming the narration "is aligning" is a lie the listener can catch:
      // the map simply has no matched text at this place.
      return availability.job
        ? `Follow is off while this narration aligns · ${availability.job}.`
        : "Follow is off here · this stretch is not matched to the text.";
    case "none":
      return availability.job
        ? `Follow is off until this narration is aligned · ${availability.job}.`
        : "Follow is off · this narration has no alignment yet.";
    case "ahead":
      return availability.job
        ? `Follow has reached the end of the aligned text · ${availability.job}.`
        : "Follow has reached the end of the aligned text and is still aligning ahead.";
    case "ready":
      return enabled ? null : "Follow is off. Tap a sentence to follow again.";
  }
}

/**
 * The sentence being spoken, or null when the voice is not inside one.
 *
 * A sentence is lit when it *begins*, never before. The map's `startMs` is the
 * first frame of the sentence's own voice (measured against the acoustic
 * decode: median 0 ms, never more than 20 ms early), so returning a later
 * sentence here would light text the narrator has not reached. That is what
 * made Follow read ahead: every window's first sentence used to be returned
 * for any position before it — up to the window lead, and 12.7 s at the book's
 * opening — so the page sat on words still in the future.
 *
 * A sentence that has started is held through the pauses and the tail, since
 * being late is only late. Before the next sentence begins, the previous one
 * stays lit rather than the next one jumping the gun.
 */
export function sentenceAt(
  artifact: AlignmentArtifact | null | undefined,
  positionMs: number,
): SentenceAlignment | null {
  if (!artifact) return null;
  const chapter = chapterAt(artifact, positionMs);
  if (!chapter || chapter.sentences.length === 0) return null;
  let fallback: SentenceAlignment | null = null;
  for (const sentence of chapter.sentences) {
    if (sentence.startMs <= positionMs && positionMs < sentence.endMs) {
      return sentence;
    }
    if (sentence.startMs <= positionMs) fallback = sentence;
  }
  // Before the chapter's first sentence: no words of this map are being
  // spoken yet. Return null, so the page lights nothing rather than the
  // sentence that has not begun.
  return fallback;
}

/**
 * The sentence nearest the voice, for choosing a page to *open*, not to light.
 *
 * Opening the reader during a pause before a map's first words still has to
 * land on those words; only the highlight must wait for a sentence to begin.
 * Null only when the Position is outside every mapped chapter.
 */
export function nearestSentenceAt(
  artifact: AlignmentArtifact | null | undefined,
  positionMs: number,
): SentenceAlignment | null {
  const spoken = sentenceAt(artifact, positionMs);
  if (spoken || !artifact) return spoken;
  const chapter = chapterAt(artifact, positionMs);
  if (!chapter || chapter.sentences.length === 0) return null;
  const first = chapter.sentences[0];
  const last = chapter.sentences[chapter.sentences.length - 1];
  if (positionMs <= first.startMs) return first;
  if (positionMs >= last.endMs) return last;
  return first;
}

/** Normalise prose for matching a click against the map's sentence text. */
export function normaliseMatch(text: string): string {
  return text
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/[\u201c\u201d]/g, '"')
    .replace(/\s+/g, " ")
    .trim()
    .toLowerCase();
}

/**
 * The sentence a click inside a block of prose landed on.
 *
 * `offset` is a character offset into `blockText`. A block can hold several
 * sentences; the one whose matched interval contains the click wins, and the
 * nearest earlier sentence is the fallback.
 */
export function sentenceAtOffset(
  blockText: string,
  offset: number,
  sentences: readonly SentenceAlignment[],
): SentenceAlignment | null {
  const haystack = normaliseMatch(blockText);
  if (!haystack) return null;
  let best: { sentence: SentenceAlignment; start: number; end: number } | null =
    null;
  for (const sentence of sentences) {
    const needle = normaliseMatch(sentence.text);
    if (!needle) continue;
    let from = 0;
    while (from <= haystack.length) {
      const start = haystack.indexOf(needle, from);
      if (start < 0) break;
      const end = start + needle.length;
      if (offset >= start && offset < end) {
        return sentence;
      }
      if (!best && start <= offset) best = { sentence, start, end };
      from = start + Math.max(1, needle.length);
    }
  }
  return best?.sentence ?? null;
}

export function followStorageKey(bookId: number): string {
  return `pocketlibrary.follow.${bookId}`;
}

type PreferenceStorage = Pick<Storage, "getItem"> & Partial<Pick<Storage, "setItem">>;

function defaultStorage(): PreferenceStorage | null {
  try {
    return typeof window !== "undefined" ? window.localStorage : null;
  } catch {
    return null;
  }
}

/** The reader's last choice for this Book; null means "follow by default". */
export function loadFollowPreference(
  bookId: number,
  storage: PreferenceStorage | null = defaultStorage(),
): boolean | null {
  try {
    const value = storage?.getItem(followStorageKey(bookId));
    return value === "on" ? true : value === "off" ? false : null;
  } catch {
    return null;
  }
}

export function saveFollowPreference(
  bookId: number,
  enabled: boolean,
  storage: PreferenceStorage | null = defaultStorage(),
): void {
  try {
    storage?.setItem?.(followStorageKey(bookId), enabled ? "on" : "off");
  } catch {
    // A private WebView may refuse storage; Follow still works this session.
  }
  // The listening room and the reader's bar keep one preference. Storage
  // events only cross windows, so tell the other surface in this one too.
  if (typeof window !== "undefined") {
    window.dispatchEvent(
      new CustomEvent("pocketlibrary:follow", {
        detail: { bookId, enabled },
      }),
    );
  }
}

/**
 * Follow is on by default only once the map is usable.
 *
 * Pure: a rule about the map and the listener's stored choice. Whether the
 * *release* ships Follow is a separate question, answered in
 * `followRelease.ts`, which keeps the chase testable as though it shipped.
 */
export function initialFollowEnabled(
  availability: FollowAvailability,
  stored: boolean | null,
): boolean {
  if (availability.state !== "ready") return false;
  return stored ?? true;
}

/** A deliberate scroll is the listener taking the page back. */
export function followAfterScroll(): boolean {
  return false;
}

/** A sentence tap seeks, then hands the page back to the voice. */
export function followAfterTap(availability: FollowAvailability): boolean {
  return availability.state === "ready";
}
