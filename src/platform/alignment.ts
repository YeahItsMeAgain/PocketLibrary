/**
 * Alignment and Follow wire types, kept apart from the rest of the platform
 * contract so the long catalog interfaces stay readable.
 */

/** The real stages the alignment worker reports. */
export type AlignStage = "preparing" | "transcribing" | "matching";

/** Mirrors `pocketlibrary_core::align_queue::AlignWindowProgress`. */
export interface AlignWindowProgress {
  startMs: number;
  durationMs: number;
  /** Audio the conservative rate says is behind us. */
  alignedMs: number;
  /** Conservative wall time left for this window; the UI shows "/ ~40s". */
  etaMs: number;
}

/** Mirrors `pocketlibrary_core::align_queue::AlignOwed`. */
export interface AlignOwed {
  bookId: number;
  chapterIndex: number;
  /** The audio window, or null for a chaptered Book. */
  window: { startMs: number; durationMs: number } | null;
  /** Attempts already paid for. */
  attempts: number;
  /** Milliseconds until the next attempt; 0 when due now or given up. */
  dueInMs: number;
  /** The failure that put the job back. */
  code: string;
  /** True once the policy stopped trying: a hole, not a pending job. */
  exhausted: boolean;
}

/** Mirrors `pocketlibrary_core::align_queue::AlignQueueState`. */
export interface AlignQueueState {
  running: boolean;
  paused: boolean;
  stopped: boolean;
  pending: number;
  /** Playhead windows that jump ahead of background work. */
  priority: number;
  completed: number;
  failed: number;
  /** Jobs the queue owes: retrying now, or given up on and still a hole. */
  owed: AlignOwed[];
  currentBookId: number | null;
  currentChapter: number | null;
  stage: AlignStage | null;
  /** The bounded window in flight, when this is a windowed narration. */
  window: AlignWindowProgress | null;
  error: string | null;
}

/** Mirrors the shell's `AlignModelStatus`. */
export interface AlignModelStatus {
  state: "missing" | "downloading" | "ready" | "error";
  receivedBytes: number;
  totalBytes: number;
  error: string | null;
}

/** Mirrors the shell's `AlignStatus`. */
export interface AlignStatus {
  queue: AlignQueueState;
  model: AlignModelStatus;
}

/** Payload of `align://progress`, one per stage. */
export interface AlignProgress {
  bookId: number;
  chapterIndex: number;
  stage: AlignStage;
  index: number;
  total: number;
}

/** Mirrors `pocketlibrary_core::align_cache::SentenceAlignment`. */
export interface SentenceAlignment {
  text: string;
  startMs: number;
  endMs: number;
  confidence: number;
  /** The EPUB spine section the sentence came from, when the map knows it. */
  section?: number | null;
  /** The sentence's index in the book's flat sentence list. */
  textIndex?: number | null;
}

/** Mirrors `pocketlibrary_core::align_cache::ChapterAlignment`. */
export interface ChapterAlignment {
  index: number;
  title: string;
  startMs: number;
  durationMs: number;
  confidence: number;
  sentences: SentenceAlignment[];
}

/** Whether this narration is this text. Never approximate. */
export type AlignmentVerdict = "pending" | "matched" | "mismatch";

/** Mirrors `pocketlibrary_core::align_cache::AlignmentArtifact`. */
export interface AlignmentArtifact {
  schema: number;
  bookId: number;
  textHash: string;
  narrationId: string;
  bundleId: string;
  complete: boolean;
  bookConfidence: number;
  /** Token match from the pairing probe; absent on older artifacts. */
  pairingConfidence?: number | null;
  /** The probe's verdict; absent on older artifacts. */
  pairing?: AlignmentVerdict | null;
  chapters: ChapterAlignment[];
  updatedAt: number;
}

/** Register for alignment queue state; resolves to an unsubscribe function. */
export type AlignQueueListener = (status: AlignStatus) => void;
/** Register for per-stage progress; resolves to an unsubscribe function. */
export type AlignProgressListener = (progress: AlignProgress) => void;
